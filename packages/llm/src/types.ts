export type Role = 'system' | 'user' | 'assistant' | 'tool';

export interface ToolCallFunction {
  name: string;
  /** JSON string arguments object. */
  arguments: string;
}

export interface ToolCall {
  id: string;
  type: string;
  function: ToolCallFunction;
  /**
   * Gemini / vendor extensions (e.g. extra_content.google.thought_signature).
   * Preserved for multi-turn tool loops.
   */
  extra_content?: Record<string, unknown>;
  thought_signature?: string;
}

export interface ToolFunctionSpec {
  name: string;
  description: string;
  parameters: Record<string, unknown>;
}

export interface ToolSpec {
  type: string;
  function: ToolFunctionSpec;
}

export function toolSpec(
  name: string,
  description: string,
  parameters: Record<string, unknown> = {
    type: 'object',
    properties: {},
  },
): ToolSpec {
  return {
    type: 'function',
    function: { name, description, parameters },
  };
}

export interface ChatMessage {
  role: Role;
  content: string;
  tool_calls?: ToolCall[];
  tool_call_id?: string;
  name?: string;
  /** OpenRouter / Gemini reasoning_details payloads. */
  reasoning_details?: unknown;
}

export function systemMessage(content: string): ChatMessage {
  return { role: 'system', content };
}

export function userMessage(content: string): ChatMessage {
  return { role: 'user', content };
}

export function assistantMessage(content: string): ChatMessage {
  return { role: 'assistant', content };
}

export function assistantToolCalls(
  content: string,
  tool_calls: ToolCall[],
): ChatMessage {
  return { role: 'assistant', content, tool_calls };
}

export function toolMessage(
  tool_call_id: string,
  name: string,
  content: string,
): ChatMessage {
  return { role: 'tool', content, tool_call_id, name };
}

export interface LlmRequest {
  messages: ChatMessage[];
  model: string;
  stream?: boolean;
  tools?: ToolSpec[];
  temperature?: number;
  extra_body?: Record<string, unknown>;
}

export interface LlmCompleteResult {
  content: string;
  tool_calls: ToolCall[];
  finish_reason?: string | null;
}

export type LlmStreamEvent =
  | { type: 'content_delta'; text: string }
  | { type: 'reasoning_delta'; text: string }
  | {
      type: 'tool_call_delta';
      index: number;
      id?: string;
      name?: string;
      arguments?: string;
      /** Gemini thought_signature fragment / full value when present on delta. */
      thought_signature?: string;
      extra_content?: Record<string, unknown>;
    }
  | { type: 'reasoning_details_delta'; details: unknown }
  | { type: 'finished'; finish_reason?: string | null };

export class LlmError extends Error {
  readonly kind: 'provider' | 'http' | 'not_configured';

  constructor(kind: LlmError['kind'], message: string) {
    super(message);
    this.name = 'LlmError';
    this.kind = kind;
  }
}

/** Assemble streamed tool-call deltas by index. */
export class ToolCallAssembler {
  private slots: Array<{
    id: string;
    name: string;
    arguments: string;
    extra_content?: Record<string, unknown>;
    thought_signature?: string;
  }> = [];

  push(delta: {
    index: number;
    id?: string;
    name?: string;
    arguments?: string;
    thought_signature?: string;
    extra_content?: Record<string, unknown>;
  }): void {
    while (this.slots.length <= delta.index) {
      this.slots.push({ id: '', name: '', arguments: '' });
    }
    const slot = this.slots[delta.index]!;
    if (delta.id) slot.id = delta.id;
    if (delta.name) slot.name = delta.name;
    if (delta.arguments) slot.arguments += delta.arguments;
    if (delta.thought_signature) {
      slot.thought_signature = delta.thought_signature;
    }
    if (delta.extra_content) {
      slot.extra_content = {
        ...(slot.extra_content ?? {}),
        ...delta.extra_content,
      };
    }
  }

  finish(): ToolCall[] {
    return this.slots
      .filter((s) => s.name.length > 0)
      .map((s, i) => {
        const call: ToolCall = {
          id: s.id || `call_${i}`,
          type: 'function',
          function: {
            name: s.name,
            arguments: s.arguments || '{}',
          },
        };
        if (s.extra_content) call.extra_content = s.extra_content;
        if (s.thought_signature) call.thought_signature = s.thought_signature;
        return call;
      });
  }
}

/** Profile shape accepted by createProvider (mirrors llm.toml profiles). */
export interface LlmProviderProfile {
  provider: string;
  model: string;
  base_url?: string;
  api_key?: string;
  temperature?: number;
  extra_body?: Record<string, unknown>;
  http_proxy?: string;
}
