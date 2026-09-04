import { Hono } from 'hono';
import { serveStatic } from '@hono/node-server/serve-static';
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
    app.use(
      '/*',
      serveStatic({
        root: webDist,
        rewriteRequestPath: (p) => (p === '/' ? '/index.html' : p),
      }),
    );
  }

  return app;
}

export type { AppState };
export { createAppState, openProject, requireProject } from './state.js';
export { resolveAuthToken, authorizeRequest } from './auth.js';
export { projectWriteQueue, WriteQueue } from './queue.js';
export { EDITABLE_TABLES, isEditableTable } from './editable-tables.js';
