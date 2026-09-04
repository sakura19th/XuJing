import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { openWorldDb } from '@xujing/db';
import { v4 as uuidv4 } from 'uuid';
import {
  commitProposal,
  createProposal,
  proposeChanges,
} from './index.js';

function openTempDb() {
  const dir = mkdtempSync(join(tmpdir(), 'xujing-proposal-'));
  return openWorldDb(join(dir, 'world.db'));
}

describe('@xujing/proposal', () => {
  it('creates and commits a lore_entry proposal', () => {
    const db = openTempDb();
    const projectId = uuidv4();
    db.prepare(
      'INSERT INTO projects (id, name, root_path) VALUES (?,?,?)',
    ).run(projectId, 'demo', '/tmp/demo');

    const proposal = createProposal(db, {
      projectId,
      sessionId: 's1',
      agentId: 'setting',
      narrative: '设定写入',
      changes: [
        {
          entity: 'lore_entry',
          action: 'create',
          payload: {
            entry_type: 'power_system',
            title: '灵阶',
            content: '灵阶分九层',
          },
          summary: '灵阶',
        },
      ],
    });

    expect(proposal.status).toBe('pending');

    const committed = commitProposal(db, proposal.id);
    expect(committed.status).toBe('committed');
    expect(committed.error).toBe('');

    const row = db
      .prepare(
        'SELECT title, content, entry_type FROM lore_entries WHERE project_id=?',
      )
      .get(projectId) as {
      title: string;
      content: string;
      entry_type: string;
    };
    expect(row.title).toBe('灵阶');
    expect(row.content).toBe('灵阶分九层');
    expect(row.entry_type).toBe('power_system');

    db.close();
  });

  it('proposeChanges validates entities and returns summaries', () => {
    const db = openTempDb();
    const projectId = uuidv4();
    db.prepare(
      'INSERT INTO projects (id, name, root_path) VALUES (?,?,?)',
    ).run(projectId, 'demo', '/tmp/demo');

    const result = proposeChanges(db, {
      projectId,
      changes: [
        {
          entity: 'lore_entry',
          action: 'create',
          payload: { entry_type: 'geography', title: '西岸', content: '港城' },
        },
      ],
    });
    expect(result.proposalId).toBeTruthy();
    expect(result.summaries[0]).toContain('lore_entry');

    expect(() =>
      proposeChanges(db, {
        projectId,
        changes: [
          {
            entity: 'not_a_real_entity',
            action: 'create',
            payload: {},
          },
        ],
      }),
    ).toThrow(/Unknown entity/);

    db.close();
  });
});
