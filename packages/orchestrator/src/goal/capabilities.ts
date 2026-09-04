import type { AgentId, WriterMode } from '@xujing/core';

/** Table-driven capability → agent/mode mapping for goal planning. */
export interface CapabilitySpec {
  agent: AgentId;
  mode: WriterMode | 'default';
  /** When true, planner extracts chapter numbers from the brief into checklist items. */
  chapterFromGoal?: boolean;
}

/**
 * Capability id → how to execute.
 * Extensible without LLM; planGoal maps brief keywords onto these ids.
 */
export const CAPABILITIES: Record<string, CapabilitySpec> = {
  setting: { agent: 'setting', mode: 'default' },
  outline: { agent: 'outline', mode: 'default' },
  'writer.loop': {
    agent: 'writer',
    mode: 'loop',
    chapterFromGoal: true,
  },
  'writer.free': { agent: 'writer', mode: 'free' },
  'writer.polish': { agent: 'writer', mode: 'polish' },
  curator: { agent: 'curator', mode: 'default' },
};

export type CapabilityId = keyof typeof CAPABILITIES;
