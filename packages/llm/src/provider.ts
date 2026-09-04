import type {
  LlmCompleteResult,
  LlmRequest,
  LlmStreamEvent,
} from './types.js';

export interface LlmProvider {
  readonly name: string;
  complete(req: LlmRequest): Promise<LlmCompleteResult>;
  stream(req: LlmRequest): AsyncIterable<LlmStreamEvent>;
}
