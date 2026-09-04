/**
 * Minimal model-compare workbench stub.
 * Persists runs under project `.xujing/compare_runs/*.json` for admin UI.
 */
import { Hono } from 'hono';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import type { AppState } from '../state.js';
import { requireProject } from '../state.js';
import { readLlmToml } from '../settings/llm-toml.js';

type Vars = { state: AppState };

const PREVIEW_MAX = 48;

export interface CompareRunSnapshot {
  id: string;
  status: 'running' | 'done' | 'failed';
  prompt: string;
  system: string;
  auditor: string;
  generators: string[];
  candidates: Array<{
    index: number;
    profile: string;
    model: string;
    text: string;
    error?: string | null;
    done: boolean;
  }>;
  ranking: number[];
  best_index?: number | null;
  verdict?: string;
  auditing?: boolean;
  error?: string | null;
  mode?: string;
  chapter_no?: number | null;
  enable_tools?: boolean;
  created_at: string;
}

function compareDir(projectRoot: string): string {
  return path.join(projectRoot, '.xujing', 'compare_runs');
}

function runPath(projectRoot: string, id: string): string {
  if (!/^[0-9a-fA-F-]{8,64}$/.test(id)) {
    throw new Error('invalid compare run id');
  }
  return path.join(compareDir(projectRoot), `${id}.json`);
}

function truncatePreview(s: string): string {
  const t = s.trim();
  if (!t) return '';
  const chars = [...t];
  if (chars.length <= PREVIEW_MAX) return t;
  return chars.slice(0, PREVIEW_MAX).join('') + '…';
}

function formatTime(ms: string): string {
  const n = Number(ms);
  if (!Number.isFinite(n)) return ms;
  try {
    return new Date(n).toISOString().replace('T', ' ').slice(0, 19);
  } catch {
    return ms;
  }
}

function toListItem(snap: CompareRunSnapshot) {
  const best =
    snap.best_index != null
      ? snap.candidates[snap.best_index]?.profile
      : undefined;
  return {
    id: snap.id,
    status: snap.status,
    mode: snap.mode ?? 'body',
    chapter_no: snap.chapter_no ?? null,
    created_at: snap.created_at,
    created_at_fmt: formatTime(snap.created_at),
    auditor: snap.auditor,
    generators: snap.generators,
    preview: truncatePreview(snap.prompt),
    best_profile: best ?? null,
  };
}

function listRuns(projectRoot: string) {
  const dir = compareDir(projectRoot);
  if (!fs.existsSync(dir)) return [];
  const items = [];
  for (const name of fs.readdirSync(dir)) {
    if (!name.endsWith('.json')) continue;
    try {
      const snap = JSON.parse(
        fs.readFileSync(path.join(dir, name), 'utf8'),
      ) as CompareRunSnapshot;
      items.push(toListItem(snap));
    } catch {
      /* skip corrupt */
    }
  }
  items.sort((a, b) => {
    const ta = Number(a.created_at) || 0;
    const tb = Number(b.created_at) || 0;
    return tb - ta || b.id.localeCompare(a.id);
  });
  return items;
}

function saveRun(projectRoot: string, snap: CompareRunSnapshot): void {
  const dir = compareDir(projectRoot);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(runPath(projectRoot, snap.id), JSON.stringify(snap, null, 2));
}

export function registerCompareRoutes(app: Hono<{ Variables: Vars }>): void {
  app.get('/api/compare', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      return c.json({ runs: listRuns(p.root) });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.get('/api/compare/profiles', (c) => {
    const cfg = readLlmToml();
    const profiles = Object.entries(cfg.profiles)
      .map(([name, p]) => ({
        name,
        provider: p.provider,
        model: p.model,
        has_api_key: Boolean(p.api_key) || p.provider === 'stub',
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
    return c.json({
      default: cfg.default,
      default_auditor: cfg.routing.model_compare_audit || cfg.default,
      profiles,
      min_generators: 2,
      max_generators: 4,
      default_chapter_no: 1,
      mode_default: 'body',
      modes: [
        { id: 'body', label: '正文', needs_chapter: true, chapter_optional: false, needs_task: false },
        { id: 'free', label: '自由', needs_chapter: false, chapter_optional: true, needs_task: true },
      ],
    });
  });

  app.get('/api/compare/runs', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      return c.json(listRuns(p.root));
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/compare', async (c) => createCompareRun(c));
  app.post('/api/compare/runs', async (c) => createCompareRun(c));

  app.get('/api/compare/runs/:id', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      const id = c.req.param('id');
      const file = runPath(p.root, id);
      if (!fs.existsSync(file)) return c.json({ error: 'not found' }, 404);
      const snap = JSON.parse(fs.readFileSync(file, 'utf8')) as CompareRunSnapshot;
      return c.json(snap);
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });

  app.post('/api/compare/runs/:id/save', (c) => {
    try {
      const p = requireProject(c.get('state'), c.req.query('project'));
      const id = c.req.param('id');
      const file = runPath(p.root, id);
      if (!fs.existsSync(file)) return c.json({ error: 'not found' }, 404);
      // Stub: acknowledge save without writing chapters
      return c.json({ ok: true, output_id: id });
    } catch (e) {
      return c.json({ error: String(e) }, 400);
    }
  });
}

async function createCompareRun(c: {
  get: (k: 'state') => AppState;
  req: {
    query: (k: string) => string | undefined;
    json: () => Promise<unknown>;
  };
  json: (body: unknown, status?: number) => Response;
}) {
  try {
    const p = requireProject(c.get('state'), c.req.query('project'));
    const body = (await c.req.json()) as {
      prompt?: string;
      system?: string;
      generators?: string[];
      auditor?: string;
      mode?: string;
      chapter_no?: number;
      enable_tools?: boolean;
    };
    const generators = body.generators ?? [];
    if (generators.length < 1) {
      return c.json({ error: 'generators required' }, 400);
    }
    const id = randomUUID();
    const now = String(Date.now());
    const snap: CompareRunSnapshot = {
      id,
      status: 'done',
      prompt: body.prompt ?? '',
      system: body.system ?? '',
      auditor: body.auditor ?? 'default',
      generators,
      candidates: generators.map((profile, index) => ({
        index,
        profile,
        model: profile,
        text: `[stub] compare run for ${profile}`,
        error: null,
        done: true,
      })),
      ranking: generators.map((_, i) => i),
      best_index: 0,
      verdict: 'stub: no live LLM compare yet',
      auditing: false,
      error: null,
      mode: body.mode ?? 'body',
      chapter_no: body.chapter_no ?? null,
      enable_tools: body.enable_tools ?? false,
      created_at: now,
    };
    await p.queue.run(() => saveRun(p.root, snap));
    return c.json({ run_id: id, mode: snap.mode, chapter_no: snap.chapter_no });
  } catch (e) {
    return c.json({ error: String(e) }, 400);
  }
}
