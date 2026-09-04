import type Database from 'better-sqlite3';
import fs from 'node:fs';
import path from 'node:path';
import { openWorldDb } from '@xujing/db';
import { WriteQueue, projectWriteQueue } from './queue.js';

export interface ProjectHandle {
  id: string;
  name: string;
  root: string;
  dbPath: string;
  db: Database.Database;
  queue: WriteQueue;
}

export interface AppState {
  version: string;
  host: string;
  token: string;
  /** Currently opened projects keyed by absolute root. */
  projects: Map<string, ProjectHandle>;
  /** Optional default project root from CLI --project. */
  defaultProjectRoot?: string;
}

export function createAppState(opts: {
  host?: string;
  token?: string;
  project?: string;
  version?: string;
}): AppState {
  return {
    version: opts.version ?? '0.1.0',
    host: opts.host ?? '127.0.0.1',
    token: opts.token ?? '',
    projects: new Map(),
    defaultProjectRoot: opts.project
      ? path.resolve(opts.project)
      : undefined,
  };
}

export function openProject(
  state: AppState,
  projectRoot: string,
): ProjectHandle {
  const root = path.resolve(projectRoot);
  const existing = state.projects.get(root);
  if (existing) return existing;

  const dbPath = path.join(root, '.xujing', 'world.db');
  if (!fs.existsSync(dbPath)) {
    throw new Error(`project not initialized: missing ${dbPath}`);
  }
  const db = openWorldDb(dbPath);
  let id = '';
  let name = path.basename(root);
  const idFile = path.join(root, '.xujing', 'project_id');
  if (fs.existsSync(idFile)) {
    id = fs.readFileSync(idFile, 'utf8').trim();
  }
  const row = db
    .prepare('SELECT id, name FROM projects ORDER BY created_at LIMIT 1')
    .get() as { id: string; name: string } | undefined;
  if (row) {
    id = id || row.id;
    name = row.name || name;
  }
  if (!id) throw new Error('projects table empty');

  const handle: ProjectHandle = {
    id,
    name,
    root,
    dbPath,
    db,
    queue: projectWriteQueue(root),
  };
  state.projects.set(root, handle);
  return handle;
}

export function listKnownProjects(state: AppState): Array<{
  id: string;
  name: string;
  root: string;
}> {
  return [...state.projects.values()].map((p) => ({
    id: p.id,
    name: p.name,
    root: p.root,
  }));
}

export function requireProject(
  state: AppState,
  projectRoot?: string,
): ProjectHandle {
  if (!projectRoot) {
    if (!state.defaultProjectRoot) {
      throw new Error('no project open; POST /api/projects with { path }');
    }
    return openProject(state, state.defaultProjectRoot);
  }

  // Absolute / relative path first.
  const asPath = path.resolve(projectRoot);
  if (fs.existsSync(path.join(asPath, '.xujing', 'world.db'))) {
    return openProject(state, asPath);
  }

  // Match already-open project by name or id (web client may pass short name).
  for (const p of state.projects.values()) {
    if (p.name === projectRoot || p.id === projectRoot || p.root === projectRoot) {
      return p;
    }
  }

  if (state.defaultProjectRoot) {
    const def = openProject(state, state.defaultProjectRoot);
    if (def.name === projectRoot || def.id === projectRoot) return def;
  }

  throw new Error(
    `project not found: ${projectRoot} (pass absolute path or open via POST /api/projects)`,
  );
}
