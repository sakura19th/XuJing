import { z } from 'zod';
import type { ToolDefinition } from '../types.js';

const DbQuerySchema = z
  .object({
    sql: z.string().optional(),
    table: z.string().optional(),
    limit: z.number().int().positive().max(500).default(50),
  })
  .refine((v) => Boolean(v.sql?.trim()) || Boolean(v.table?.trim()), {
    message: 'Provide sql or table',
  });

const WRITE_RE =
  /\b(INSERT|UPDATE|DELETE|DROP|ALTER|CREATE|REPLACE|TRUNCATE|ATTACH|DETACH|VACUUM|REINDEX|PRAGMA\s+.*writable)\b/i;

function assertReadOnlySql(sql: string): string {
  const trimmed = sql.trim().replace(/;+\s*$/, '');
  if (!trimmed) throw new Error('Empty SQL');
  if (trimmed.includes(';')) {
    throw new Error('Multiple statements are not allowed');
  }
  if (WRITE_RE.test(trimmed)) {
    throw new Error('Only read-only SELECT queries are allowed');
  }
  if (!/^\s*(WITH\b[\s\S]+)?SELECT\b/i.test(trimmed)) {
    throw new Error('Only SELECT (or WITH … SELECT) statements are allowed');
  }
  return trimmed;
}

export const dbQueryTool: ToolDefinition = {
  name: 'db_query',
  description:
    'Safe read-only DB query. Pass sql (SELECT only) or table+limit.',
  schema: DbQuerySchema,
  async invoke(args, ctx) {
    const parsed = DbQuerySchema.parse(args);
    let sql: string;
    if (parsed.sql?.trim()) {
      sql = assertReadOnlySql(parsed.sql);
    } else {
      const table = parsed.table!.trim();
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(table)) {
        throw new Error('Invalid table name');
      }
      sql = `SELECT * FROM ${table} LIMIT ${parsed.limit}`;
    }
    const rows = ctx.db.prepare(sql).all();
    return { rows, count: rows.length };
  },
};
