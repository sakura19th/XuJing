import type { AgentId, WriterLoopStage, WriterMode } from '@xujing/core';

/** Generate-stage tool whitelist (plan §4). */
const GENERATE_TOOLS = [
  'db_query',
  'reference_read',
  'crafts_search',
  'crafts_get',
  'propose_changes',
  'submit_chapter',
  'progress',
] as const;

/** Audit-stage tool whitelist. */
const AUDIT_TOOLS = ['audit', 'db_query'] as const;

/** Fix-stage: generate tools without crafts_search (no new craft picks mid-fix). */
const FIX_TOOLS = GENERATE_TOOLS.filter((t) => t !== 'crafts_search');

/**
 * Single whitelist of tool names allowed for an agent at a writer.loop stage.
 * Non-writer agents and free/polish modes get empty or reduced sets.
 */
export function stageTools(
  agentId: AgentId,
  stage: WriterLoopStage,
  mode: WriterMode,
): string[] {
  if (agentId !== 'writer') {
    return [];
  }
  if (mode !== 'loop') {
    // free/polish: progress + read-only helpers only (no propose/submit here)
    if (stage === 'generate' || stage === 'fix') {
      return ['db_query', 'reference_read', 'progress'];
    }
    if (stage === 'audit') {
      return [...AUDIT_TOOLS];
    }
    return [];
  }

  switch (stage) {
    case 'generate':
      return [...GENERATE_TOOLS];
    case 'audit':
      return [...AUDIT_TOOLS];
    case 'fix':
      return [...FIX_TOOLS];
    case 'pending':
    case 'done':
      return [];
  }
}
