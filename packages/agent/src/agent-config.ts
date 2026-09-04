import {
  createTemplateEngine,
  type TemplateEngine,
} from '@xujing/templates';
import type { AgentConfigFile, AgentModeConfig } from './types.js';

const NEW_AGENT_IDS = [
  'director',
  'setting',
  'outline',
  'writer',
  'curator',
] as const;

export type NewAgentId = (typeof NEW_AGENT_IDS)[number];

function isAgentConfigFile(v: unknown): v is AgentConfigFile {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return false;
  const o = v as Record<string, unknown>;
  return (
    typeof o.agent_id === 'string' &&
    typeof o.default_mode === 'string' &&
    o.modes != null &&
    typeof o.modes === 'object'
  );
}

/** Normalize legacy flat agent JSON into modes-based AgentConfigFile. */
export function normalizeAgentConfig(
  raw: Record<string, unknown>,
  fallbackId: string,
): AgentConfigFile {
  if (isAgentConfigFile(raw)) return raw;

  const agentId = String(raw.agent_id ?? fallbackId);
  const tools = Array.isArray(raw.tools)
    ? raw.tools.map(String)
    : ['db_query', 'progress', 'audit'];
  const template = String(
    raw.system_prompt_template ?? `${agentId}_system.jinja`,
  );
  const mode: AgentModeConfig = {
    tools,
    entities: Array.isArray(raw.entities)
      ? raw.entities.map(String)
      : undefined,
    system_prompt_template: template,
  };
  return {
    agent_id: agentId,
    default_mode: 'default',
    modes: { default: mode },
    role_definition:
      typeof raw.role_definition === 'string' ? raw.role_definition : undefined,
    provider: typeof raw.provider === 'string' ? raw.provider : undefined,
    model: typeof raw.model === 'string' ? raw.model : undefined,
  };
}

export function loadAgentConfigFile(
  id: string,
  engine?: TemplateEngine,
): AgentConfigFile {
  const eng = engine ?? createTemplateEngine();
  const raw = eng.loadAgentConfig(id);
  return normalizeAgentConfig(raw, id);
}

export function resolveMode(
  config: AgentConfigFile,
  mode?: string,
): AgentModeConfig {
  const key = mode ?? config.default_mode;
  const found = config.modes[key];
  if (!found) {
    throw new Error(
      `Unknown mode "${key}" for agent ${config.agent_id}; known: ${Object.keys(config.modes).join(', ')}`,
    );
  }
  return found;
}

export { NEW_AGENT_IDS };
