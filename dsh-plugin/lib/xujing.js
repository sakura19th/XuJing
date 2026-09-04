// Helpers for the dsh-xujing plugin. Pure (no ctx) where possible so they are unit-testable.
import { DatabaseSync } from 'node:sqlite';
import { readFileSync, existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { homedir } from 'node:os';

/** Default TypeScript server URL (override with XUJING_URL or plugin config.baseUrl). */
export function resolveApiUrl(config) {
  const fromCfg = config?.baseUrl || config?.xujingUrl;
  const fromEnv = process.env.XUJING_URL;
  return String(fromCfg || fromEnv || 'http://127.0.0.1:7878').replace(/\/$/, '');
}

export function resolveAuthToken(config) {
  return String(config?.token || process.env.XUJING_TOKEN || '').trim();
}

export function apiHeaders(config) {
  const headers = { 'content-type': 'application/json', accept: 'application/json' };
  const token = resolveAuthToken(config);
  if (token) headers.authorization = `Bearer ${token}`;
  return headers;
}

/** Single-quote a value for a PowerShell `pwsh -Command` argument ('' escapes a quote). */
export function pwshQuote(value) {
  return `'${String(value).replace(/'/g, "''")}'`;
}

/** Resolve the xujing project dir: explicit config wins, then the calling session's cwd. */
export function resolveProject(config, exec) {
  const explicit = config?.projectDir;
  if (explicit && explicit.trim() !== '') return resolve(explicit.trim());
  const cwd = exec?.agent?.session?.header?.cwd;
  return cwd ? resolve(cwd) : process.cwd();
}

/** Walk upward from a dir to find a repo root (pnpm-workspace or Cargo.toml). */
export function resolveRepo(startDir) {
  let dir = resolve(startDir);
  for (;;) {
    if (
      existsSync(join(dir, 'pnpm-workspace.yaml')) ||
      existsSync(join(dir, 'Cargo.toml'))
    ) {
      return dir;
    }
    const parent = dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
}

const BIN_CANDIDATES = (bin) => [
  bin,
  join(homedir(), '.local', 'bin', 'xujing'),
  join(homedir(), '.cargo', 'bin', 'xujing.exe'),
  join(homedir(), '.cargo', 'bin', 'xujing'),
];

/** Return the first existing binary path, else the configured name (PATH lookup). */
export function resolveBin(config, repo) {
  const configured = config?.xujingBin || 'xujing';
  for (const candidate of [configured, ...(repo ? BIN_CANDIDATES(configured).slice(1) : [])]) {
    if (candidate === configured && !isExplicitPath(candidate)) continue;
    if (isExplicitPath(candidate) && existsSync(candidate)) return candidate;
  }
  if (repo) {
    for (const p of [
      'packages/cli/dist/bin.js',
      'target/release/xujing.exe',
      'target/debug/xujing.exe',
      'target/release/xujing',
      'target/debug/xujing',
    ]) {
      const full = join(repo, p);
      if (existsSync(full)) return full;
    }
  }
  return configured;
}

function isExplicitPath(p) {
  return p.includes('/') || p.includes('\\') || p.startsWith('.');
}

/** Legacy CLI helper (prefer HTTP). Kept for preferCli / fallback. */
export function buildExecCommand({ bin, project, message, session, autoConfirm = true, gate, maxTurns, out }) {
  const runner = bin.endsWith('.js') ? `node ${pwshQuote(bin)}` : `& ${pwshQuote(bin)}`;
  let cmd = `${runner} exec --project ${pwshQuote(project)} --message ${pwshQuote(message)}`;
  if (session) cmd += ` --session ${pwshQuote(session)}`;
  if (!autoConfirm) cmd += ` --auto-confirm ${autoConfirm}`;
  if (gate) cmd += ` --gate ${pwshQuote(gate)}`;
  if (Number.isInteger(maxTurns) && maxTurns > 0) cmd += ` --max-turns ${maxTurns}`;
  if (out) cmd += ` --out ${pwshQuote(out)}`;
  return cmd;
}

export function buildBuildCommand() {
  return 'pnpm -r run build';
}

/** Parse JSON from `xujing exec --out` or HTTP chat summary. */
export function parseExecReport(jsonText) {
  if (!jsonText || jsonText.trim() === '') return null;
  try {
    const raw = JSON.parse(jsonText);
    return {
      ok: raw.ok === true || raw.status === 'committed' || Boolean(raw.proposalId),
      sessionId: raw.session_id || raw.sessionId || '',
      goalStatus: raw.goal_status ?? raw.goalStatus ?? null,
      chapters: Array.isArray(raw.chapters)
        ? raw.chapters.map((c) => ({
            chapterNo: c.chapter_no ?? c.chapterNo,
            title: c.title ?? '',
            wordCount: c.word_count ?? c.wordCount ?? 0,
            status: c.status ?? '',
          }))
        : [],
      errors: Array.isArray(raw.errors) ? raw.errors : [],
      narrativeTail: raw.narrative_tail ?? raw.narrativeTail ?? '',
      outPath: raw.out_path ?? null,
      proposalId: raw.proposalId ?? raw.proposal_id ?? null,
    };
  } catch {
    return null;
  }
}

/** Mask an llm.toml: return only non-secret profile facts. */
export function summarizeLlmToml(text) {
  if (!text) return { default: '', profiles: [] };
  const default_ = /^\s*default\s*=\s*"([^"]*)"/m.exec(text)?.[1] ?? '';
  const profiles = [];
  const re = /\[llm\.profiles\.([^\]]+)\]\s*\n([\s\S]*?)(?=\n\[|$)/g;
  let m;
  while ((m = re.exec(text)) !== null) {
    const name = m[1];
    const block = m[2];
    const pick = (k) => new RegExp(`^\\s*${k}\\s*=\\s*"([^"]*)"`, 'm').exec(block)?.[1] ?? '';
    profiles.push({ name, provider: pick('provider'), model: pick('model'), baseUrl: pick('base_url') });
  }
  return { default: default_, profiles };
}

const READ_ONLY_SQL = /^\s*(select|pragma|explain)\b/i;

/** Run a read-only SQL query against a xujing world.db. Returns { columns, rows, truncated }. */
export function queryWorldDb(dbPath, sql, maxRows = 200) {
  const trimmed = (sql || '').trim();
  if (!READ_ONLY_SQL.test(trimmed)) {
    throw new Error('only read-only SELECT/PRAGMA/EXPLAIN statements are allowed');
  }
  if (/;\s*\S/.test(trimmed.replace(/;\s*$/, ''))) {
    throw new Error('only a single statement is allowed');
  }
  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const stmt = db.prepare(trimmed);
    const all = stmt.all();
    let columns = [];
    if (typeof stmt.columns === 'function') {
      columns = stmt.columns().map((c) => c.name);
    } else if (all.length > 0) {
      columns = Object.keys(all[0]);
    }
    const truncated = all.length > maxRows;
    const rows = truncated ? all.slice(0, maxRows) : all;
    return { columns, rows: rows.map((r) => ({ ...r })), truncated, total: all.length };
  } finally {
    db.close();
  }
}

export function listTables(dbPath) {
  return queryWorldDb(
    dbPath,
    "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    1000,
  ).rows.map((r) => r.name);
}

export function readChapters(dbPath, includeBody = false) {
  const cols = includeBody
    ? 'chapter_no, title, word_count, status, body'
    : 'chapter_no, title, word_count, status';
  return queryWorldDb(dbPath, `SELECT ${cols} FROM chapters ORDER BY chapter_no ASC`, 500);
}

export function readTextFile(path) {
  return readFileSync(path, 'utf8');
}

// —— HTTP API helpers (preferred over spawning TUI/CLI) ——

export async function apiFetch(config, method, pathAndQuery, body) {
  const base = resolveApiUrl(config);
  const url = `${base}${pathAndQuery.startsWith('/') ? pathAndQuery : `/${pathAndQuery}`}`;
  const res = await fetch(url, {
    method,
    headers: apiHeaders(config),
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = { raw: text };
  }
  if (!res.ok) {
    const err = json?.error || text || res.statusText;
    throw new Error(`HTTP ${res.status}: ${err}`);
  }
  return json;
}

export async function ensureProjectOpen(config, project) {
  return apiFetch(config, 'POST', '/api/projects', { path: project });
}

export async function postChat(config, project, message, opts = {}) {
  const q = new URLSearchParams({ project });
  const base = resolveApiUrl(config);
  const res = await fetch(`${base}/api/chat?${q}`, {
    method: 'POST',
    headers: { ...apiHeaders(config), accept: 'text/event-stream' },
    body: JSON.stringify({
      message,
      agent: opts.agent,
      chapterNo: opts.chapterNo,
    }),
  });
  if (!res.ok) {
    const text = await res.text();
    throw new Error(`chat HTTP ${res.status}: ${text}`);
  }
  const events = [];
  const reader = res.body?.getReader?.();
  if (!reader) {
    const text = await res.text();
    return { events, raw: text, narrativeTail: text.slice(-500) };
  }
  const decoder = new TextDecoder();
  let buf = '';
  let narrative = '';
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    const parts = buf.split(/\n\n/);
    buf = parts.pop() ?? '';
    for (const chunk of parts) {
      const dataLine = chunk
        .split(/\r?\n/)
        .find((l) => l.startsWith('data:'));
      if (!dataLine) continue;
      const payload = dataLine.slice(5).trim();
      try {
        const ev = JSON.parse(payload);
        events.push(ev);
        if (typeof ev.text === 'string') narrative += ev.text;
        if (ev.type === 'narrative' && typeof ev.delta === 'string') narrative += ev.delta;
        if (ev.type === 'error') throw new Error(ev.message || 'chat error');
      } catch (e) {
        if (e instanceof Error && e.message !== 'Unexpected end of JSON input') {
          if (String(e.message).includes('chat error') || !String(e).includes('JSON')) throw e;
        }
      }
    }
  }
  return { events, narrativeTail: narrative.slice(-2000) };
}

export async function listPendingProposals(config, project) {
  const q = new URLSearchParams({ project });
  const data = await apiFetch(config, 'GET', `/api/proposals?${q}`);
  const rows = data?.proposals ?? data ?? [];
  return (Array.isArray(rows) ? rows : []).filter((r) => r.status === 'pending');
}

export async function approveProposalHttp(config, project, id) {
  const q = new URLSearchParams({ project });
  return apiFetch(config, 'POST', `/api/proposals/${encodeURIComponent(id)}/approve?${q}`, {});
}

export async function rejectProposalHttp(config, project, id) {
  const q = new URLSearchParams({ project });
  return apiFetch(config, 'POST', `/api/proposals/${encodeURIComponent(id)}/reject?${q}`, {});
}

/** Map a proposal row into a gate-card shaped object for DSH UX. */
export function proposalToGateCard(proposal) {
  return {
    gateId: proposal.id,
    kind: 'proposal',
    questions: [
      {
        id: 'pending',
        header: '拟写入审批',
        question: `批准提案 ${proposal.id}？`,
        options: [
          { label: '批准并入库', description: 'approve + commit' },
          { label: '拒绝', description: 'reject' },
        ],
      },
    ],
    context: {
      objective: proposal.agent_id || proposal.agentId || '',
      summary: `status=${proposal.status} session=${proposal.session_id || ''}`,
      proposal,
    },
  };
}

// —— legacy `--gate dsh` mailbox (fallback when HTTP server unavailable) ——

export function gateFilePath(project) {
  return join(project, '.xujing', 'gate.json');
}

export function gateAnswerPath(project) {
  return join(project, '.xujing', 'gate.answer.json');
}

export function choiceToIndex(choice) {
  if (choice === undefined || choice === null) return null;
  const s = String(choice).trim().toLowerCase();
  if (s === 'a') return 0;
  if (s === 'b') return 1;
  if (s === 'c') return 2;
  if (/^\d+$/.test(s)) {
    const n = parseInt(s, 10);
    return Number.isInteger(n) && n >= 0 ? n : null;
  }
  return null;
}

export function parseGateCard(jsonText) {
  if (!jsonText || jsonText.trim() === '') return null;
  try {
    const raw = JSON.parse(jsonText);
    return {
      gateId: raw.gate_id || raw.gateId || '',
      kind: raw.kind || '',
      questions: Array.isArray(raw.questions) ? raw.questions : [],
      context: raw.context && typeof raw.context === 'object' ? raw.context : {},
    };
  } catch {
    return null;
  }
}

export function buildGateAnswerJson(gateId, answers) {
  return JSON.stringify({ gate_id: gateId, answers }, null, 0);
}
