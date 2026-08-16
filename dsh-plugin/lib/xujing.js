// Helpers for the dsh-xujing plugin. Pure (no ctx) where possible so they are unit-testable.
import { DatabaseSync } from 'node:sqlite';
import { readFileSync, existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { homedir } from 'node:os';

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

/** Walk upward from a dir to find a Cargo.toml (the xujing source repo root). */
export function resolveRepo(startDir) {
  let dir = resolve(startDir);
  for (;;) {
    if (existsSync(join(dir, 'Cargo.toml'))) return dir;
    const parent = dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
}

const BIN_CANDIDATES = (bin) => [
  bin,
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
    for (const p of ['target/release/xujing.exe', 'target/debug/xujing.exe', 'target/release/xujing', 'target/debug/xujing']) {
      const full = join(repo, p);
      if (existsSync(full)) return full;
    }
  }
  return configured; // fall back to PATH lookup
}

function isExplicitPath(p) {
  return p.includes('/') || p.includes('\\') || p.startsWith('.');
}

/** Build a PowerShell command that runs `xujing exec` headlessly. */
export function buildExecCommand({ bin, project, message, session, autoConfirm = true, gate, maxTurns, out }) {
  let cmd = `& ${pwshQuote(bin)} exec --project ${pwshQuote(project)} --message ${pwshQuote(message)}`;
  if (session) cmd += ` --session ${pwshQuote(session)}`;
  if (!autoConfirm) cmd += ` --auto-confirm ${autoConfirm}`; // default is true; only emit when false is explicit
  if (gate) cmd += ` --gate ${pwshQuote(gate)}`;
  if (Number.isInteger(maxTurns) && maxTurns > 0) cmd += ` --max-turns ${maxTurns}`;
  if (out) cmd += ` --out ${pwshQuote(out)}`;
  return cmd;
}

/** Build a PowerShell command that rebuilds xujing (release). */
export function buildBuildCommand(repo) {
  return `cargo build --release -p xujing-cli`;
}

/** Parse the JSON emitted by `xujing exec --out` into a normalized report. */
export function parseExecReport(jsonText) {
  if (!jsonText || jsonText.trim() === '') return null;
  try {
    const raw = JSON.parse(jsonText);
    return {
      ok: raw.ok === true,
      sessionId: raw.session_id || '',
      goalStatus: raw.goal_status ?? null,
      chapters: Array.isArray(raw.chapters)
        ? raw.chapters.map((c) => ({
            chapterNo: c.chapter_no,
            title: c.title ?? '',
            wordCount: c.word_count ?? 0,
            status: c.status ?? '',
          }))
        : [],
      errors: Array.isArray(raw.errors) ? raw.errors : [],
      narrativeTail: raw.narrative_tail ?? '',
      outPath: raw.out_path ?? null,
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
    const columns = stmt.columns().map((c) => c.name);
    const all = stmt.all();
    const truncated = all.length > maxRows;
    const rows = truncated ? all.slice(0, maxRows) : all;
    // node:sqlite rows may be null-prototype objects; keep them JSON-safe.
    return { columns, rows: rows.map((r) => ({ ...r })), truncated, total: all.length };
  } finally {
    db.close();
  }
}

/** List user tables in a world.db. */
export function listTables(dbPath) {
  return queryWorldDb(
    dbPath,
    "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    1000,
  ).rows.map((r) => r.name);
}

/** Convenience: read chapters as summary rows (body optional). */
export function readChapters(dbPath, includeBody = false) {
  const cols = includeBody
    ? 'chapter_no, title, word_count, status, body'
    : 'chapter_no, title, word_count, status';
  return queryWorldDb(dbPath, `SELECT ${cols} FROM chapters ORDER BY chapter_no ASC`, 500);
}

export function readTextFile(path) {
  return readFileSync(path, 'utf8');
}

// —— `--gate dsh` 门闩邮箱协议（纯逻辑，便于单测）——

/** xujing 写卡片、DSH 读卡片的邮箱路径。 */
export function gateFilePath(project) {
  return join(project, '.xujing', 'gate.json');
}

/** DSH 写答案、xujing 轮询读取的邮箱路径。 */
export function gateAnswerPath(project) {
  return join(project, '.xujing', 'gate.answer.json');
}

/** 答案选项 token → 0-based 下标；无效返回 null。 */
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

/** 解析 xujing 写的卡片 JSON（`gate.json`）为规范化对象；失败返回 null。 */
export function parseGateCard(jsonText) {
  if (!jsonText || jsonText.trim() === '') return null;
  try {
    const raw = JSON.parse(jsonText);
    return {
      gateId: raw.gate_id || '',
      kind: raw.kind || '',
      questions: Array.isArray(raw.questions) ? raw.questions : [],
      context: raw.context && typeof raw.context === 'object' ? raw.context : {},
    };
  } catch {
    return null;
  }
}

/** 由 answers 数组构造答案文件 JSON 字符串。`answers` = [{question_id, choice_index, note?}] */
export function buildGateAnswerJson(gateId, answers) {
  return JSON.stringify({ gate_id: gateId, answers }, null, 0);
}
