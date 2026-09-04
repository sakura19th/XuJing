import type Database from 'better-sqlite3';
import type { LlmProvider } from '@xujing/llm';
import type { ZodType } from 'zod';

/** JSON Schema object (OpenAI tools parameters shape). */
export type JsonSchema = Record<string, unknown>;

export interface CollabAgentRecord {
  id: string;
  name: string;
  status: 'running' | 'done' | 'failed' | 'waiting';
  result?: unknown;
  error?: string;
  createdAt: string;
}

export interface CollabMailbox {
  agents: Map<string, CollabAgentRecord>;
  messages: Array<{ from: string; to: string; body: unknown; at: string }>;
}

export interface ToolContext {
  db: Database.Database;
  projectId: string;
  sessionId?: string;
  agentId?: string;
  /** Project filesystem root (for reference/ reads). */
  projectRoot?: string;
  /** Optional path to global crafts sqlite. */
  globalCraftsPath?: string;
  /** Nested LLM calls (audit). */
  provider?: LlmProvider;
  model?: string;
  collab?: CollabMailbox;
  requestUserInput?: (
    prompt: string,
    options?: string[],
  ) => Promise<unknown>;
}

export interface ToolDefinition {
  name: string;
  description: string;
  schema: ZodType | JsonSchema;
  invoke(args: Record<string, unknown>, ctx: ToolContext): Promise<unknown>;
}

export type ToolLoopEvent =
  | { type: 'content'; text: string }
  | { type: 'reasoning'; text: string }
  | {
      type: 'tool';
      name: string;
      args: Record<string, unknown>;
      result: unknown;
    }
  | { type: 'done'; narrative: string };

export interface AgentModeConfig {
  tools: string[];
  entities?: string[];
  routing?: Record<string, unknown>;
  system_prompt_template: string;
}

export interface AgentConfigFile {
  agent_id: string;
  modes: Record<string, AgentModeConfig>;
  default_mode: string;
  /** Legacy / optional metadata. */
  role_definition?: string;
  provider?: string;
  model?: string;
}
