// Tool registrations for the dsh-xujing plugin.
import { defineTool } from '@deepseek-ai/dsh-tools';
import { mkdirSync, readFileSync, existsSync, rmSync } from 'node:fs';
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
} from './xujing.js';

function projectDir(config, exec, explicit) {
  return explicit && explicit.trim() !== '' ? explicit.trim() : resolveProject(config, exec);
}

/** Run a PowerShell command through the harness shell seam and normalize the result. */
async function runShell(ctx, exec, { command, workdir, timeoutMs }) {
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
  const spec = ctx.shell.resolve({
    command,
    ...(workdir !== undefined ? { workdir } : {}),
    ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    signal: exec.signal,
    ...(policy !== undefined ? { sandboxPolicy: policy } : {}),
  });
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

function tail(s, n) {
  const lines = String(s).split(/\r?\n/).filter((l) => l.trim() !== '');
  return lines.slice(-n).join('\n');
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
        'Run the xujing engine headlessly for one instruction/goal and return the generated result. For multi-chapter goals use a message like "/goal-auto <objective>" (unattended: xujing runs its own drive+audit loop and writes world.db). Use one chapter/one goal item per call.',
      parameters: {
        message: { type: 'string', required: true, description: 'Instruction, e.g. "/goal-auto 写第3章，都市爽文，主角绝境反击" or a plain instruction.' },
        project: { type: 'string', description: 'xujing project dir; defaults to the session workspace.' },
        session: { type: 'string', description: 'Optional existing session id to resume.' },
        autoConfirm: { type: 'boolean', description: 'When true (default), "/goal ..." is run unattended (LLM confirms).' },
        timeoutMs: { type: 'number', description: 'Timeout ms. Default 3600000 (60 min).' },
      },
      output: {
        schema: {
          type: 'object',
          additionalProperties: false,
          properties: {
            exitCode: { type: 'integer', required: true },
            ok: { type: 'boolean', required: true },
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
}
