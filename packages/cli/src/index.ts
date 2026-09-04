import fs from 'node:fs';
import path from 'node:path';
import { serve } from '@hono/node-server';
import { cac } from 'cac';
import { createApp } from '@xujing/server';
import { openWorldDb } from '@xujing/db';
import { planGoal, runWriterLoop } from '@xujing/orchestrator';
import { initProject, unlockProject } from './commands.js';

export function runCli(argv: string[] = process.argv): void {
  const cli = cac('xujing');

  cli
    .command('init', 'Initialize a new 虚静 project')
    .option('--name <name>', 'Project name', { default: 'untitled' })
    .option('--path <path>', 'Project directory', { default: '.' })
    .action((opts: { name: string; path: string }) => {
      initProject(opts.path, opts.name);
    });

  cli
    .command('serve', 'Start HTTP API server')
    .option('--project <path>', 'Project root')
    .option('--host <host>', 'Bind host', { default: '127.0.0.1' })
    .option('--port <port>', 'Bind port', { default: '8787' })
    .option('--token <token>', 'Bearer token (or XUJING_TOKEN)')
    .action(
      (opts: {
        project?: string;
        host: string;
        port: string;
        token?: string;
      }) => {
        const port = Number(opts.port) || 8787;
        const app = createApp({
          host: opts.host,
          project: opts.project,
          token: opts.token,
        });
        if (opts.project) {
          const pidFile = path.join(
            path.resolve(opts.project),
            '.xujing',
            'serve.pid',
          );
          fs.mkdirSync(path.dirname(pidFile), { recursive: true });
          fs.writeFileSync(pidFile, String(process.pid));
          const cleanup = () => {
            try {
              if (fs.existsSync(pidFile)) fs.unlinkSync(pidFile);
            } catch {
              /* ignore */
            }
          };
          process.on('exit', cleanup);
          process.on('SIGINT', () => {
            cleanup();
            process.exit(0);
          });
        }
        serve(
          { fetch: app.fetch, hostname: opts.host, port },
          (info) => {
            console.log(
              `虚静 listening on http://${info.address}:${info.port}`,
            );
          },
        );
      },
    );

  cli
    .command('exec', 'Run a one-shot writer.loop against a project')
    .option('--project <path>', 'Project root', { default: '.' })
    .option('--message <msg>', 'User brief / message')
    .option('--out <file>', 'Write JSON result to file')
    .action(
      async (opts: {
        project: string;
        message?: string;
        out?: string;
      }) => {
        if (!opts.message) {
          console.error('--message is required');
          process.exitCode = 1;
          return;
        }
        const root = path.resolve(opts.project);
        const dbPath = path.join(root, '.xujing', 'world.db');
        const db = openWorldDb(dbPath);
        try {
          const projectId = fs
            .readFileSync(path.join(root, '.xujing', 'project_id'), 'utf8')
            .trim();
          const plan = planGoal(opts.message);
          const chapterNo =
            plan.items.find((i) => i.chapterNo != null)?.chapterNo ?? 1;
          const result = await runWriterLoop({
            db,
            projectId,
            sessionId: `exec-${Date.now()}`,
            chapterNo,
            brief: opts.message,
          });
          const payload = {
            proposalId: result.proposalId,
            stage: result.state.stage,
            plan,
            events: result.events,
          };
          const text = JSON.stringify(payload, null, 2);
          if (opts.out) fs.writeFileSync(opts.out, text);
          else console.log(text);
        } finally {
          db.close();
        }
      },
    );

  cli
    .command('unlock', 'Remove stale serve.pid lock')
    .option('--project <path>', 'Project root', { default: '.' })
    .action((opts: { project: string }) => {
      unlockProject(opts.project);
    });

  cli.help();
  cli.version('0.1.0');
  cli.parse(argv);
}
