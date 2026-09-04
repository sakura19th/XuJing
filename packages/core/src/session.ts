/**
 * Session metadata persisted per chat thread.
 * `goal` / `drive` / `collab` stay loosely typed here; richer shapes live in
 * orchestrator packages.
 */
export interface SessionMeta {
  id: string;
  projectId: string;
  title: string;
  /** Last / current agent thread id (e.g. main, writer, outline). */
  agentThread: string;
  goal?: unknown;
  drive?: unknown;
  collab?: unknown;
}
