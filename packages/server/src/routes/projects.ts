import { Hono } from 'hono';
import { listTables } from '@xujing/db';
import { randomUUID } from 'node:crypto';
import {
  EDITABLE_TABLES,
  isEditableTable,
  isSafeIdent,
} from '../editable-tables.js';
import type { AppState } from '../state.js';
import { openProject, requireProject } from '../state.js';

type Vars = { state: AppState };

function projectFromQuery(c: { req: { query: (k: string) => string | undefined } }): string | undefined {
  return c.req.query('project');
}

export function registerProjectRoutes(app: Hono<{ Variables: Vars }>): void {
  app.get('/api/health', (c) => c.json({ ok: true }));

  app.get('/api/meta', (c) => {
    const state = c.get('state');
    let projectName = '';
    try {
      const p = requireProject(state);
      projectName = p.name;
    } catch {
      projectName = '';
    }
    return c.json({
      name: '虚静',
      project: projectName,
      version: state.version,
    });
  });

  app.get('/api/projects', (c) => {
    const state = c.get('state');
    return c.json({ projects: listKnownProjectsSafe(state) });
  });

  app.post('/api/projects', async (c) => {
    const state = c.get('state');
    const body = (await c.req.json().catch(() => ({}))) as { path?: string };
    if (!body.path) return c.json({ error: 'path required' }, 400);
    try {
      const p = openProject(state, body.path);
      state.defaultProjectRoot = p.root;
      return c.json({ id: p.id, name: p.name, root: p.root });
    } catch (e) {
      return c.json(
        { error: e instanceof Error ? e.message : String(e) },
        400,
      );
    }
  });

  app.get('/api/chapters', (c) => {
    try {
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const rows = p.db
        .prepare(
          `SELECT id, chapter_no, title, word_count, status
           FROM chapters WHERE project_id = ? ORDER BY chapter_no`,
        )
        .all(p.id);
      return c.json(rows);
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/chapters/:id', (c) => {
    try {
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const row = p.db
        .prepare('SELECT * FROM chapters WHERE id = ? AND project_id = ?')
        .get(c.req.param('id'), p.id);
      if (!row) return c.json({ error: 'not found' }, 404);
      return c.json(row);
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.put('/api/chapters/:id/draft', async (c) => {
    const state = c.get('state');
    try {
      const p = requireProject(state, projectFromQuery(c));
      const body = (await c.req.json()) as {
        title?: string;
        body?: string;
        note?: string;
      };
      await p.queue.run(() => {
        const cur = p.db
          .prepare('SELECT * FROM chapters WHERE id = ? AND project_id = ?')
          .get(c.req.param('id'), p.id) as
          | {
              id: string;
              title: string;
              body: string;
              word_count: number;
              version: number;
            }
          | undefined;
        if (!cur) throw new Error('not found');
        const title = body.title ?? cur.title;
        const text = body.body ?? cur.body;
        const wordCount = [...text].length;
        const version = (cur.version ?? 1) + 1;
        p.db
          .prepare(
            `UPDATE chapters SET title = ?, body = ?, word_count = ?, version = ?,
             updated_at = datetime('now') WHERE id = ?`,
          )
          .run(title, text, wordCount, version, cur.id);
        const revNo =
          (
            p.db
              .prepare(
                'SELECT COALESCE(MAX(rev_no), 0) AS n FROM chapter_body_revisions WHERE chapter_id = ?',
              )
              .get(cur.id) as { n: number }
          ).n + 1;
        p.db
          .prepare(
            `INSERT INTO chapter_body_revisions
               (id, chapter_id, project_id, rev_no, title, body, word_count, source, note)
             VALUES (?, ?, ?, ?, ?, ?, ?, 'web', ?)`,
          )
          .run(
            randomUUID(),
            cur.id,
            p.id,
            revNo,
            title,
            text,
            wordCount,
            body.note ?? 'draft',
          );
      });
      return c.json({ ok: true });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/chapters/:id/commit', async (c) => {
    const state = c.get('state');
    try {
      const p = requireProject(state, projectFromQuery(c));
      const chapterId = c.req.param('id');
      const proposalId = await p.queue.run(() => {
        const ch = p.db
          .prepare('SELECT * FROM chapters WHERE id = ? AND project_id = ?')
          .get(chapterId, p.id) as
          | { id: string; chapter_no: number; title: string; body: string }
          | undefined;
        if (!ch) throw new Error('not found');
        const id = randomUUID();
        p.db
          .prepare(
            `INSERT INTO proposals
               (id, project_id, session_id, agent_id, status, narrative, changes_json, audit_json)
             VALUES (?, ?, '', 'manual', 'approved', ?, ?, ?)`,
          )
          .run(
            id,
            p.id,
            ch.body,
            JSON.stringify([
              {
                kind: 'chapter_body',
                chapter_id: ch.id,
                chapter_no: ch.chapter_no,
              },
            ]),
            JSON.stringify({ verdict: 'green', source: 'manual_commit' }),
          );
        p.db
          .prepare(
            `UPDATE proposals SET status = 'committed', updated_at = datetime('now') WHERE id = ?`,
          )
          .run(id);
        p.db
          .prepare(
            `UPDATE chapters SET status = 'committed', updated_at = datetime('now') WHERE id = ?`,
          )
          .run(ch.id);
        return id;
      });
      return c.json({ ok: true, proposalId });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/outline/tree', (c) => {
    try {
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const volumes = p.db
        .prepare(
          `SELECT v.id, v.title, v.volume_no, v.doc_id
           FROM outline_volumes v
           JOIN outline_docs d ON d.id = v.doc_id
           WHERE d.project_id = ?
           ORDER BY v.volume_no`,
        )
        .all(p.id) as Array<{
        id: string;
        title: string;
        volume_no: number;
        doc_id: string;
      }>;
      const chapters = p.db
        .prepare(
          `SELECT c.id, c.volume_id, c.chapter_no, c.title, c.core_event
           FROM outline_chapters c
           JOIN outline_docs d ON d.id = c.doc_id
           WHERE d.project_id = ?
           ORDER BY c.chapter_no`,
        )
        .all(p.id) as Array<{
        id: string;
        volume_id: string | null;
        chapter_no: number;
        title: string;
        core_event: string;
      }>;
      const bodyByOutline = new Map(
        (
          p.db
            .prepare(
              `SELECT id, outline_chapter_id, status, word_count FROM chapters WHERE project_id = ?`,
            )
            .all(p.id) as Array<{
            id: string;
            outline_chapter_id: string;
            status: string;
            word_count: number;
          }>
        ).map((r) => [r.outline_chapter_id, r]),
      );
      const tree = volumes.map((v) => ({
        ...v,
        chapters: chapters
          .filter((ch) => ch.volume_id === v.id)
          .map((ch) => {
            const body = bodyByOutline.get(ch.id);
            const light = !body
              ? 'grey'
              : body.status === 'committed'
                ? 'green'
                : body.word_count > 0
                  ? 'yellow'
                  : 'grey';
            return {
              ...ch,
              status_light: light,
              body_status: body?.status,
              body_chapter_id: body?.id ?? null,
            };
          }),
      }));
      const orphans = chapters
        .filter((ch) => !ch.volume_id || !volumes.some((v) => v.id === ch.volume_id))
        .map((ch) => {
          const body = bodyByOutline.get(ch.id);
          return {
            ...ch,
            status_light: body?.status === 'committed' ? 'green' : 'grey',
            body_chapter_id: body?.id ?? null,
          };
        });
      return c.json({ volumes: tree, orphan_chapters: orphans });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/db/tables', (c) => {
    try {
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const tables = listTables(p.db).map((name) => ({
        name,
        editable: isEditableTable(name),
      }));
      return c.json({ tables, editable_tables: EDITABLE_TABLES });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/db/:table', (c) => {
    try {
      const table = c.req.param('table');
      if (!isSafeIdent(table)) return c.json({ error: 'bad table' }, 400);
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const limit = Math.min(Number(c.req.query('limit') ?? 50), 500);
      const offset = Number(c.req.query('offset') ?? 0);
      const rows = p.db
        .prepare(`SELECT * FROM ${table} LIMIT ? OFFSET ?`)
        .all(limit, offset);
      return c.json({
        table,
        editable: isEditableTable(table),
        rows,
        limit,
        offset,
      });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/db/:table', async (c) => {
    try {
      const table = c.req.param('table');
      if (!isEditableTable(table) || !isSafeIdent(table)) {
        return c.json({ error: 'table not editable' }, 403);
      }
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const fields = (await c.req.json()) as Record<string, unknown>;
      const id = await p.queue.run(() => insertRow(p.db, table, fields));
      return c.json({ id });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.patch('/api/db/:table/:id', async (c) => {
    try {
      const table = c.req.param('table');
      if (!isEditableTable(table) || !isSafeIdent(table)) {
        return c.json({ error: 'table not editable' }, 403);
      }
      const p = requireProject(c.get('state'), projectFromQuery(c));
      const fields = (await c.req.json()) as Record<string, unknown>;
      await p.queue.run(() =>
        updateRow(p.db, table, c.req.param('id'), fields),
      );
      return c.json({ ok: true });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.delete('/api/db/:table/:id', async (c) => {
    try {
      const table = c.req.param('table');
      if (!isEditableTable(table) || !isSafeIdent(table)) {
        return c.json({ error: 'table not editable' }, 403);
      }
      const p = requireProject(c.get('state'), projectFromQuery(c));
      await p.queue.run(() => {
        p.db.prepare(`DELETE FROM ${table} WHERE id = ?`).run(c.req.param('id'));
      });
      return c.json({ ok: true });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });
}

function listKnownProjectsSafe(state: AppState) {
  return [...state.projects.values()].map((p) => ({
    id: p.id,
    name: p.name,
    root: p.root,
  }));
}

function insertRow(
  db: import('better-sqlite3').Database,
  table: string,
  fields: Record<string, unknown>,
): string {
  const id = String(fields.id ?? randomUUID());
  const cols = ['id'];
  const vals: unknown[] = [id];
  for (const [k, v] of Object.entries(fields)) {
    if (k === 'id' || !isSafeIdent(k)) continue;
    cols.push(k);
    vals.push(v == null ? null : typeof v === 'object' ? JSON.stringify(v) : v);
  }
  db.prepare(
    `INSERT INTO ${table} (${cols.join(',')}) VALUES (${cols.map(() => '?').join(',')})`,
  ).run(...vals);
  return id;
}

function updateRow(
  db: import('better-sqlite3').Database,
  table: string,
  id: string,
  fields: Record<string, unknown>,
): void {
  const sets: string[] = [];
  const vals: unknown[] = [];
  for (const [k, v] of Object.entries(fields)) {
    if (k === 'id' || !isSafeIdent(k)) continue;
    sets.push(`${k} = ?`);
    vals.push(v == null ? null : typeof v === 'object' ? JSON.stringify(v) : v);
  }
  if (!sets.length) throw new Error('no fields');
  vals.push(id);
  db.prepare(`UPDATE ${table} SET ${sets.join(', ')} WHERE id = ?`).run(...vals);
}
