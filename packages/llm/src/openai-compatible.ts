import type { LlmProvider } from './provider.js';
import {
  injectThoughtSignatures,
  toolCallToApiJson,
} from './thought-signature.js';
import type {
  ChatMessage,
  LlmCompleteResult,
  LlmRequest,
  LlmStreamEvent,
  ToolCall,
  ToolSpec,
} from './types.js';
import { LlmError } from './types.js';

const ERR_BODY_MAX = 512;

export interface OpenAICompatibleOptions {
  baseUrl: string;
  apiKey: string;
  /** Optional default model when request.model is empty. */
  model?: string;
  temperature?: number;
  extraBody?: Record<string, unknown>;
  fetchImpl?: typeof fetch;
}

function truncateErr(s: string): string {
  if (s.length <= ERR_BODY_MAX) return s;
  return `${s.slice(0, ERR_BODY_MAX)}…`;
}

function mergeJson(
  dst: Record<string, unknown>,
  src: Record<string, unknown>,
): Record<string, unknown> {
  const out: Record<string, unknown> = { ...dst };
  for (const [k, v] of Object.entries(src)) {
    const existing = out[k];
    if (
      existing &&
      typeof existing === 'object' &&
      !Array.isArray(existing) &&
      v &&
      typeof v === 'object' &&
      !Array.isArray(v)
    ) {
      out[k] = mergeJson(
        existing as Record<string, unknown>,
        v as Record<string, unknown>,
      );
    } else {
      out[k] = v;
    }
  }
  return out;
}

function messageToApi(m: ChatMessage): Record<string, unknown> {
  const obj: Record<string, unknown> = {
    role: m.role,
    content: m.content,
  };
  if (m.tool_calls?.length) {
    obj.tool_calls = m.tool_calls.map(toolCallToApiJson);
  }
  if (m.tool_call_id) obj.tool_call_id = m.tool_call_id;
  if (m.name) obj.name = m.name;
  if (m.reasoning_details !== undefined) {
    obj.reasoning_details = m.reasoning_details;
  }
  return obj;
}

export function buildChatBody(
  request: LlmRequest,
  stream: boolean,
  defaults?: { temperature?: number; extraBody?: Record<string, unknown> },
): Record<string, unknown> {
  const messages = injectThoughtSignatures(request.messages).map(messageToApi);
  let body: Record<string, unknown> = {
    model: request.model,
    messages,
    stream,
  };
  const tools = request.tools?.filter((t) => t.function.name);
  if (tools && tools.length > 0) {
    body.tools = tools as ToolSpec[];
  }
  const temperature = request.temperature ?? defaults?.temperature;
  if (temperature !== undefined) body.temperature = temperature;
  if (defaults?.extraBody) body = mergeJson(body, defaults.extraBody);
  if (request.extra_body) body = mergeJson(body, request.extra_body);
  return body;
}

function mapApiToolCalls(raw: unknown): ToolCall[] {
  if (!Array.isArray(raw)) return [];
  const out: ToolCall[] = [];
  for (const [i, item] of raw.entries()) {
    if (!item || typeof item !== 'object') continue;
    const c = item as Record<string, unknown>;
    const fn = c.function as Record<string, unknown> | undefined;
    const name = typeof fn?.name === 'string' ? fn.name : '';
    if (!name) continue;
    const call: ToolCall = {
      id: typeof c.id === 'string' && c.id ? c.id : `call_${i}`,
      type: typeof c.type === 'string' ? c.type : 'function',
      function: {
        name,
        arguments:
          typeof fn?.arguments === 'string' ? fn.arguments : '{}',
      },
    };
    if (c.extra_content && typeof c.extra_content === 'object') {
      call.extra_content = c.extra_content as Record<string, unknown>;
    }
    if (typeof c.thought_signature === 'string') {
      call.thought_signature = c.thought_signature;
    }
    out.push(call);
  }
  return out;
}

function extractThoughtFromDelta(
  td: Record<string, unknown>,
): { thought_signature?: string; extra_content?: Record<string, unknown> } {
  const extra =
    td.extra_content && typeof td.extra_content === 'object'
      ? (td.extra_content as Record<string, unknown>)
      : undefined;
  let thought_signature: string | undefined;
  if (typeof td.thought_signature === 'string') {
    thought_signature = td.thought_signature;
  } else if (extra?.google && typeof extra.google === 'object') {
    const g = extra.google as Record<string, unknown>;
    if (typeof g.thought_signature === 'string') {
      thought_signature = g.thought_signature;
    }
  }
  return { thought_signature, extra_content: extra };
}

/** Parse one SSE `data:` line into stream events (exported for tests). */
export function parseSseLine(line: string): LlmStreamEvent[] {
  const trimmed = line.trim();
  if (!trimmed.startsWith('data:')) return [];
  const data = trimmed.slice('data:'.length).trim();
  if (data === '[DONE]') {
    return [{ type: 'finished', finish_reason: null }];
  }
  let chunk: unknown;
  try {
    chunk = JSON.parse(data);
  } catch {
    return [];
  }
  if (!chunk || typeof chunk !== 'object') return [];
  const choices = (chunk as { choices?: unknown }).choices;
  if (!Array.isArray(choices)) return [];

  const events: LlmStreamEvent[] = [];
  for (const choice of choices) {
    if (!choice || typeof choice !== 'object') continue;
    const c = choice as Record<string, unknown>;
    const delta = (c.delta ?? {}) as Record<string, unknown>;

    if (typeof delta.content === 'string' && delta.content) {
      events.push({ type: 'content_delta', text: delta.content });
    }

    const reasoning =
      (typeof delta.reasoning_content === 'string' &&
        delta.reasoning_content) ||
      (typeof delta.reasoning === 'string' && delta.reasoning) ||
      '';
    if (reasoning) {
      events.push({ type: 'reasoning_delta', text: reasoning });
    }

    if (delta.reasoning_details !== undefined) {
      events.push({
        type: 'reasoning_details_delta',
        details: delta.reasoning_details,
      });
    }

    if (Array.isArray(delta.tool_calls)) {
      for (const tdRaw of delta.tool_calls) {
        if (!tdRaw || typeof tdRaw !== 'object') continue;
        const td = tdRaw as Record<string, unknown>;
        const fn = td.function as Record<string, unknown> | undefined;
        const { thought_signature, extra_content } =
          extractThoughtFromDelta(td);
        events.push({
          type: 'tool_call_delta',
          index: typeof td.index === 'number' ? td.index : 0,
          id: typeof td.id === 'string' ? td.id : undefined,
          name: typeof fn?.name === 'string' ? fn.name : undefined,
          arguments:
            typeof fn?.arguments === 'string' ? fn.arguments : undefined,
          thought_signature,
          extra_content,
        });
      }
    }

    if (typeof c.finish_reason === 'string') {
      events.push({ type: 'finished', finish_reason: c.finish_reason });
    }
  }
  return events;
}

export class OpenAICompatibleProvider implements LlmProvider {
  readonly name = 'openai_compatible';
  private readonly baseUrl: string;
  private readonly apiKey: string;
  private readonly model?: string;
  private readonly temperature?: number;
  private readonly extraBody?: Record<string, unknown>;
  private readonly fetchImpl: typeof fetch;

  constructor(opts: OpenAICompatibleOptions) {
    this.baseUrl = opts.baseUrl.replace(/\/+$/, '');
    this.apiKey = opts.apiKey;
    this.model = opts.model;
    this.temperature = opts.temperature;
    this.extraBody = opts.extraBody;
    this.fetchImpl = opts.fetchImpl ?? fetch;
  }

  private url(): string {
    return `${this.baseUrl}/chat/completions`;
  }

  private ensureKey(): void {
    if (!this.apiKey) {
      throw new LlmError('not_configured', 'api_key empty');
    }
  }

  private resolveModel(req: LlmRequest): string {
    return req.model || this.model || '';
  }

  async complete(req: LlmRequest): Promise<LlmCompleteResult> {
    this.ensureKey();
    const body = buildChatBody(
      { ...req, model: this.resolveModel(req) },
      false,
      { temperature: this.temperature, extraBody: this.extraBody },
    );
    const resp = await this.fetchImpl(this.url(), {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${this.apiKey}`,
      },
      body: JSON.stringify(body),
    });
    if (!resp.ok) {
      const text = await resp.text().catch(() => '');
      throw new LlmError(
        'http',
        `${resp.status}: ${truncateErr(text)}`,
      );
    }
    const parsed = (await resp.json()) as {
      choices?: Array<{
        message?: {
          content?: string | null;
          tool_calls?: unknown;
        };
        finish_reason?: string | null;
      }>;
    };
    const choice = parsed.choices?.[0];
    if (!choice?.message) {
      throw new LlmError('provider', 'empty completion');
    }
    return {
      content: choice.message.content ?? '',
      tool_calls: mapApiToolCalls(choice.message.tool_calls),
      finish_reason: choice.finish_reason ?? null,
    };
  }

  async *stream(req: LlmRequest): AsyncIterable<LlmStreamEvent> {
    this.ensureKey();
    const body = buildChatBody(
      { ...req, model: this.resolveModel(req) },
      true,
      { temperature: this.temperature, extraBody: this.extraBody },
    );
    const resp = await this.fetchImpl(this.url(), {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${this.apiKey}`,
        accept: 'text/event-stream',
      },
      body: JSON.stringify(body),
    });
    if (!resp.ok) {
      const text = await resp.text().catch(() => '');
      throw new LlmError(
        'http',
        `${resp.status}: ${truncateErr(text)}`,
      );
    }
    if (!resp.body) {
      throw new LlmError('provider', 'empty stream body');
    }

    const reader = resp.body.getReader();
    const decoder = new TextDecoder();
    let buf = '';
    let sawFinished = false;

    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buf += decoder.decode(value, { stream: true });
        while (true) {
          const nl = buf.indexOf('\n');
          if (nl < 0) break;
          const line = buf.slice(0, nl);
          buf = buf.slice(nl + 1);
          for (const ev of parseSseLine(line)) {
            if (ev.type === 'finished') sawFinished = true;
            yield ev;
          }
          if (sawFinished) return;
        }
      }
      if (buf.trim()) {
        for (const ev of parseSseLine(buf)) {
          if (ev.type === 'finished') sawFinished = true;
          yield ev;
        }
      }
      if (!sawFinished) {
        yield { type: 'finished', finish_reason: null };
      }
    } finally {
      reader.releaseLock();
    }
  }
}
