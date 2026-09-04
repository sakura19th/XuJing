import { Hono } from 'hono';
import { streamSSE } from 'hono/streaming';
import { randomUUID } from 'node:crypto';
import { StubProvider } from '@xujing/llm';
import {
  listSessionRuntimes,
  OrchestratorBus,
  planGoal,
  runWriterLoop,
  toSseData,
  upsertSessionRuntime,
} from '@xujing/orchestrator';
import type { AppState } from '../state.js';
import { requireProject } from '../state.js';
import {
  maskApiKey,
  readLlmToml,
  writeLlmToml,
} from '../settings/llm-toml.js';
import { openGlobalCraftsDb } from '@xujing/db';
import type { LlmConfig } from '@xujing/core';
import os from 'node:os';
import path from 'node:path';

function defaultGlobalCraftsPath(): string {
  return path.join(os.homedir(), '.xujing', 'global_crafts.db');
}

type Vars = { state: AppState };

export function registerApiRoutes(app: Hono<{ Variables: Vars }>): void {
  app.get('/api/proposals', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      const rows = p.db
        .prepare(
          `SELECT id, project_id, session_id, agent_id, status, created_at, updated_at
           FROM proposals WHERE project_id = ? ORDER BY updated_at DESC LIMIT 100`,
        )
        .all(p.id);
      return c.json({ proposals: rows });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/proposals', async (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      const body = (await c.req.json()) as {
        narrative?: string;
        agent_id?: string;
        session_id?: string;
        changes?: unknown[];
      };
      const id = randomUUID();
      await p.queue.run(() => {
        p.db
          .prepare(
            `INSERT INTO proposals
               (id, project_id, session_id, agent_id, status, narrative, changes_json)
             VALUES (?, ?, ?, ?, 'pending', ?, ?)`,
          )
          .run(
            id,
            p.id,
            body.session_id ?? '',
            body.agent_id ?? 'manual',
            body.narrative ?? '',
            JSON.stringify(body.changes ?? []),
          );
      });
      return c.json({ id, status: 'pending' });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/proposals/:id/approve', async (c) => {
    return setProposalStatus(c, 'approved');
  });

  app.post('/api/proposals/:id/reject', async (c) => {
    return setProposalStatus(c, 'rejected');
  });

  app.get('/api/sessions', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      const runtime = listSessionRuntimes(p.db, p.id);
      const sessions = p.db
        .prepare(
          `SELECT id, path, created_at FROM sessions
           WHERE project_id = ? ORDER BY created_at DESC LIMIT 100`,
        )
        .all(p.id);
      return c.json({ sessions, runtime });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/chat', async (c) => {
    const state = c.get('state');
    let body: { message?: string; agent?: string; chapterNo?: number };
    try {
      body = (await c.req.json()) as typeof body;
    } catch {
      return c.json({ error: 'invalid json' }, 400);
    }
    if (!body.message?.trim()) {
      return c.json({ error: 'message required' }, 400);
    }

    return streamSSE(c, async (stream) => {
      try {
        const p = requireProject(state, c.req.query('project'));
        const sessionId = randomUUID();
        const bus = new OrchestratorBus();
        const message = body.message!.trim();

        // Goal heuristic when message looks like a multi-step brief
        const plan = planGoal(message);
        upsertSessionRuntime(p.db, {
          sessionId,
          projectId: p.id,
          agentThread: body.agent ?? 'director',
          goal: plan,
        });
        await stream.write(
          toSseData({
            type: 'goal_updated',
            phase: 'planning',
            items: plan.items.map((i) => ({
              id: i.id,
              status: i.status,
              title: i.title,
            })),
          }),
        );

        const chapterNo =
          body.chapterNo ??
          plan.items.find((i) => i.chapterNo != null)?.chapterNo ??
          1;

        // Prefer @xujing/agent when ready; stub chat via StubProvider + writer loop.
        // TODO(import @xujing/agent): replace stub path with real agent runtime.
        void new StubProvider();

        const result = await runWriterLoop({
          db: p.db,
          projectId: p.id,
          sessionId,
          chapterNo,
          brief: message,
          bus,
        });

        for (const ev of result.events) {
          await stream.write(toSseData(ev));
        }
      } catch (e) {
        await stream.write(
          toSseData({
            type: 'error',
            message: e instanceof Error ? e.message : String(e),
          }),
        );
      }
    });
  });

  // --- global crafts CRUD ---
  app.get('/api/global-crafts', (c) => {
    try {
      const db = openGlobalCraftsDb(defaultGlobalCraftsPath());
      try {
        const domain = c.req.query('domain') ?? 'paragraph_effect';
        const limit = Math.min(Number(c.req.query('limit') ?? 50), 500);
        const offset = Number(c.req.query('offset') ?? 0);
        const rows = db
          .prepare(
            `SELECT * FROM gc_effects WHERE domain = ? ORDER BY updated_at DESC LIMIT ? OFFSET ?`,
          )
          .all(domain, limit, offset);
        const total = (
          db
            .prepare(`SELECT COUNT(*) AS c FROM gc_effects WHERE domain = ?`)
            .get(domain) as { c: number }
        ).c;
        return c.json({ domain, total, offset, limit, effects: rows });
      } finally {
        db.close();
      }
    } catch (e) {
      return c.json({ error: String(e) }, 500);
    }
  });

  app.post('/api/global-crafts', async (c) => {
    try {
      const body = (await c.req.json()) as {
        domain?: string;
        name?: string;
        slug?: string;
        when_to_use?: string;
        prompt_block?: string;
        profile_json?: string;
      };
      const db = openGlobalCraftsDb(defaultGlobalCraftsPath());
      try {
        const id = randomUUID();
        const domain = body.domain ?? 'paragraph_effect';
        const name = body.name ?? 'untitled';
        const slug =
          body.slug ??
          name
            .toLowerCase()
            .replace(/[^\p{L}\p{N}]+/gu, '-')
            .slice(0, 80);
        db.prepare(
          `INSERT INTO gc_effects (id, domain, slug, name, when_to_use, prompt_block, profile_json)
           VALUES (?, ?, ?, ?, ?, ?, ?)`,
        ).run(
          id,
          domain,
          slug,
          name,
          body.when_to_use ?? '',
          body.prompt_block ?? '',
          body.profile_json ?? '{}',
        );
        return c.json({ id });
      } finally {
        db.close();
      }
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.put('/api/global-crafts/:id', async (c) => {
    try {
      const body = (await c.req.json()) as Record<string, unknown>;
      const db = openGlobalCraftsDb(defaultGlobalCraftsPath());
      try {
        const sets: string[] = [];
        const vals: unknown[] = [];
        for (const key of [
          'name',
          'slug',
          'when_to_use',
          'prompt_block',
          'profile_json',
          'domain',
        ]) {
          if (key in body) {
            sets.push(`${key} = ?`);
            vals.push(body[key]);
          }
        }
        if (!sets.length) return c.json({ error: 'no fields' }, 400);
        sets.push(`updated_at = datetime('now')`);
        vals.push(c.req.param('id'));
        db.prepare(
          `UPDATE gc_effects SET ${sets.join(', ')} WHERE id = ?`,
        ).run(...vals);
        return c.json({ ok: true });
      } finally {
        db.close();
      }
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.delete('/api/global-crafts/:id', (c) => {
    try {
      const db = openGlobalCraftsDb(defaultGlobalCraftsPath());
      try {
        db.prepare('DELETE FROM gc_effects WHERE id = ?').run(c.req.param('id'));
        return c.json({ ok: true });
      } finally {
        db.close();
      }
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/settings/llm', (c) => {
    const cfg = readLlmToml();
    const masked: LlmConfig = {
      ...cfg,
      profiles: Object.fromEntries(
        Object.entries(cfg.profiles).map(([k, v]) => [
          k,
          { ...v, api_key: maskApiKey(v.api_key) },
        ]),
      ),
    };
    return c.json(masked);
  });

  app.put('/api/settings/llm', async (c) => {
    try {
      const body = (await c.req.json()) as LlmConfig;
      const existing = readLlmToml();
      // Preserve unmasked keys when client sends masked values
      for (const [name, profile] of Object.entries(body.profiles ?? {})) {
        if (
          profile.api_key.includes('…') &&
          existing.profiles[name]?.api_key
        ) {
          profile.api_key = existing.profiles[name]!.api_key;
        }
      }
      writeLlmToml(body);
      return c.json({ ok: true });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });
}

async function setProposalStatus(
  c: {
    get: (k: 'state') => AppState;
    req: {
      param: (k: string) => string;
      query: (k: string) => string | undefined;
    };
    json: (body: unknown, status?: number) => Response;
  },
  status: 'approved' | 'rejected',
) {
  try {
    const p = requireProject(c.get('state'), c.req.query('project'));
    await p.queue.run(() => {
      const info = p.db
        .prepare('SELECT id FROM proposals WHERE id = ? AND project_id = ?')
        .get(c.req.param('id'), p.id);
      if (!info) throw new Error('not found');
      p.db
        .prepare(
          `UPDATE proposals SET status = ?, updated_at = datetime('now') WHERE id = ?`,
        )
        .run(status, c.req.param('id'));
    });
    return c.json({ ok: true, status });
  } catch (e) {
    return c.json({ error: String(e) }, 400);
  }
}
