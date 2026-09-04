// Tool registrations for the dsh-xujing plugin (HTTP-first against xujing serve).
import { defineTool } from '@deepseek-ai/dsh-tools';
import { mkdirSync, readFileSync, existsSync, rmSync, writeFileSync, renameSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import {
  pwshQuote,
  resolveProject,
  resolveRepo,
  resolveBin,
  resolveApiUrl,
  buildExecCommand,
  parseExecReport,
  summarizeLlmToml,
  queryWorldDb,
  listTables,
  gateFilePath,
  gateAnswerPath,
  choiceToIndex,
  parseGateCard,
  buildGateAnswerJson,
  ensureProjectOpen,
  postChat,
  listPendingProposals,
  approveProposalHttp,
  rejectProposalHttp,
  proposalToGateCard,
  apiFetch,
} from './xujing.js';

function projectDir(config, exec, explicit) {
  return explicit && explicit.trim() !== '' ? explicit.trim() : resolveProject(config, exec);
}

function resolveShellSpec(ctx, exec, { command, workdir, timeoutMs }) {
  if (ctx.shell === undefined) {
    throw new Error('xujing: shell executor not available in this composition');
  }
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

function startShell(ctx, exec, { command, workdir }) {
  if (ctx.shell?.start === undefined) {
    throw new Error('xujing: shell start() (background) not available in this composition');
  }
  const spec = resolveShellSpec(ctx, exec, { command, workdir });
  return ctx.shell.start(spec);
}

/** Active jobs for gate:dsh (HTTP poll or legacy CLI). */
const activeJobs = new Map();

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

function workdirIfExists(dir) {
  return existsSync(dir) ? dir : undefined;
}

function preferCli(config) {
  return config?.preferCli === true || process.env.XUJING_PREFER_CLI === '1';
}

export function registerTools(ctx, config) {
  ctx.tools.register(
    defineTool({
      name: 'xujing_status',
      description:
        'Report xujing engine health via HTTP API (XUJING_URL, default http://127.0.0.1:7878): server version, project, LLM profiles. Falls back to local llm.toml summary.',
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
            apiUrl: { type: 'string' },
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
            `xujing ${value.version || '?'} · api ${value.apiUrl || '?'}\n` +
            `project: ${value.projectDir || '?'} (${value.projectName || '?'})\n` +
            `repo: ${value.repoDir || '(未找到)'}\n` +
            `write queue (TS): ${value.lockHeld ? 'busy/legacy lock' : 'idle'}\n` +
            `LLM default: ${value.llmDefault || '(未设置)'}\n` +
            `profiles: ${(value.llmProfiles || []).map((p) => `${p.name}=${p.provider}/${p.model}`).join(', ') || '(无)'}` +
            (value.error ? `\n[error] ${value.error}` : ''),
        }],
      },
      async execute(args, exec) {
        const out = {
          version: '', projectDir: '', projectName: '', lockHeld: false, binary: '',
          apiUrl: resolveApiUrl(config), repoDir: '', llmDefault: '', llmProfiles: [], error: '',
        };
        const errors = [];
        const project = projectDir(config, exec, args.project);
        out.projectDir = project;
        out.repoDir = resolveRepo(project) || '';
        out.binary = resolveBin(config, out.repoDir || null);
        try {
          const health = await apiFetch(config, 'GET', '/api/health');
          out.version = health?.version ? String(health.version) : 'ok';
          try {
            await ensureProjectOpen(config, project);
            const meta = await apiFetch(config, 'GET', `/api/meta?project=${encodeURIComponent(project)}`);
            out.projectName = meta?.project || '';
            out.version = meta?.version || out.version;
          } catch (e) {
            errors.push(`project: ${String(e?.message ?? e)}`);
          }
          try {
            const llm = await apiFetch(config, 'GET', '/api/settings/llm');
            out.llmDefault = llm?.default || '';
            out.llmProfiles = Object.entries(llm?.profiles || {}).map(([name, p]) => ({
              name, provider: p.provider, model: p.model, baseUrl: p.base_url,
            }));
          } catch (e) {
            errors.push(`llm api: ${String(e?.message ?? e)}`);
          }
        } catch (e) {
          errors.push(`api: ${String(e?.message ?? e)}`);
          try {
            const llmPath = join(homedir(), '.xujing', 'llm.toml');
            if (existsSync(llmPath)) {
              const s = summarizeLlmToml(readFileSync(llmPath, 'utf8'));
              out.llmDefault = s.default;
              out.llmProfiles = s.profiles;
            }
          } catch (e2) {
            errors.push(`llm: ${String(e2?.message ?? e2)}`);
          }
        }
        out.lockHeld = existsSync(join(project, '.xujing', 'cli.lock'));
        out.error = errors.join('; ');
        return out;
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_exec',
      description:
        'Run xujing via HTTP POST /api/chat (XUJING_URL). gate="auto" waits for completion; gate="dsh" starts chat then returns jobId so you can approve pending proposals via xujing_gate_* (HTTP /api/proposals). Set preferCli/XUJING_PREFER_CLI to spawn CLI instead.',
      parameters: {
        message: { type: 'string', required: true, description: 'Instruction / goal text.' },
        project: { type: 'string', description: 'xujing project dir; defaults to the session workspace.' },
        session: { type: 'string', description: 'Optional existing session id (CLI fallback).' },
        autoConfirm: { type: 'boolean', description: 'Legacy CLI flag; HTTP auto-mode commits via gate tools or approve.' },
        gate: { type: 'string', enum: ['auto', 'dsh'], description: 'auto=await chat; dsh=background + proposal gates.' },
        timeoutMs: { type: 'number', description: 'Timeout ms for auto mode. Default 3600000.' },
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
            '\n' +
            (value.narrativeTail ? `--- 摘要 ---\n${value.narrativeTail}\n` : '') +
            (value.errors?.length ? `errors:\n${value.errors.map((e) => `  - ${e}`).join('\n')}\n` : '') +
            (value.stderrTail ? `[stderr]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const gate = String(args.gate || 'auto').trim().toLowerCase();

        if (!preferCli(config)) {
          try {
            await ensureProjectOpen(config, project);
            if (gate === 'dsh') {
              const jobId = `http-${Date.now()}-${process.pid}`;
              const promise = postChat(config, project, args.message).then(
                (r) => ({ ok: true, result: r }),
                (e) => ({ ok: false, error: String(e?.message ?? e) }),
              );
              activeJobs.set(jobId, {
                mode: 'http',
                project,
                promise,
                done: false,
                result: null,
                startedAt: Date.now(),
              });
              promise.then((r) => {
                const job = activeJobs.get(jobId);
                if (job) {
                  job.done = true;
                  job.result = r;
                }
              });
              return {
                exitCode: 0, ok: true, status: 'running', jobId,
                sessionId: '', goalStatus: 'running', chapters: [], errors: [],
                narrativeTail: '', stdoutTail: '', stderrTail: '', denied: false,
              };
            }

            const chat = await postChat(config, project, args.message);
            // Auto-approve any leftover pending proposals when gate=auto
            const pending = await listPendingProposals(config, project).catch(() => []);
            for (const p of pending) {
              try { await approveProposalHttp(config, project, p.id); } catch { /* leave for user */ }
            }
            return {
              exitCode: 0,
              ok: true,
              status: 'completed',
              jobId: '',
              sessionId: '',
              goalStatus: 'complete',
              chapters: [],
              errors: [],
              narrativeTail: chat.narrativeTail || '',
              stdoutTail: '',
              stderrTail: '',
              denied: false,
            };
          } catch (e) {
            // fall through to CLI
            if (config?.httpOnly) {
              return {
                exitCode: 1, ok: false, status: 'failed', jobId: '',
                sessionId: '', goalStatus: '', chapters: [],
                errors: [String(e?.message ?? e)], narrativeTail: '',
                stdoutTail: '', stderrTail: String(e?.message ?? e), denied: false,
              };
            }
          }
        }

        // CLI fallback (legacy Rust or node packages/cli)
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        const reportDir = join(project, '.xujing');
        mkdirSync(reportDir, { recursive: true });
        const outFile = join(reportDir, `dsh-exec-${Date.now()}-${process.pid}.json`);

        if (gate === 'dsh') {
          const command = buildExecCommand({
            bin, project, message: args.message, session: args.session,
            autoConfirm: args.autoConfirm !== false, gate: 'dsh', out: outFile,
          });
          const proc = startShell(ctx, exec, { command, workdir: project });
          const jobId = `dsh-${Date.now()}-${process.pid}`;
          activeJobs.set(jobId, { mode: 'cli', proc, outFile, project, startedAt: Date.now() });
          return {
            exitCode: 0, ok: true, status: 'running', jobId,
            sessionId: '', goalStatus: 'running', chapters: [], errors: [],
            narrativeTail: '', stdoutTail: '', stderrTail: '', denied: false,
          };
        }

        const command = buildExecCommand({
          bin, project, message: args.message, session: args.session,
          autoConfirm: args.autoConfirm !== false, out: outFile,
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
        'Read-only query against the xujing world.db (SQLite). Omit sql to list tables.',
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
        'Rebuild the TypeScript monorepo (pnpm -r run build). Ask the user before invoking.',
      parameters: {
        repo: { type: 'string', description: 'xujing source repo dir; defaults to walk-up from project.' },
        timeoutMs: { type: 'number', description: 'Timeout ms. Default 1800000.' },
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
            `[exit ${value.exitCode}] pnpm build in ${value.repo}\n` +
            (value.denied ? '[sandbox denied]\n' : '') +
            (value.stderrTail ? `[stderr]\n${value.stderrTail}\n` : '') +
            (value.stdoutTail ? `[stdout]\n${value.stdoutTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const base = args.repo && args.repo.trim() !== '' ? args.repo.trim() : resolveRepo(projectDir(config, exec, undefined));
        if (!base || (!existsSync(join(base, 'pnpm-workspace.yaml')) && !existsSync(join(base, 'Cargo.toml')))) {
          return { exitCode: -1, repo: base || '', stdoutTail: '', stderrTail: '未找到仓库根', denied: false };
        }
        const timeoutMs = Number.isFinite(args.timeoutMs) && args.timeoutMs > 0 ? args.timeoutMs : 1800000;
        const cmd = existsSync(join(base, 'pnpm-workspace.yaml'))
          ? 'pnpm -r run build'
          : 'cargo build --release -p xujing-cli';
        const run = await runShell(ctx, exec, { command: cmd, workdir: base, timeoutMs });
        return { exitCode: run.exitCode ?? -1, repo: base, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 30), denied: run.denied };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_gate_read',
      description:
        'Read pending gate: prefers HTTP GET /api/proposals (pending → approve/reject). Falls back to .xujing/gate.json for legacy CLI jobs.',
      parameters: {
        jobId: { type: 'string', required: true, description: 'jobId from xujing_exec {gate:"dsh"}.' },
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
          return { status: 'error', jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: `未找到 jobId：${args.jobId}` };
        }
        if (job.mode === 'http') {
          try {
            const pending = await listPendingProposals(config, job.project);
            if (pending.length > 0) {
              const card = proposalToGateCard(pending[0]);
              return {
                status: 'awaiting_gate', jobId: args.jobId,
                gateId: card.gateId, kind: card.kind,
                questions: card.questions, context: card.context, error: '',
              };
            }
          } catch (e) {
            return { status: 'error', jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: String(e?.message ?? e) };
          }
          if (job.done) {
            return { status: job.result?.ok ? 'completed' : 'failed', jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: job.result?.error || '' };
          }
          return { status: 'running', jobId: args.jobId, gateId: '', kind: '', questions: [], context: {}, error: '' };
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
        'Answer a gate: for HTTP jobs, choice a=approve /api/proposals/:id/approve, b=reject. Legacy CLI writes gate.answer.json.',
      parameters: {
        jobId: { type: 'string', required: true },
        choice: { type: 'string', description: 'a=approve, b=reject (or 0/1).' },
        note: { type: 'string', description: 'Optional note (legacy).' },
        answers: { type: 'array', description: 'Multi-question answers (legacy CLI).', items: { type: 'object', additionalProperties: true } },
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

        if (job.mode === 'http') {
          try {
            const pending = await listPendingProposals(config, job.project);
            if (!pending.length) return { accepted: false, error: '当前无待批提案。' };
            const id = pending[0].id;
            const idx = choiceToIndex(args.choice ?? args.answers?.[0]?.choice);
            if (idx === 0 || args.choice === 'approve') {
              await approveProposalHttp(config, job.project, id);
              return { accepted: true, error: '' };
            }
            if (idx === 1 || args.choice === 'reject') {
              await rejectProposalHttp(config, job.project, id);
              return { accepted: true, error: '' };
            }
            return { accepted: false, error: 'choice 须为 a/approve 或 b/reject。' };
          } catch (e) {
            return { accepted: false, error: String(e?.message ?? e) };
          }
        }

        const gatePath = gateFilePath(job.project);
        if (!existsSync(gatePath)) {
          return { accepted: false, error: '当前无待答卡片。' };
        }
        const card = parseGateCard(readFileSync(gatePath, 'utf8'));
        if (!card) return { accepted: false, error: '卡片解析失败。' };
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
        'Wait for a dsh job to finish. HTTP jobs await the chat promise; CLI jobs wait on the process.',
      parameters: {
        jobId: { type: 'string', required: true },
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
            '\n' +
            (value.narrativeTail ? `--- 摘要 ---\n${value.narrativeTail}\n` : '') +
            (value.errors?.length ? `errors:\n${value.errors.map((e) => `  - ${e}`).join('\n')}\n` : ''),
        }],
      },
      async execute(args) {
        const job = activeJobs.get(args.jobId);
        if (!job) {
          return { ok: false, exitCode: -1, sessionId: '', goalStatus: '', chapters: [], errors: [`未找到 jobId：${args.jobId}`], narrativeTail: '', stderrTail: '' };
        }
        const timeoutMs = Number.isFinite(args.timeoutMs) && args.timeoutMs > 0 ? args.timeoutMs : (config.execTimeoutMs || 3600000);

        if (job.mode === 'http') {
          await Promise.race([
            job.promise,
            new Promise((r) => setTimeout(r, timeoutMs)),
          ]);
          const result = job.result;
          activeJobs.delete(args.jobId);
          return {
            ok: result?.ok === true,
            exitCode: result?.ok ? 0 : 1,
            sessionId: '',
            goalStatus: result?.ok ? 'complete' : 'failed',
            chapters: [],
            errors: result?.error ? [result.error] : [],
            narrativeTail: result?.result?.narrativeTail || '',
            stderrTail: '',
          };
        }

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
        'Create a new xujing project via CLI `xujing init` (Node or legacy). Idempotent if world.db exists.',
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
            (value.stdoutTail ? `${value.stdoutTail}\n` : '') +
            (value.stderrTail ? `[stderr]\n${value.stderrTail}\n` : ''),
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const target = (args.path && args.path.trim() !== '') ? args.path.trim() : project;
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        const runner = bin.endsWith('.js') ? `node ${pwshQuote(bin)}` : `& ${pwshQuote(bin)}`;
        let cmd = `${runner} init --path ${pwshQuote(target)}`;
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
        'Clear leftover serve.pid / legacy cli.lock for a project.',
      parameters: {
        project: { type: 'string', description: 'xujing 项目根目录。' },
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
          text: `[exit ${value.exitCode}] unlock ${value.projectDir || '?'}\n${value.stdoutTail || ''}`,
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        const repo = resolveRepo(project);
        const bin = resolveBin(config, repo);
        const runner = bin.endsWith('.js') ? `node ${pwshQuote(bin)}` : `& ${pwshQuote(bin)}`;
        const run = await runShell(ctx, exec, {
          command: `${runner} unlock --project ${pwshQuote(project)}`,
          workdir: workdirIfExists(project),
        });
        return { exitCode: run.exitCode ?? -1, projectDir: project, stdoutTail: tail(run.stdout, 30), stderrTail: tail(run.stderr, 20), denied: run.denied };
      },
    }),
  );

  ctx.tools.register(
    defineTool({
      name: 'xujing_llm_check',
      description:
        'Verify LLM settings via GET /api/settings/llm (masked). Optional network check is left to the server.',
      parameters: {
        project: { type: 'string', description: 'xujing 项目根目录。' },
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
          text: `[exit ${value.exitCode}] llm-check\n${value.stdoutTail || value.stderrTail || ''}`,
        }],
      },
      async execute(args, exec) {
        const project = projectDir(config, exec, args.project);
        try {
          const llm = await apiFetch(config, 'GET', '/api/settings/llm');
          const names = Object.keys(llm?.profiles || {});
          return {
            exitCode: 0,
            projectDir: project,
            stdoutTail: `default=${llm?.default || ''} profiles=[${names.join(', ')}]`,
            stderrTail: '',
            denied: false,
          };
        } catch (e) {
          return {
            exitCode: 1,
            projectDir: project,
            stdoutTail: '',
            stderrTail: String(e?.message ?? e),
            denied: false,
          };
        }
      },
    }),
  );
}
