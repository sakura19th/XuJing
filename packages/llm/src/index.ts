export type { LlmProvider } from './provider.js';

export {
  type Role,
  type ToolCall,
  type ToolCallFunction,
  type ToolSpec,
  type ToolFunctionSpec,
  type ChatMessage,
  type LlmRequest,
  type LlmCompleteResult,
  type LlmStreamEvent,
  type LlmProviderProfile,
  LlmError,
  ToolCallAssembler,
  toolSpec,
  systemMessage,
  userMessage,
  assistantMessage,
  assistantToolCalls,
  toolMessage,
} from './types.js';

export {
  StubProvider,
  type StubScriptItem,
  type StubProviderOptions,
} from './stub.js';

export {
  OpenAICompatibleProvider,
  buildChatBody,
  parseSseLine,
  type OpenAICompatibleOptions,
} from './openai-compatible.js';

export {
  SKIP_THOUGHT_SIGNATURE,
  ensureToolCallThoughtSignature,
  injectThoughtSignatures,
  toolCallToApiJson,
} from './thought-signature.js';

export { createProvider } from './factory.js';
