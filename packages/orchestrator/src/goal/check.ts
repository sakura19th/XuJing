import type Database from 'better-sqlite3';
import { isGoalItemDone } from '@xujing/core';
import type { AuditVerdict } from '@xujing/core';
import type { GoalChecklistItem } from './plan.js';

export interface GoalItemDbSnapshot {
  proposalCommitted: boolean;
  verdict: AuditVerdict | null;
}

/**
 * Load proposal/audit status for a checklist item from world.db.
 * NO LLM — pure DB + isGoalItemDone.
 */
export function loadGoalItemSnapshot(
  db: Database.Database,
  item: GoalChecklistItem,
): GoalItemDbSnapshot {
  // Prefer explicit proposal id in note JSON; else match by chapter + agent.
  let proposalCommitted = false;
  let verdict: AuditVerdict | null = null;

  try {
    if (item.chapterNo != null) {
      const row = db
        .prepare(
          `SELECT status, audit_json FROM proposals
           WHERE agent_id = ?
             AND json_extract(changes_json, '$[0].chapter_no') = ?
           ORDER BY updated_at DESC LIMIT 1`,
        )
        .get(item.agent ?? 'writer', item.chapterNo) as
        | { status: string; audit_json: string }
        | undefined;

      if (row) {
        proposalCommitted =
          row.status === 'committed' || row.status === 'approved';
        try {
          const audit = JSON.parse(row.audit_json || '{}') as {
            verdict?: AuditVerdict;
          };
          verdict = audit.verdict ?? null;
        } catch {
          verdict = null;
        }
      }
    } else {
      const row = db
        .prepare(
          `SELECT status, audit_json FROM proposals
           WHERE agent_id = ?
           ORDER BY updated_at DESC LIMIT 1`,
        )
        .get(item.agent ?? 'director') as
        | { status: string; audit_json: string }
        | undefined;
      if (row) {
        proposalCommitted =
          row.status === 'committed' || row.status === 'approved';
        try {
          const audit = JSON.parse(row.audit_json || '{}') as {
            verdict?: AuditVerdict;
          };
          verdict = audit.verdict ?? null;
        } catch {
          verdict = null;
        }
      }
    }
  } catch {
    // proposals table missing or query shape mismatch — treat as not done
  }

  return { proposalCommitted, verdict };
}

/** Check whether a goal checklist item is done (no LLM). */
export function checkGoalItem(
  db: Database.Database,
  item: GoalChecklistItem,
): boolean {
  if (item.status === 'done') return true;
  if (item.status === 'skipped') return true;
  const snap = loadGoalItemSnapshot(db, item);
  return isGoalItemDone(snap);
}
