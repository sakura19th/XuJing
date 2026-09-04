import type Database from 'better-sqlite3';

export interface SessionRuntimeRow {
  session_id: string;
  project_id: string;
  agent_thread: string;
  drive_json: string;
  goal_json: string;
  collab_json: string;
  updated_at?: string;
}

/** Persist drive / goal / collab blobs into session_runtime. */
export function upsertSessionRuntime(
  db: Database.Database,
  row: {
    sessionId: string;
    projectId: string;
    agentThread?: string;
    drive?: unknown;
    goal?: unknown;
    collab?: unknown;
  },
): void {
  const existing = db
    .prepare('SELECT * FROM session_runtime WHERE session_id = ?')
    .get(row.sessionId) as SessionRuntimeRow | undefined;

  const drive_json =
    row.drive !== undefined
      ? JSON.stringify(row.drive)
      : (existing?.drive_json ?? '{}');
  const goal_json =
    row.goal !== undefined
      ? JSON.stringify(row.goal)
      : (existing?.goal_json ?? '{}');
  const collab_json =
    row.collab !== undefined
      ? JSON.stringify(row.collab)
      : (existing?.collab_json ?? '{}');
  const agent_thread =
    row.agentThread ?? existing?.agent_thread ?? 'director';

  db.prepare(
    `INSERT INTO session_runtime
       (session_id, project_id, agent_thread, drive_json, goal_json, collab_json, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, datetime('now'))
     ON CONFLICT(session_id) DO UPDATE SET
       project_id = excluded.project_id,
       agent_thread = excluded.agent_thread,
       drive_json = excluded.drive_json,
       goal_json = excluded.goal_json,
       collab_json = excluded.collab_json,
       updated_at = datetime('now')`,
  ).run(
    row.sessionId,
    row.projectId,
    agent_thread,
    drive_json,
    goal_json,
    collab_json,
  );
}

export function getSessionRuntime(
  db: Database.Database,
  sessionId: string,
): SessionRuntimeRow | undefined {
  return db
    .prepare('SELECT * FROM session_runtime WHERE session_id = ?')
    .get(sessionId) as SessionRuntimeRow | undefined;
}

export function listSessionRuntimes(
  db: Database.Database,
  projectId?: string,
): SessionRuntimeRow[] {
  if (projectId) {
    return db
      .prepare(
        'SELECT * FROM session_runtime WHERE project_id = ? ORDER BY updated_at DESC',
      )
      .all(projectId) as SessionRuntimeRow[];
  }
  return db
    .prepare('SELECT * FROM session_runtime ORDER BY updated_at DESC')
    .all() as SessionRuntimeRow[];
}
