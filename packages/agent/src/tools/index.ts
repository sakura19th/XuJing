import type { ToolDefinition } from '../types.js';
import { ToolRegistry } from '../registry.js';
import { proposeChangesTool, submitChapterTool } from './propose.js';
import { auditTool } from './audit.js';
import { progressTool } from './progress.js';
import { craftsGetTool, craftsSearchTool } from './crafts.js';
import { dbQueryTool } from './db-query.js';
import { referenceReadTool } from './reference.js';
import { requestUserInputTool } from './user-input.js';
import { getGoalTool, updateGoalTool } from './goal.js';
import { listAgentsTool, spawnAgentTool, waitAgentTool } from './collab.js';

/** All built-in agent tools. */
export function builtinTools(): ToolDefinition[] {
  return [
    proposeChangesTool,
    submitChapterTool,
    auditTool,
    progressTool,
    craftsSearchTool,
    craftsGetTool,
    dbQueryTool,
    referenceReadTool,
    requestUserInputTool,
    getGoalTool,
    updateGoalTool,
    spawnAgentTool,
    waitAgentTool,
    listAgentsTool,
  ];
}

/** Create a ToolRegistry preloaded with built-in tools. */
export function createBuiltinToolRegistry(): ToolRegistry {
  const registry = new ToolRegistry();
  for (const tool of builtinTools()) {
    registry.register(tool);
  }
  return registry;
}

export {
  proposeChangesTool,
  submitChapterTool,
  auditTool,
  progressTool,
  craftsSearchTool,
  craftsGetTool,
  dbQueryTool,
  referenceReadTool,
  requestUserInputTool,
  getGoalTool,
  updateGoalTool,
  spawnAgentTool,
  waitAgentTool,
  listAgentsTool,
};
