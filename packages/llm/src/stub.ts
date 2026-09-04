import type { LlmProvider } from './provider.js';
import type {
  ChatMessage,
  LlmCompleteResult,
  LlmRequest,
  LlmStreamEvent,
  ToolCall,
} from './types.js';

/** Scripted responses for deterministic tests. */
export type StubScriptItem =
  | { kind: 'content'; text: string; finish_reason?: string }
  | { kind: 'tool_calls'; calls: ToolCall[]; content?: string }
  | { kind: 'events'; events: LlmStreamEvent[] };

export interface StubProviderOptions {
  /** FIFO queue of scripted replies; exhausted queue falls back to narrative. */
  script?: StubScriptItem[];
  /** Fixed narrative when queue is empty / no script. */
  narrative?: string;
}

function defaultNarrative(messages: ChatMessage[]): string {
  const user =
    [...messages].reverse().find((m) => m.role === 'user')?.content ?? '……';
  return `【虚静·Stub】夜色如墨。\n\n你说：「${user}」\n\n风过庭前，灯火微颤，故事就此展开。`;
}

async function* chunkText(
  text: string,
  finish_reason: string | null = 'stop',
): AsyncGenerator<LlmStreamEvent> {
  const size = 4;
  for (let i = 0; i < text.length; i += size) {
    yield { type: 'content_delta', text: text.slice(i, i + size) };
  }
  yield { type: 'finished', finish_reason };
}

export class StubProvider implements LlmProvider {
  readonly name = 'stub';
  private readonly queue: StubScriptItem[];
  private readonly narrative?: string;

  constructor(options: StubProviderOptions = {}) {
    this.queue = [...(options.script ?? [])];
    this.narrative = options.narrative;
  }

  /** Push additional scripted items (tests). */
  enqueue(...items: StubScriptItem[]): void {
    this.queue.push(...items);
  }

  private take(): StubScriptItem | undefined {
    return this.queue.shift();
  }

  private resolveContent(req: LlmRequest): string {
    return this.narrative ?? defaultNarrative(req.messages);
  }

  async complete(req: LlmRequest): Promise<LlmCompleteResult> {
    const item = this.take();
    if (!item) {
      return {
        content: this.resolveContent(req),
        tool_calls: [],
        finish_reason: 'stop',
      };
    }
    if (item.kind === 'content') {
      return {
        content: item.text,
        tool_calls: [],
        finish_reason: item.finish_reason ?? 'stop',
      };
    }
    if (item.kind === 'tool_calls') {
      return {
        content: item.content ?? '',
        tool_calls: item.calls,
        finish_reason: 'tool_calls',
      };
    }
    // events → fold into complete result
    let content = '';
    const tool_calls: ToolCall[] = [];
    let finish_reason: string | null | undefined = 'stop';
    for (const ev of item.events) {
      if (ev.type === 'content_delta') content += ev.text;
      if (ev.type === 'tool_call_delta') {
        const idx = ev.index;
        while (tool_calls.length <= idx) {
          tool_calls.push({
            id: '',
            type: 'function',
            function: { name: '', arguments: '' },
          });
        }
        const slot = tool_calls[idx]!;
        if (ev.id) slot.id = ev.id;
        if (ev.name) slot.function.name = ev.name;
        if (ev.arguments) slot.function.arguments += ev.arguments;
        if (ev.thought_signature) slot.thought_signature = ev.thought_signature;
        if (ev.extra_content) slot.extra_content = ev.extra_content;
      }
      if (ev.type === 'finished') finish_reason = ev.finish_reason;
    }
    return {
      content,
      tool_calls: tool_calls.filter((c) => c.function.name),
      finish_reason,
    };
  }

  async *stream(req: LlmRequest): AsyncIterable<LlmStreamEvent> {
    const item = this.take();
    if (!item) {
      yield* chunkText(this.resolveContent(req));
      return;
    }
    if (item.kind === 'content') {
      yield* chunkText(item.text, item.finish_reason ?? 'stop');
      return;
    }
    if (item.kind === 'tool_calls') {
      for (let i = 0; i < item.calls.length; i++) {
        const call = item.calls[i]!;
        yield {
          type: 'tool_call_delta',
          index: i,
          id: call.id,
          name: call.function.name,
          arguments: call.function.arguments,
          thought_signature: call.thought_signature,
          extra_content: call.extra_content,
        };
      }
      if (item.content) {
        yield { type: 'content_delta', text: item.content };
      }
      yield { type: 'finished', finish_reason: 'tool_calls' };
      return;
    }
    for (const ev of item.events) {
      yield ev;
    }
    const hasFinished = item.events.some((e) => e.type === 'finished');
    if (!hasFinished) {
      yield { type: 'finished', finish_reason: 'stop' };
    }
  }
}
