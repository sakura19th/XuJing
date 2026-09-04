import { z } from 'zod';
import {
  openGlobalCraftsDb,
  isKnownGlobalCraftDomain,
} from '@xujing/db';
import type { ToolDefinition } from '../types.js';

const SearchSchema = z.object({
  query: z.string().default(''),
  craftType: z.string().optional(),
  limit: z.number().int().positive().max(100).default(20),
  includeGlobal: z.boolean().default(false),
});

const GetSchema = z.object({
  id: z.string().min(1),
  source: z.enum(['project', 'global']).default('project'),
  domain: z.string().optional(),
});

const PROJECT_CRAFT_TABLES = [
  'crafts',
  'crafts_writing_styles',
  'crafts_shuangdian',
  'crafts_character',
  'crafts_foreshadowing',
  'crafts_outline_master',
  'crafts_outline_volume_chapter',
  'crafts_outline_beats',
  'crafts_custom',
] as const;

function tableExists(
  db: import('better-sqlite3').Database,
  name: string,
): boolean {
  const row = db
    .prepare(
      "SELECT 1 AS ok FROM sqlite_master WHERE type='table' AND name=? LIMIT 1",
    )
    .get(name) as { ok: number } | undefined;
  return Boolean(row);
}

export const craftsSearchTool: ToolDefinition = {
  name: 'crafts_search',
  description: 'Search project crafts tables (and optional global crafts).',
  schema: SearchSchema,
  async invoke(args, ctx) {
    const parsed = SearchSchema.parse(args);
    const q = `%${parsed.query}%`;
    const results: Array<Record<string, unknown>> = [];

    for (const table of PROJECT_CRAFT_TABLES) {
      if (!tableExists(ctx.db, table)) continue;
      if (
        parsed.craftType &&
        table !== 'crafts' &&
        !table.includes(parsed.craftType.replace(/-/g, '_'))
      ) {
        continue;
      }
      try {
        if (table === 'crafts') {
          let sql = `SELECT id, craft_type AS craftType, title, 'project' AS source, ? AS tableName
               FROM crafts WHERE project_id=? AND (title LIKE ? OR craft_type LIKE ?)`;
          const params: unknown[] = [table, ctx.projectId, q, q];
          if (parsed.craftType) {
            sql += ' AND craft_type = ?';
            params.push(parsed.craftType);
          }
          sql += ' ORDER BY created_at DESC LIMIT ?';
          params.push(parsed.limit);
          const rows = ctx.db.prepare(sql).all(...params) as Array<
            Record<string, unknown>
          >;
          results.push(...rows);
        } else {
          const rows = ctx.db
            .prepare(
              `SELECT id, title, 'project' AS source, ? AS tableName
               FROM ${table} WHERE project_id=? AND (title LIKE ? OR IFNULL(one_liner,'') LIKE ?)
               ORDER BY updated_at DESC LIMIT ?`,
            )
            .all(table, ctx.projectId, q, q, parsed.limit) as Array<
            Record<string, unknown>
          >;
          results.push(...rows);
        }
      } catch {
        /* skip incompatible table shape */
      }
    }

    if (parsed.includeGlobal && ctx.globalCraftsPath) {
      try {
        const gdb = openGlobalCraftsDb(ctx.globalCraftsPath);
        try {
          const rows = gdb
            .prepare(
              `SELECT id, domain, name AS title, 'global' AS source FROM gc_effects
               WHERE name LIKE ? OR IFNULL(slug,'') LIKE ? OR IFNULL(when_to_use,'') LIKE ?
               ORDER BY updated_at DESC LIMIT ?`,
            )
            .all(q, q, q, parsed.limit) as Array<Record<string, unknown>>;
          results.push(...rows);
        } finally {
          gdb.close();
        }
      } catch {
        /* ignore global open failures */
      }
    }

    return { results: results.slice(0, parsed.limit), count: results.length };
  },
};

export const craftsGetTool: ToolDefinition = {
  name: 'crafts_get',
  description: 'Fetch one craft row by id from project or global crafts.',
  schema: GetSchema,
  async invoke(args, ctx) {
    const parsed = GetSchema.parse(args);
    if (parsed.source === 'global') {
      if (!ctx.globalCraftsPath) {
        throw new Error('globalCraftsPath not configured on ToolContext');
      }
      const gdb = openGlobalCraftsDb(ctx.globalCraftsPath);
      try {
        const domain = parsed.domain;
        if (domain && !isKnownGlobalCraftDomain(domain)) {
          throw new Error(`Unknown global craft domain: ${domain}`);
        }
        const row = gdb
          .prepare(
            domain
              ? 'SELECT * FROM gc_effects WHERE id=? AND domain=? LIMIT 1'
              : 'SELECT * FROM gc_effects WHERE id=? LIMIT 1',
          )
          .get(...(domain ? [parsed.id, domain] : [parsed.id]));
        return row ?? null;
      } finally {
        gdb.close();
      }
    }

    for (const table of PROJECT_CRAFT_TABLES) {
      if (!tableExists(ctx.db, table)) continue;
      try {
        const row = ctx.db
          .prepare(`SELECT *, ? AS tableName FROM ${table} WHERE id=? LIMIT 1`)
          .get(table, parsed.id);
        if (row) return row;
      } catch {
        /* skip */
      }
    }
    return null;
  },
};
