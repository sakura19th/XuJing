import { z } from 'zod';
import type { ToolDefinition } from '../types.js';

const ProgressArgsSchema = z.object({
  domain: z.enum(['worldbuild', 'outline', 'writing', 'all']).default('all'),
});

function readState(
  db: import('better-sqlite3').Database,
  table: string,
  projectId: string,
): Record<string, unknown> | null {
  try {
    const row = db
      .prepare(`SELECT * FROM ${table} WHERE project_id = ?`)
      .get(projectId) as Record<string, unknown> | undefined;
    return row ?? null;
  } catch {
    return null;
  }
}

export const progressTool: ToolDefinition = {
  name: 'progress',
  description:
    'Query simple status from worldbuild_state / outline_state / writing_state.',
  schema: ProgressArgsSchema,
  async invoke(args, ctx) {
    const { domain } = ProgressArgsSchema.parse(args);
    const out: Record<string, unknown> = { domain, projectId: ctx.projectId };
    if (domain === 'worldbuild' || domain === 'all') {
      out.worldbuild = readState(ctx.db, 'worldbuild_state', ctx.projectId);
    }
    if (domain === 'outline' || domain === 'all') {
      out.outline = readState(ctx.db, 'outline_state', ctx.projectId);
    }
    if (domain === 'writing' || domain === 'all') {
      out.writing = readState(ctx.db, 'writing_state', ctx.projectId);
    }
    return out;
  },
};
