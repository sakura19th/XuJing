import { z } from 'zod';
import type { CollabAgentRecord, ToolDefinition } from '../types.js';
import { createEmptyCollabMailbox } from '../registry.js';

function mailbox(ctx: { collab?: import('../types.js').CollabMailbox }) {
  if (!ctx.collab) ctx.collab = createEmptyCollabMailbox();
  return ctx.collab;
}

const SpawnSchema = z.object({
  name: z.string().min(1),
  brief: z.string().optional(),
  agentId: z.string().optional(),
});

const WaitSchema = z.object({
  id: z.string().min(1),
  markDone: z.boolean().default(true),
  result: z.unknown().optional(),
});

const ListSchema = z.object({});

export const spawnAgentTool: ToolDefinition = {
  name: 'spawn_agent',
  description:
    'Stub: register a collab sub-agent in the context mailbox and return its id.',
  schema: SpawnSchema,
  async invoke(args, ctx) {
    const parsed = SpawnSchema.parse(args);
    const box = mailbox(ctx);
    const id = `agent_${box.agents.size + 1}_${Date.now()}`;
    const record: CollabAgentRecord = {
      id,
      name: parsed.name,
      status: 'running',
      createdAt: new Date().toISOString(),
    };
    box.agents.set(id, record);
    box.messages.push({
      from: ctx.agentId ?? 'self',
      to: id,
      body: { brief: parsed.brief, agentId: parsed.agentId },
      at: record.createdAt,
    });
    return record;
  },
};

export const waitAgentTool: ToolDefinition = {
  name: 'wait_agent',
  description:
    'Stub: wait/mark a collab agent done (in-process mailbox only).',
  schema: WaitSchema,
  async invoke(args, ctx) {
    const parsed = WaitSchema.parse(args);
    const box = mailbox(ctx);
    const record = box.agents.get(parsed.id);
    if (!record) throw new Error(`Unknown collab agent: ${parsed.id}`);
    if (parsed.markDone) {
      record.status = 'done';
      if (parsed.result !== undefined) record.result = parsed.result;
    }
    return record;
  },
};

export const listAgentsTool: ToolDefinition = {
  name: 'list_agents',
  description: 'Stub: list collab agents from the context mailbox.',
  schema: ListSchema,
  async invoke(_args, ctx) {
    const box = mailbox(ctx);
    return {
      agents: [...box.agents.values()],
      messages: box.messages.slice(-20),
    };
  },
};
