import { z } from 'zod';
import type { ToolDefinition } from '../types.js';

const GetGoalSchema = z.object({});

const UpdateGoalSchema = z.object({
  goal: z.record(z.unknown()),
});

export const getGoalTool: ToolDefinition = {
  name: 'get_goal',
  description: 'Read the project_goal row for the current project.',
  schema: GetGoalSchema,
  async invoke(_args, ctx) {
    const row = ctx.db
      .prepare('SELECT project_id, goal_json, updated_at FROM project_goal WHERE project_id=?')
      .get(ctx.projectId) as
      | { project_id: string; goal_json: string; updated_at: string }
      | undefined;
    if (!row) {
      return { projectId: ctx.projectId, goal: null };
    }
    let goal: unknown = {};
    try {
      goal = JSON.parse(row.goal_json);
    } catch {
      goal = row.goal_json;
    }
    return {
      projectId: row.project_id,
      goal,
      updatedAt: row.updated_at,
    };
  },
};

export const updateGoalTool: ToolDefinition = {
  name: 'update_goal',
  description: 'Upsert project_goal.goal_json for the current project.',
  schema: UpdateGoalSchema,
  async invoke(args, ctx) {
    const { goal } = UpdateGoalSchema.parse(args);
    const goalJson = JSON.stringify(goal);
    ctx.db
      .prepare(
        `INSERT INTO project_goal (project_id, goal_json, updated_at)
         VALUES (?,?,datetime('now'))
         ON CONFLICT(project_id) DO UPDATE SET
           goal_json=excluded.goal_json,
           updated_at=datetime('now')`,
      )
      .run(ctx.projectId, goalJson);
    return { projectId: ctx.projectId, goal, ok: true };
  },
};
