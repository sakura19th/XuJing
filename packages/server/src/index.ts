import { Hono } from 'hono';
import fs from 'node:fs';
import path from 'node:path';
import { authorizeRequest, resolveAuthToken } from './auth.js';
import {
  createAppState,
  openProject,
  type AppState,
} from './state.js';
import { registerProjectRoutes } from './routes/projects.js';
import { registerApiRoutes } from './routes/api.js';

export interface CreateAppOptions {
  host?: string;
  token?: string;
  project?: string;
  version?: string;
  /** Absolute or relative path to web/dist for SPA static hosting. */
  webDist?: string;
}

type Vars = { state: AppState };

export function createApp(opts: CreateAppOptions = {}): Hono<{ Variables: Vars }> {
  const token = resolveAuthToken(opts.token);
  const state = createAppState({
    host: opts.host ?? '127.0.0.1',
    token,
    project: opts.project,
    version: opts.version,
  });

  if (opts.project) {
    try {
      openProject(state, opts.project);
    } catch {
      // project may be opened later via API
    }
  }

  const app = new Hono<{ Variables: Vars }>();

  app.use('*', async (c, next) => {
    c.set('state', state);
    const host =
      c.req.header('host')?.split(',')[0]?.trim() || `${state.host}`;
    if (c.req.path === '/api/health') {
      await next();
      return;
    }
    if (c.req.path.startsWith('/api/')) {
      const ok = authorizeRequest({
        authorizationHeader: c.req.header('authorization'),
        host,
        configuredToken: state.token,
      });
      if (!ok) {
        return c.json({ error: 'unauthorized' }, 401);
      }
    }
    await next();
  });

  registerProjectRoutes(app);
  registerApiRoutes(app);

  const webDist = opts.webDist ?? path.resolve(process.cwd(), 'web/dist');
  if (fs.existsSync(webDist)) {
    app.get('*', (c) => {
      if (c.req.path.startsWith('/api/')) {
        return c.json({ error: 'not found' }, 404);
      }
      const reqPath = c.req.path === '/' ? '/index.html' : c.req.path;
      const filePath = path.normalize(path.join(webDist, reqPath));
      if (!filePath.startsWith(webDist)) {
        return c.text('bad path', 400);
      }
      if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
        const ext = path.extname(filePath).toLowerCase();
        const types: Record<string, string> = {
          '.html': 'text/html; charset=utf-8',
          '.js': 'text/javascript; charset=utf-8',
          '.css': 'text/css; charset=utf-8',
          '.svg': 'image/svg+xml',
          '.png': 'image/png',
          '.ico': 'image/x-icon',
          '.woff': 'font/woff',
          '.woff2': 'font/woff2',
          '.json': 'application/json',
        };
        c.header('Content-Type', types[ext] ?? 'application/octet-stream');
        return c.body(fs.readFileSync(filePath));
      }
      const index = path.join(webDist, 'index.html');
      if (!fs.existsSync(index)) return c.text('web ui not built', 404);
      return c.html(fs.readFileSync(index, 'utf8'));
    });
  }

  return app;
}

export type { AppState };
export { createAppState, openProject, requireProject } from './state.js';
export { resolveAuthToken, authorizeRequest } from './auth.js';
export { projectWriteQueue, WriteQueue } from './queue.js';
export { EDITABLE_TABLES, isEditableTable } from './editable-tables.js';
export {
  credentialsPath,
  encryptSecrets,
  decryptSecrets,
  resolveApiKey,
  type SecretsFile,
} from './secrets.js';
