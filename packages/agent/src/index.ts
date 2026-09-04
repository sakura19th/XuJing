export type {
  JsonSchema,
  CollabAgentRecord,
  CollabMailbox,
  ToolContext,
  ToolDefinition,
  ToolLoopEvent,
  AgentModeConfig,
  AgentConfigFile,
} from './types.js';

export {
  ToolRegistry,
  createEmptyCollabMailbox,
} from './registry.js';

export { zodToJsonSchema } from './zod-json.js';

export {
  runToolLoop,
  type RunToolLoopOptions,
} from './tool-loop.js';

export {
  loadAgentConfigFile,
  normalizeAgentConfig,
  resolveMode,
  NEW_AGENT_IDS,
  type NewAgentId,
} from './agent-config.js';

export {
  builtinTools,
  createBuiltinToolRegistry,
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
} from './tools/index.js';
