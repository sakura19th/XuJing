// Tool registrations for the dsh-xujing plugin.
import { defineTool } from '@deepseek-ai/dsh-tools';
import { mkdirSync, readFileSync, existsSync, rmSync, writeFileSync, renameSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import {
  pwshQuote,
  resolveProject,
  resolveRepo,
  resolveBin,
  buildExecCommand,
  parseExecReport,
  summarizeLlmToml,
  queryWorldDb,
  listTables,
  readChapters,
  gateFilePath,
  gateAnswerPath,
  choiceToIndex,
  parseGateCard,
  buildGateAnswerJson,
} from './xujing.js';

function projectDir(config, exec, explicit) {
  return explicit && explicit.trim() !== '' ? explicit.trim() : resolveProject(config, exec);
}

/** Resolve the sandbox policy and shell spec shared by foreground + background runs. */
function resolveShellSpec(ctx, exec, { command, workdir, timeoutMs }) {
  if (ctx.shell === undefined) {
    throw new Error('xujing: shell executor not available in this composition');
  }
  // Resolve the per-session sandbox policy (like the pwsh/bash tools do) so the
  // confining executor uses the session workspace, not the boot-time cwd.
  const sandboxPolicy = ctx.shell.sandboxMode === undefined ? undefined : ctx.get('sandboxPolicy');
  if (ctx.shell.sandboxMode !== undefined && sandboxPolicy === undefined) {
    throw new Error('xujing: the mounted shell confines but ctx.sandboxPolicy is missing');
  }
  const policy = sandboxPolicy?.resolve(exec.agent === undefined ? {} : { session: exec.agent.session });
  return ctx.shell.resolve({
    command,
    ...(workdir !== undefined ? { workdir } : {}),
    ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    signal: exec.signal,
    ...(policy !== undefined ? { sandboxPolicy: policy } : {}),
  });
}

/** Run a PowerShell command through the harness shell seam and normalize the result. */
async function runShell(ctx, exec, { command, workdir, timeoutMs }) {
  const spec = resolveShellSpec(ctx, exec, { command, workdir, timeoutMs });
  const result = await ctx.shell.run(spec);
  return {
    exitCode: result.exitCode,
    aborted: result.aborted === true,
    timedOut: result.timedOut === true,
    denied: result.sandbox?.denied === true,
    stdout: result.stdout?.text ?? '',
    stderr: result.stderr?.text ?? '',
  };
}

/** Start a background PowerShell process (used by `--gate dsh` so DSH can answer while xujing waits). */
function startShell(ctx, exec, { command, workdir }) {
  if (ctx.shell?.start === undefined) {
    throw new Error('xujing: shell start() (background) not available in this composition');
  }
  const spec = resolveShellSpec(ctx, exec, { command, workdir });
  return ctx.shell.start(spec);
}

/** Active `--gate dsh` background jobs, keyed by jobId. The DSH host is long-lived so this survives across tool calls. */
const activeJobs = new Map();

/** Atomic-enough JSON write (Windows rename cannot overwrite an existing file). Accepts an object or a pre-serialized string. */
function writeJsonAtomic(path, value) {
  const text = typeof value === 'string' ? value : JSON.stringify(value, null, 0);
  const tmp = `${path}.tmp`;
  writeFileSync(tmp, text, 'utf8');
  try { rmSync(path, { force: true }); } catch { /* ignore */ }
  renameSync(tmp, path);
}

function tail(s, n) {
  const lines = String(s).split(/\r?\n/).filter((l) => l.trim() !== '');
  return lines.slice(-n).join('\n');
}

/** Workdir for CLI calls whose project dir may not exist yet (init/llm-check target a new dir);
 *  a non-existent workdir makes the shell reject the whole command before the CLI can create it. */
function workdirIfExists(dir) {
  return existsSync(dir) ? dir : undefined;
}

export function registerTools(ctx, config) {
  ctx.tools.register(
    defineTool({
      name: 'xujing_status',
      description:
        'Report xujing engine health: binary version, project dir/name, CLI lock status, and the global LLM profile summary (api keys are masked). Local, no network.',
      parameters: {
        project: { type: 'string', description: 'xujing project dir; defaults to the session workspace.' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            version: { type: 'string' },
            projectDir: { type: 'string' },
            projectName: { type: 'string' },
            lockHeld: { type: 'boolean' },
            binary: { type: 'string' },
            repoDir: { type: 'string' },
            llmDefault: { type: 'string' },
            llmProfiles: { type: 'array', items: { type: 'object', additionalProperties: false, properties: {
              name: { type: 'string' }, provider: { type: 'string' }, model: { type: 'string' }, baseUrl: { type: 'string' },
            } } },
            error: { type: 'string' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `xujing ${value.version || '?'} · binary ${value.binary || '?'}\n` +
            `project: ${value.projectDir || '?'} (${value.projectName || '?'})\n` +
            `repo: ${value.repoDir || '(未找到 Cargo.toml)'}\n` +
            `CLI 锁: ${value.lockHeld ? '占用中' : '空闲'}\n` +
            `LLM default: ${value.llmDefault || '(未设置)'}\n` +
            `profiles: ${(value.llmProfiles || []).map((p) => `${p.name}=${p.provider}/${p.model}`).join(', ') || '(无)'}` +
            (value.error ? `\n[error] ${value.error}` : ''),
        }],
      },
      async execute(args, exec) {
        const out = { version: '', projectDir: '', projectName: '', lockHeld: false, binary: '', repoDir: '', llmDefault: '', llmProfiles: [], error: '' };
        const errors = [];
        const project = projectDir(config, exec, args.project);
        out.projectDir = project;
        try {
          const repo = resolveRepo(project);
          out.repoDir = repo || '';
          out.binary = resolveBin(config, repo);
          const version = await runShell(ctx, exec, { command: `& ${pwshQuote(out.binary)} --version` });
          out.version = (version.stdout || '').trim().split(/\r?\n/)[0] || '';
        } catch (e) {
          errors.push(`version: ${String(e?.message ?? e)}`);
        }
        try {
          out.lockHeld = existsSync(join(project, '.xujing', 'cli.lock'));
          const cfgPath = join(project, 'xujing.toml');
          if (existsSync(cfgPath)) {
            const m = /name\s*=\s*"([^"]*)"/.exec(readFileSync(cfgPath, 'utf8'));
            out.projectName = m?.[1] ?? '';
          }
        } catch (e) {
          errors.push(`project: ${String(e?.message ?? e)}`);
        }
        try {
          const llmPath = join(homedir(), '.xujing', 'llm.toml');
          if (existsSync(llmPath)) {
            const s = summarizeLlmToml(readFileSync(llmPath, 'utf8'));
            out.llmDefault = s.default;
            out.llmProfiles = s.profiles;
          }
        } catch (e) {
          errors.push(`llm: ${String(e?.message ?? e)}`);
        }
        out.error = errors.join('; ');
        return out;
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_exec',
      description:
        'Run the xujing engine headlessly for one instruction/goal. gate="auto" (default) runs "/goal-auto" unattended (xujing confirms its own gates) and returns the final report. gate="dsh" starts the goal in background and returns immediately with a jobId; then use xujing_gate_read / xujing_gate_answer / xujing_gate_wait to decide each gate card yourself (like a human). Use one chapter/one goal item per call.',
      parameters: {
        message: { type: 'string', required: true, description: 'Instruction, e.g. "/goal 写第3章，都市爽文，主角绝境反击" (dsh mode) or "/goal-auto …"/plain text (auto mode).' },
        project: { type: 'string', description: 'xujing project dir; defaults to the session workspace.' },
        session: { type: 'string', description: 'Optional existing session id to resume.' },
        autoConfirm: { type: 'boolean', description: 'When true (default), "/goal ..." is run unattended (LLM confirms).' },
        gate: { type: 'string', enum: ['auto', 'dsh'], description: 'Gate mode: auto=unattended (default); dsh=DSH decides each gate card via the xujing_gate_* tools.' },
        timeoutMs: { type: 'number', description: 'Timeout ms for auto mode. Default 3600000 (60 min). Ignored in dsh mode (background).' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            ok: { type: 'boolean', required: true },
            status: { type: 'string' },
            jobId: { type: 'string' },
            sessionId: { type: 'string' },
            goalStatus: { type: 'string' },
            chapters: { type: 'array', items: { type: 'object', additionalProperties: false, properties: {
              chapterNo: { type: 'integer' }, title: { type: 'string' }, wordCount: { type: 'integer' }, status: { type: 'string' },
            } } },
            errors: { type: 'array', items: { type: 'string' } },
            narrativeTail: { type: 'string' },
            stdoutTail: { type: 'string' },
            stderrTail: { type: 'string' },
            denied: { type: 'boolean' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] ok=${value.ok}` +
            (value.status ? ` status=${value.status}` : '') +
            (value.jobId ? ` job=${value.jobId}` : '') +
            (value.goalStatus ? ` goal=${value.goalStatus}` : '') +
            (value.sessionId ? ` session=${value.sessionId}` : '') +
            '\n' +
            (value.chapters?.length
              ? value.chapters.map((c) => `  ch${c.chapterNo} ${c.title} ${c.wordCount}字 ${c.status}`).join('\n') + '\n'
              : '') +
            (value.errors?.length ? `errors:\n${value.errors.map((e) => `  - ${e}`).join('\n')}\n` : '') +
            (value.narrativeTail ? `--- 正文摘要 ---\n${value.narrativeTail}\n` : '') +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        // 报告写到项目 .xujing 内（工作区），沙箱内的 xujing 进程可写；宿主进程的真实 temp 会被 ACL 沙箱拒绝。
        const reportDir = join(project, '.xujing');
        mkdirSync(reportDir, { recursive: true });
        const outFile = join(reportDir, `dsh-exec-${Date.now()}-${process.pid}.json`);
        const gate = String(args.gate || 'auto').trim().toLowerCase();

        if (gate === 'dsh') {
          const command = buildExecCommand({
            bin,
            project,
            message: args.message,
            session: args.session,
            autoConfirm: args.autoConfirm !== false,
            gate: 'dsh',
            out: outFile,
          });
          const proc = startShell(ctx, exec, { command, workdir: project });
          const jobId = `dsh-${Date.now()}-${process.pid}`;
          activeJobs.set(jobId, { proc, outFile, project, startedAt: Date.now() });
          return {
            exitCode: 0, ok: true, status: 'running', jobId,
            sessionId: '', goalStatus: 'running', chapters: [], errors: [],
            narrativeTail: '', stdoutTail: '', stderrTail: '', denied: false,
          };
        }

        const command = buildExecCommand({
          bin,
          project,
          message: args.message,
          session: args.session,
          autoConfirm: args.autoConfirm !== false,
          out: outFile,
        });
        const timeoutMs = Number.isFinite(args.timeoutMs) && args.timeoutMs > 0 ? args.timeoutMs : (config.execTimeoutMs || 3600000);
        const run = await runShell(ctx, exec, { command, workdir: project, timeoutMs });

        let report = null;
        if (existsSync(outFile)) {
          try { report = parseExecReport(readFileSync(outFile, 'utf8')); } catch { /* ignore */ }
          try { rmSync(outFile, { force: true }); } catch { /* ignore */ }
        }
        return {
          exitCode: run.exitCode ?? -1,
          ok: report?.ok === true,
          status: 'completed',
          jobId: '',
          sessionId: report?.sessionId ?? '',
          goalStatus: report?.goalStatus ?? '',
          chapters: (report?.chapters ?? []).map((c) => ({ chapterNo: c.chapterNo, title: c.title, wordCount: c.wordCount, status: c.status })),
          errors: report?.errors ?? [],
          narrativeTail: report?.narrativeTail ?? '',
          stdoutTail: tail(run.stdout, 30),
          stderrTail: tail(run.stderr, 20),
          denied: run.denied,
        };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_db_query',
      description:
        'Read-only query against the xujing world.db (SQLite). Omit sql to list tables; set sql to a single SELECT/PRAGMA statement. Useful tables: chapters, characters, scenes, events, items, outline_*, crafts_*, lore_entries. Body text can be long; cap with maxRows.',
      parameters: {
        project: { type: 'string', description: 'xujing project dir; defaults to the session workspace.' },
        sql: { type: 'string', description: 'Single read-only SQL statement. Omit to list all user tables.' },
        maxRows: { type: 'integer', description: 'Max rows returned. Default 200.' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            columns: { type: 'array', items: { type: 'string' } },
            rows: { type: 'array', items: { type: 'object', additionalProperties: true } },
            total: { type: 'integer' },
            truncated: { type: 'boolean' },
            error: { type: 'string' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text: value.error
            ? `Error: ${value.error}`
            : `columns: [${value.columns.join(', ')}]\nrows: ${value.rows.length}${value.truncated ? ` (of ${value.total}, truncated)` : ''}\n` +
              JSON.stringify(value.rows, null, 0).slice(0, 12000),
        }],
      },
      async execute(args, exec) {
        try {
          const project = projectDir(config, exec, args.project);
          const dbPath = join(project, '.xujing', 'world.db');
          const maxRows = Number.isInteger(args.maxRows) && args.maxRows > 0 ? args.maxRows : 200;
          const sql = (args.sql || '').trim();
          const result = sql === ''
            ? { columns: ['name'], rows: listTables(dbPath).map((n) => ({ name: n })), truncated: false, total: 0 }
            : queryWorldDb(dbPath, sql, maxRows);
          return { columns: result.columns, rows: result.rows, total: result.total ?? result.rows.length, truncated: result.truncated === true, error: '' };
        } catch (e) {
          return { columns: [], rows: [], total: 0, truncated: false, error: String(e?.message ?? e) };
        }
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_build',
      description:
        'Rebuild the xujing engine from source (cargo build --release -p xujing-cli). Run after editing xujing Rust code. Ask the user before invoking this (it compiles and takes minutes).',
      parameters: {
        repo: { type: 'string', description: 'xujing source repo dir (contains Cargo.toml); defaults to the repo found above the project/workspace.' },
        timeoutMs: { type: 'number', description: 'Timeout ms. Default 1800000 (30 min).' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            repo: { type: 'string' },
            stdoutTail: { type: 'string' },
            stderrTail: { type: 'string' },
            denied: { type: 'boolean' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] cargo build in ${value.repo}\n` +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : '') +
            (value.stdoutTail ? `[stdout tail]\n${value.stdoutTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const base = args.repo && args.repo.trim() !== '' ? args.repo.trim() : resolveRepo(projectDir(config, exec, undefined));
        if (!base || !existsSync(join(base, 'Cargo.toml'))) {
          return { exitCode: -1, repo: base || '', stdoutTail: '', stderrTail: '未找到 Cargo.toml，无法构建', denied: false };
        }
        const timeoutMs = Number.isFinite(args.timeoutMs) && args.timeoutMs > 0 ? args.timeoutMs : 1800000;
        const run = await runShell(ctx, exec, { command: 'cargo build --release -p xujing-cli', workdir: base, timeoutMs });
        return { exitCode: run.exitCode ?? -1, repo: base, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 30), denied: run.denied };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_gate_read',
      description:
        'Read the pending gate card (or job status) for a background dsh-mode xujing goal started via xujing_exec {gate:"dsh"}. Returns status="awaiting_gate" with the card (header/question/options/context) when xujing is blocked waiting for your decision; otherwise status="running"|"completed"|"killed".',
      parameters: {
        jobId: { type: 'string', required: true, description: 'The jobId returned by xujing_exec {gate:"dsh"}.' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            status: { type: 'string', required: true },
            jobId: { type: 'string' },
            gateId: { type: 'string' },
            kind: { type: 'string' },
            questions: { type: 'array', items: { type: 'object', additionalProperties: true } },
            context: { type: 'object', additionalProperties: true },
            error: { type: 'string' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text: value.error
            ? `Error: ${value.error}`
            : value.status === 'awaiting_gate'
              ? `[awaiting_gate] gateId=${value.gateId} kind=${value.kind}\n` +
                (value.questions || []).map((q, i) =>
                  `Q${i + 1}〔${q.header}〕${q.question}\n` +
                  (q.options || []).map((o, j) => `  ${String.fromCharCode(97 + j)}) ${o.label} — ${o.description}`).join('\n')
                ).join('\n') +
                (value.context?.summary ? `\n--- 上下文 ---\n${value.context.summary}` : '')
              : `[${value.status}]${value.jobId ? ` job=${value.jobId}` : ''}`,
        }],
      },
      async execute(args) {
        const job = activeJobs.get(args.jobId);
        if (!job) {
          return { status: 'error', jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: `未找到 jobId（可能已收尾或不在本会话）：${args.jobId}` };
        }
        const gatePath = gateFilePath(job.project);
        if (existsSync(gatePath)) {
          const card = parseGateCard(readFileSync(gatePath, 'utf8'));
          if (card) {
            return { status: 'awaiting_gate', jobId: args.jobId, gateId: card.gateId, kind: card.kind, questions: card.questions, context: card.context, error: '' };
          }
        }
        const status = job.proc.status === 'completed' ? 'completed' : (job.proc.status === 'killed' ? 'killed' : 'running');
        return { status, jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: '' };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_gate_answer',
      description:
        'Answer the pending gate card for a background dsh-mode xujing goal. Pick one option per question: single-question cards use choice ("a"|"b"|"c" or 0|1|2) plus optional note; multi-question cards pass answers=[{question_id, choice, note}]. xujing then applies the decision and continues to the next gate.',
      parameters: {
        jobId: { type: 'string', required: true, description: 'The jobId returned by xujing_exec {gate:"dsh"}.' },
        choice: { type: 'string', description: 'Single-question shortcut: "a"|"b"|"c" or 0|1|2.' },
        note: { type: 'string', description: 'Optional free-text note attached to the chosen option.' },
        answers: { type: 'array', description: 'Multi-question answers [{question_id, choice, note}]; overrides choice/note.', items: { type: 'object', additionalProperties: true } },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            accepted: { type: 'boolean', required: true },
            error: { type: 'string' },
          },
        },
        render: (_args, value) => [{ type: 'text', text: value.accepted ? '已提交答案。' : `Error: ${value.error}` }],
      },
      async execute(args) {
        const job = activeJobs.get(args.jobId);
        if (!job) {
          return { accepted: false, error: `未找到 jobId：${args.jobId}` };
        }
        const gatePath = gateFilePath(job.project);
        if (!existsSync(gatePath)) {
          return { accepted: false, error: '当前无待答卡片（可能已完成或尚未生成）。' };
        }
        const card = parseGateCard(readFileSync(gatePath, 'utf8'));
        if (!card) {
          return { accepted: false, error: '卡片解析失败。' };
        }
        let answers;
        if (Array.isArray(args.answers) && args.answers.length > 0) {
          answers = args.answers
            .map((a) => {
              const qid = String(a.question_id || a.questionId || '');
              const idx = choiceToIndex(a.choice);
              if (!qid || idx === null) return null;
              const note = a.note ? String(a.note) : '';
              return note
                ? { question_id: qid, choice_index: idx, note }
                : { question_id: qid, choice_index: idx };
            })
            .filter(Boolean);
        } else {
          const idx = choiceToIndex(args.choice);
          const qid = card.questions[0]?.id || '';
          if (qid && idx !== null) {
            const note = args.note ? String(args.note) : '';
            answers = [note
              ? { question_id: qid, choice_index: idx, note }
              : { question_id: qid, choice_index: idx }];
          } else {
            answers = [];
          }
        }
        if (answers.length === 0) {
          return { accepted: false, error: '答案无效（choice 须为 a/b/c 或 0/1/2）。' };
        }
        writeJsonAtomic(gateAnswerPath(job.project), buildGateAnswerJson(card.gateId, answers));
        return { accepted: true, error: '' };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_gate_wait',
      description:
        'Wait for a background dsh-mode xujing goal to finish and return its final report (chapters, errors, goal status). Call after answering the last gate, or to collect/check the outcome. Cleans up the job handle and leftover gate files.',
      parameters: {
        jobId: { type: 'string', required: true, description: 'The jobId returned by xujing_exec {gate:"dsh"}.' },
        timeoutMs: { type: 'number', description: 'Max wait ms. Default 3600000.' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            ok: { type: 'boolean', required: true },
            exitCode: { type: 'integer' },
            sessionId: { type: 'string' },
            goalStatus: { type: 'string' },
            chapters: { type: 'array', items: { type: 'object', additionalProperties: false, properties: {
              chapterNo: { type: 'integer' }, title: { type: 'string' }, wordCount: { type: 'integer' }, status: { type: 'string' },
            } } },
            errors: { type: 'array', items: { type: 'string' } },
            narrativeTail: { type: 'string' },
            stderrTail: { type: 'string' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] ok=${value.ok}` +
            (value.goalStatus ? ` goal=${value.goalStatus}` : '') +
            (value.sessionId ? ` session=${value.sessionId}` : '') +
            '\n' +
            (value.chapters?.length ? value.chapters.map((c) => `  ch${c.chapterNo} ${c.title} ${c.wordCount}字 ${c.status}`).join('\n') + '\n' : '') +
            (value.errors?.length ? `errors:\n${value.errors.map((e) => `  - ${e}`).join('\n')}\n` : '') +
            (value.narrativeTail ? `--- 正文摘要 ---\n${value.narrativeTail}\n` : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args) {
        const job = activeJobs.get(args.jobId);
        if (!job) {
          return { ok: false, exitCode: -1, sessionId: '', goalStatus: '', chapters: [], errors: [`未找到 jobId：${args.jobId}`], narrativeTail: '', stderrTail: '' };
        }
        const timeoutMs = Number.isFinite(args.timeoutMs) && args.timeoutMs > 0 ? args.timeoutMs : (config.execTimeoutMs || 3600000);
        await Promise.race([
          job.proc.done,
          new Promise((resolve) => setTimeout(resolve, timeoutMs)),
        ]);
        if (job.proc.status === 'running') {
          try { job.proc.kill(); } catch { /* ignore */ }
        }
        let report = null;
        if (existsSync(job.outFile)) {
          try { report = parseExecReport(readFileSync(job.outFile, 'utf8')); } catch { /* ignore */ }
          try { rmSync(job.outFile, { force: true }); } catch { /* ignore */ }
        }
        try { rmSync(gateFilePath(job.project), { force: true }); } catch { /* ignore */ }
        try { rmSync(gateAnswerPath(job.project), { force: true }); } catch { /* ignore */ }
        activeJobs.delete(args.jobId);
        return {
          ok: report?.ok === true,
          exitCode: job.proc.exitCode ?? (report ? 0 : -1),
          sessionId: report?.sessionId ?? '',
          goalStatus: report?.goalStatus ?? '',
          chapters: (report?.chapters ?? []).map((c) => ({ chapterNo: c.chapterNo, title: c.title, wordCount: c.wordCount, status: c.status })),
          errors: report?.errors ?? [],
          narrativeTail: report?.narrativeTail ?? '',
          stderrTail: '',
        };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_init',
      description:
        'Create a brand-new xujing fiction project: directory + .xujing/world.db + xujing.toml + placeholder files (PROJECT.md, WORLD.md, NARRATIVE.md, style_reference.txt, extractor/, reference/). Idempotent: a dir that already has .xujing/world.db is left untouched (use a different path for a fresh project). Use this when there is no initialized project — the engine itself asks to run "xujing init" when world.db is missing. Then pass the project dir to xujing_exec.',
      parameters: {
        name: { type: 'string', description: '项目/书名；缺省取目标目录名。' },
        path: { type: 'string', description: '项目目标目录；缺省用 project。' },
        project: { type: 'string', description: 'xujing 项目根目录（默认会话工作目录）。' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            projectDir: { type: 'string' },
            stdoutTail: { type: 'string' },
            stderrTail: { type: 'string' },
            denied: { type: 'boolean' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] xujing init → ${value.projectDir || '?'}\n` +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stdoutTail ? `${value.stdoutTail}\n` : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const target = (args.path && args.path.trim() !== '') ? args.path.trim() : project;
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        let cmd = `& ${pwshQuote(bin)} init --path ${pwshQuote(target)}`;
        if (args.name && args.name.trim() !== '') cmd += ` --name ${pwshQuote(args.name)}`;
        const run = await runShell(ctx, exec, { command: cmd, workdir: workdirIfExists(project) });
        return { exitCode: run.exitCode ?? -1, projectDir: target, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 20), denied: run.denied };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_unlock',
      description:
        'Force-clear a stuck xujing CLI run lock (.xujing/cli.lock) for a project. The lock is advisory; use this when a crashed/interrupted run leaves the lock held and new xujing_exec calls refuse to start.',
      parameters: {
        project: { type: 'string', description: 'xujing 项目根目录（默认会话工作目录）。' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            projectDir: { type: 'string' },
            stdoutTail: { type: 'string' },
            stderrTail: { type: 'string' },
            denied: { type: 'boolean' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] unlock ${value.projectDir || '?'}\n` +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stdoutTail ? `${value.stdoutTail}\n` : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        const run = await runShell(ctx, exec, { command: `& ${pwshQuote(bin)} unlock --project ${pwshQuote(project)}`, workdir: workdirIfExists(project) });
        return { exitCode: run.exitCode ?? -1, projectDir: project, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 20), denied: run.denied };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_llm_check',
      description:
        'Send one very short "complete" to the current default LLM profile to verify the endpoint/key/model work. Uses the profile named by ~/.xujing/llm.toml [llm].default; makes a network call to the provider. Returns OK with a preview, or a note when the default is the stub provider (no network).',
      parameters: {
        project: { type: 'string', description: 'xujing 项目根目录（默认会话工作目录）。' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            projectDir: { type: 'string' },
            stdoutTail: { type: 'string' },
            stderrTail: { type: 'string' },
            denied: { type: 'boolean' },
          },
        },
        render: (_args, value) => [{
          type: 'text',
          text:
            `[exit ${value.exitCode}] llm-check ${value.projectDir || '?'}\n` +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stdoutTail ? `${value.stdoutTail}\n` : '') +
            (value.stderrTail ? `[stderr tail]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        const run = await runShell(ctx, exec, { command: `& ${pwshQuote(bin)} llm-check --project ${pwshQuote(project)}`, workdir: workdirIfExists(project) });
        return { exitCode: run.exitCode ?? -1, projectDir: project, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 20), denied: run.denied };
      },
    }),
  );
}
