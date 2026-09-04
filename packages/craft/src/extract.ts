import type Database from 'better-sqlite3';
import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { openWorldDb } from '@xujing/db';
import type { LlmProvider } from '@xujing/llm';
import { systemMessage, userMessage } from '@xujing/llm';
import { createTemplateEngine } from '@xujing/templates';
import {
  EXTRACT_DOMAINS,
  isExtractDomain,
  type ExtractDomain,
} from './domains.js';
import {
  chunkByTokens,
  estimateTokens,
  readTextFileAuto,
} from './encoding.js';
import {
  persistGlobalCards,
  persistProjectCards,
  type CraftCard,
} from './persist.js';

/** Load extractor_* template via @xujing/templates when present. */
function loadExtractorSystem(domain: string): string | null {
  try {
    const engine = createTemplateEngine();
    for (const name of [
      `extractor_${domain}_task`,
      `extractor_${domain}_chunk`,
    ]) {
      try {
        return engine.render(name, { domain });
      } catch {
        /* try next */
      }
    }
  } catch {
    /* templates engine unavailable */
  }
  return null;
}

export type ExtractScope = 'project' | 'global';

export interface RunExtractOpts {
  projectRoot: string;
  domains: string[];
  scope: ExtractScope;
  /** Approx tokens per LLM chunk (default 8000). */
  chunkTokens?: number;
  /** Max concurrent domain jobs (default 2). */
  maxParallel?: number;
  llm?: LlmProvider;
  /** Override world.db path. */
  worldDbPath?: string;
  /** Override global crafts db path. */
  globalDbPath?: string;
  projectId?: string;
}

export interface ExtractRunResult {
  runId: string;
  status: 'done' | 'partial' | 'failed';
  domains: Record<
    string,
    { cards: number; ids: string[]; error?: string }
  >;
  runPath: string;
}

interface SourceFile {
  path: string;
  rel: string;
  text: string;
}

const FALLBACK_SYSTEM = `你是小说技法提取助手。根据给定文本，输出 JSON 对象（可包在数组里多条）：
{"title":"...","one_liner":"...","prompt_block":"...","profile":{}}
只输出 JSON，不要 markdown。`;

function listExtractorFiles(projectRoot: string): SourceFile[] {
  const root = path.join(projectRoot, 'extractor');
  if (!fs.existsSync(root)) return [];
  const out: SourceFile[] = [];
  const walk = (dir: string) => {
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        walk(full);
        continue;
      }
      if (!/\.(txt|md)$/i.test(ent.name)) continue;
      if (/^readme\./i.test(ent.name)) continue;
      const text = readTextFileAuto(full);
      out.push({
        path: full,
        rel: path.relative(projectRoot, full),
        text,
      });
    }
  };
  walk(root);
  return out;
}

function ensureProjectId(
  db: Database.Database,
  projectRoot: string,
  explicit?: string,
): string {
  if (explicit) return explicit;
  const idFile = path.join(projectRoot, '.xujing', 'project_id');
  if (fs.existsSync(idFile)) {
    return fs.readFileSync(idFile, 'utf8').trim();
  }
  const row = db
    .prepare('SELECT id FROM projects ORDER BY created_at LIMIT 1')
    .get() as { id: string } | undefined;
  if (row?.id) return row.id;
  const id = randomUUID();
  db.prepare(
    'INSERT INTO projects (id, name, root_path) VALUES (?, ?, ?)',
  ).run(id, path.basename(projectRoot), projectRoot);
  fs.mkdirSync(path.dirname(idFile), { recursive: true });
  fs.writeFileSync(idFile, id);
  return id;
}

function parseCards(raw: string, sourcePath: string): CraftCard[] {
  const trimmed = raw.trim();
  const jsonStart = trimmed.indexOf('{');
  const arrStart = trimmed.indexOf('[');
  let payload = trimmed;
  if (arrStart >= 0 && (jsonStart < 0 || arrStart < jsonStart)) {
    const end = trimmed.lastIndexOf(']');
    payload = trimmed.slice(arrStart, end >= 0 ? end + 1 : undefined);
  } else if (jsonStart >= 0) {
    const end = trimmed.lastIndexOf('}');
    payload = trimmed.slice(jsonStart, end >= 0 ? end + 1 : undefined);
  }
  try {
    const parsed = JSON.parse(payload) as unknown;
    const list = Array.isArray(parsed) ? parsed : [parsed];
    return list
      .filter((x): x is Record<string, unknown> => !!x && typeof x === 'object')
      .map((x) => ({
        title: String(x.title ?? 'untitled'),
        one_liner: String(x.one_liner ?? x.when_to_use ?? ''),
        prompt_block: String(x.prompt_block ?? ''),
        profile:
          typeof x.profile === 'object' && x.profile
            ? (x.profile as Record<string, unknown>)
            : {},
        source_path: sourcePath,
      }));
  } catch {
    return [
      {
        title: 'raw_extract',
        one_liner: '',
        prompt_block: trimmed.slice(0, 4000),
        profile: { parse_error: true },
        source_path: sourcePath,
      },
    ];
  }
}

async function extractDomain(
  domain: ExtractDomain,
  sources: SourceFile[],
  chunkTokens: number,
  llm: LlmProvider | undefined,
): Promise<CraftCard[]> {
  const system = loadExtractorSystem(domain) ?? FALLBACK_SYSTEM;

  const cards: CraftCard[] = [];
  for (const src of sources) {
    const chunks = chunkByTokens(src.text, chunkTokens);
    for (let i = 0; i < chunks.length; i++) {
      const chunk = chunks[i]!;
      if (!llm) {
        cards.push({
          title: `${domain}:${path.basename(src.rel)}#${i + 1}`,
          one_liner: `auto stub (${estimateTokens(chunk)} tok)`,
          prompt_block: chunk.slice(0, 1500),
          profile: { domain, stub: true },
          source_path: `${src.rel}#${i + 1}`,
        });
        continue;
      }
      const result = await llm.complete({
        model: 'default',
        messages: [
          systemMessage(system),
          userMessage(
            `domain=${domain}\nsource=${src.rel}\nchunk=${i + 1}/${chunks.length}\n\n${chunk}`,
          ),
        ],
      });
      cards.push(...parseCards(result.content, `${src.rel}#${i + 1}`));
    }
  }
  return cards;
}

async function mapPool<T, R>(
  items: T[],
  concurrency: number,
  fn: (item: T) => Promise<R>,
): Promise<R[]> {
  const results: R[] = new Array(items.length);
  let idx = 0;
  const workers = Array.from(
    { length: Math.max(1, concurrency) },
    async () => {
      while (idx < items.length) {
        const i = idx++;
        results[i] = await fn(items[i]!);
      }
    },
  );
  await Promise.all(workers);
  return results;
}

/**
 * Simplified /extract and /gc pipeline.
 * Intentionally simpler than Rust (~21k LOC) but a working end-to-end path.
 */
export async function runExtract(
  opts: RunExtractOpts,
): Promise<ExtractRunResult> {
  const domains = opts.domains
    .map((d) => d.trim())
    .filter(isExtractDomain);
  const useDomains =
    domains.length > 0 ? domains : ([...EXTRACT_DOMAINS] as ExtractDomain[]);
  const chunkTokens = opts.chunkTokens ?? 8000;
  const maxParallel = opts.maxParallel ?? 2;
  const sources = listExtractorFiles(opts.projectRoot);
  const runId = randomUUID();
  const runsDir = path.join(opts.projectRoot, '.xujing', 'extractor_runs');
  fs.mkdirSync(runsDir, { recursive: true });
  const runPath = path.join(runsDir, `${runId}.json`);

  const state: ExtractRunResult = {
    runId,
    status: 'done',
    domains: {},
    runPath,
  };
  fs.writeFileSync(
    runPath,
    JSON.stringify({ ...state, phase: 'started', sources: sources.map((s) => s.rel) }, null, 2),
  );

  if (sources.length === 0) {
    state.status = 'failed';
    fs.writeFileSync(
      runPath,
      JSON.stringify({ ...state, error: 'no extractor/ files' }, null, 2),
    );
    return state;
  }

  const worldDbPath =
    opts.worldDbPath ??
    path.join(opts.projectRoot, '.xujing', 'world.db');
  let db: Database.Database | null = null;
  let projectId = opts.projectId ?? '';
  if (opts.scope === 'project') {
    db = openWorldDb(worldDbPath);
    projectId = ensureProjectId(db, opts.projectRoot, opts.projectId);
  }

  const domainResults = await mapPool(useDomains, maxParallel, async (domain) => {
    try {
      const cards = await extractDomain(
        domain,
        sources,
        chunkTokens,
        opts.llm,
      );
      let ids: string[] = [];
      if (opts.scope === 'global') {
        ids = persistGlobalCards(domain, cards, opts.globalDbPath);
      } else if (db) {
        ids = persistProjectCards(db, projectId, domain, cards);
      }
      return { domain, cards: cards.length, ids } as const;
    } catch (e) {
      return {
        domain,
        cards: 0,
        ids: [] as string[],
        error: e instanceof Error ? e.message : String(e),
      } as const;
    }
  });

  let anyOk = false;
  let anyErr = false;
  for (const r of domainResults) {
    state.domains[r.domain] = {
      cards: r.cards,
      ids: r.ids,
      ...(r.error ? { error: r.error } : {}),
    };
    if (r.error) anyErr = true;
    else if (r.cards > 0) anyOk = true;
  }
  state.status = anyErr ? (anyOk ? 'partial' : 'failed') : 'done';

  if (db) db.close();
  fs.writeFileSync(runPath, JSON.stringify(state, null, 2));
  return state;
}

/** Resume helper: list prior run JSON files. */
export function listExtractRuns(projectRoot: string): string[] {
  const dir = path.join(projectRoot, '.xujing', 'extractor_runs');
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .filter((f) => f.endsWith('.json'))
    .map((f) => path.join(dir, f))
    .sort();
}
