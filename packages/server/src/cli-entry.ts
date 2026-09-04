import { serve } from '@hono/node-server';
import { createApp } from './index.js';

function arg(name: string): string | undefined {
  const idx = process.argv.indexOf(`--${name}`);
  if (idx >= 0) return process.argv[idx + 1];
  return undefined;
}

const host = arg('host') ?? process.env.XUJING_HOST ?? '127.0.0.1';
const port = Number(arg('port') ?? process.env.XUJING_PORT ?? 8787);
const project = arg('project') ?? process.env.XUJING_PROJECT;
const token = arg('token') ?? process.env.XUJING_TOKEN;

const app = createApp({ host, project, token });

serve({ fetch: app.fetch, hostname: host, port }, (info) => {
  console.log(`虚静 server listening on http://${info.address}:${info.port}`);
});
