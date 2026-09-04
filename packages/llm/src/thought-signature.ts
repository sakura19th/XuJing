/**
 * Gemini 3.x OpenAI-compat thought_signature round-trip helpers.
 *
 * When building the next-round messages, each assistant tool_call must carry
 * `extra_content.google.thought_signature`. Prefer signatures from:
 *   1. tool_call.extra_content.google.thought_signature
 *   2. tool_call.thought_signature
 *   3. message.reasoning_details (array of { type, thought_signature / signature })
 * Otherwise inject the documented skip placeholder.
 */

import type { ChatMessage, ToolCall } from './types.js';

export const SKIP_THOUGHT_SIGNATURE = 'skip_thought_signature_validator';

function readGoogleThoughtSignature(
  extra: Record<string, unknown> | undefined,
): string | undefined {
  if (!extra) return undefined;
  const google = extra.google;
  if (!google || typeof google !== 'object') return undefined;
  const sig = (google as Record<string, unknown>).thought_signature;
  return typeof sig === 'string' && sig.length > 0 ? sig : undefined;
}

function signaturesFromReasoningDetails(details: unknown): string[] {
  if (!Array.isArray(details)) return [];
  const out: string[] = [];
  for (const item of details) {
    if (!item || typeof item !== 'object') continue;
    const rec = item as Record<string, unknown>;
    const sig =
      (typeof rec.thought_signature === 'string' && rec.thought_signature) ||
      (typeof rec.signature === 'string' && rec.signature) ||
      undefined;
    if (sig) out.push(sig);
  }
  return out;
}

export function ensureToolCallThoughtSignature(
  call: ToolCall,
  fallback?: string,
): ToolCall {
  const existing =
    readGoogleThoughtSignature(call.extra_content) ??
    (typeof call.thought_signature === 'string' && call.thought_signature
      ? call.thought_signature
      : undefined) ??
    fallback ??
    SKIP_THOUGHT_SIGNATURE;

  const googleExtra =
    call.extra_content &&
    typeof call.extra_content.google === 'object' &&
    call.extra_content.google !== null
      ? { ...(call.extra_content.google as Record<string, unknown>) }
      : {};

  return {
    ...call,
    thought_signature: existing,
    extra_content: {
      ...(call.extra_content ?? {}),
      google: {
        ...googleExtra,
        thought_signature: existing,
      },
    },
  };
}

/**
 * Prepare chat messages for the next request: inject thought signatures on
 * assistant tool_calls so Gemini 3.x tool loops do not 400.
 */
export function injectThoughtSignatures(messages: ChatMessage[]): ChatMessage[] {
  return messages.map((m) => {
    if (m.role !== 'assistant' || !m.tool_calls?.length) return m;
    const fromDetails = signaturesFromReasoningDetails(m.reasoning_details);
    const tool_calls = m.tool_calls.map((call, i) =>
      ensureToolCallThoughtSignature(call, fromDetails[i] ?? fromDetails[0]),
    );
    return { ...m, tool_calls };
  });
}

/** Serialize a ToolCall for the OpenAI-compat wire format. */
export function toolCallToApiJson(call: ToolCall): Record<string, unknown> {
  const withSig = ensureToolCallThoughtSignature(call);
  const obj: Record<string, unknown> = {
    id: withSig.id,
    type: withSig.type || 'function',
    function: {
      name: withSig.function.name,
      arguments: withSig.function.arguments,
    },
  };
  if (withSig.extra_content) {
    obj.extra_content = withSig.extra_content;
  }
  return obj;
}
