import type Database from 'better-sqlite3';
import { v4 as uuidv4 } from 'uuid';
import type { ProposalStatus } from '@xujing/core';
import { getEntityRegistry } from './registry.js';
import {
  ProposedChangeSchema,
  type CreateProposalInput,
  type ProposedChange,
  type ProposalRow,
} from './types.js';

function nowStatuses(): ProposalStatus[] {
  return ['pending', 'approved', 'rejected', 'committed', 'failed'];
}

function parseChanges(json: string): ProposedChange[] {
  const raw = JSON.parse(json) as unknown;
  if (!Array.isArray(raw)) return [];
  return raw.map((c) => ProposedChangeSchema.parse(c));
}

export function getProposal(
  db: Database.Database,
  id: string,
): ProposalRow | undefined {
  return db.prepare('SELECT * FROM proposals WHERE id = ?').get(id) as
    | ProposalRow
    | undefined;
}

export function createProposal(
  db: Database.Database,
  input: CreateProposalInput,
): ProposalRow {
  const changes = input.changes.map((c) => ProposedChangeSchema.parse(c));
  const registry = getEntityRegistry();
  for (const change of changes) {
    const handler = registry.get(change.entity);
    if (!handler) {
      throw new Error(`Unknown entity type: ${change.entity}`);
    }
    handler.schema.parse(change.payload);
  }

  const id = uuidv4();
  db.prepare(
    `INSERT INTO proposals
      (id, project_id, session_id, agent_id, status, narrative, changes_json, audit_json, error)
     VALUES (?,?,?,?, 'pending', ?, ?, '{}', '')`,
  ).run(
    id,
    input.projectId,
    input.sessionId ?? '',
    input.agentId ?? '',
    input.narrative ?? '',
    JSON.stringify(changes),
  );

  const row = getProposal(db, id);
  if (!row) throw new Error('Failed to create proposal');
  return row;
}

function setStatus(
  db: Database.Database,
  id: string,
  status: ProposalStatus,
  error = '',
): ProposalRow {
  if (!nowStatuses().includes(status)) {
    throw new Error(`Invalid proposal status: ${status}`);
  }
  db.prepare(
    `UPDATE proposals SET status=?, error=?, updated_at=datetime('now') WHERE id=?`,
  ).run(status, error, id);
  const row = getProposal(db, id);
  if (!row) throw new Error(`Proposal not found: ${id}`);
  return row;
}

export function approveProposal(
  db: Database.Database,
  id: string,
): ProposalRow {
  const row = getProposal(db, id);
  if (!row) throw new Error(`Proposal not found: ${id}`);
  if (row.status !== 'pending' && row.status !== 'failed') {
    throw new Error(`Cannot approve proposal in status=${row.status}`);
  }
  return setStatus(db, id, 'approved');
}

export function rejectProposal(
  db: Database.Database,
  id: string,
): ProposalRow {
  const row = getProposal(db, id);
  if (!row) throw new Error(`Proposal not found: ${id}`);
  if (row.status === 'committed') {
    throw new Error('Cannot reject a committed proposal');
  }
  return setStatus(db, id, 'rejected');
}

export function commitProposal(
  db: Database.Database,
  id: string,
): ProposalRow {
  const row = getProposal(db, id);
  if (!row) throw new Error(`Proposal not found: ${id}`);
  if (row.status === 'rejected') {
    throw new Error('Cannot commit a rejected proposal');
  }
  if (row.status === 'committed') {
    return row;
  }

  const changes = parseChanges(row.changes_json);
  const registry = getEntityRegistry();
  const ctx = {
    projectId: row.project_id,
    sessionId: row.session_id,
    agentId: row.agent_id,
    narrative: row.narrative,
    proposalId: row.id,
  };

  const run = db.transaction(() => {
    for (const change of changes) {
      const handler = registry.get(change.entity);
      if (!handler) {
        throw new Error(`Unknown entity type: ${change.entity}`);
      }
      handler.schema.parse(change.payload);
      handler.apply(db, change, ctx);
    }
    db.prepare(
      `UPDATE proposals SET status='committed', error='', updated_at=datetime('now') WHERE id=?`,
    ).run(id);
  });

  try {
    run();
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    return setStatus(db, id, 'failed', message);
  }

  const committed = getProposal(db, id);
  if (!committed) throw new Error(`Proposal not found after commit: ${id}`);
  return committed;
}
