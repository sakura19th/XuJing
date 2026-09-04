import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { openWorldDb } from '@xujing/db';
import { StubProvider, systemMessage, userMessage } from '@xujing/llm';
import { v4 as uuidv4 } from 'uuid';
import {
  createBuiltinToolRegistry,
  loadAgentConfigFile,
  runToolLoop,
  resolveMode,
} from './index.js';

describe('@xujing/agent', () => {
  it('loads new agent configs with modes', () => {
    const director = loadAgentConfigFile('director');
    expect(director.agent_id).toBe('director');
    expect(director.default_mode).toBe('orchestrate');
    const mode = resolveMode(director);
    expect(mode.tools).toContain('get_goal');
    expect(mode.system_prompt_template).toBeTruthy();

    for (const id of ['setting', 'outline', 'writer', 'curator']) {
      const cfg = loadAgentConfigFile(id);
      expect(cfg.agent_id).toBe(id);
      expect(Object.keys(cfg.modes).length).toBeGreaterThan(0);
    }
  });

  it('runs tool loop with stub tool_calls then content', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'xujing-agent-'));
    const db = openWorldDb(join(dir, 'world.db'));
    const projectId = uuidv4();
    db.prepare(
      'INSERT INTO projects (id, name, root_path) VALUES (?,?,?)',
    ).run(projectId, 'demo', dir);

    const registry = createBuiltinToolRegistry();
    const provider = new StubProvider({
      script: [
        {
          kind: 'tool_calls',
          calls: [
            {
              id: 'call_1',
              type: 'function',
              function: {
                name: 'progress',
                arguments: JSON.stringify({ domain: 'all' }),
              },
            },
          ],
        },
        { kind: 'content', text: '进度已确认，继续。' },
      ],
    });

    const events = [];
    for await (const ev of runToolLoop({
      provider,
      messages: [
        systemMessage('test'),
        userMessage('看下进度'),
      ],
      tools: registry,
      toolNames: ['progress', 'db_query'],
      ctx: { db, projectId, provider, model: 'stub-model' },
      maxRounds: 4,
    })) {
      events.push(ev);
    }

    expect(events.some((e) => e.type === 'tool' && e.name === 'progress')).toBe(
      true,
    );
    const done = events.find((e) => e.type === 'done');
    expect(done?.type === 'done' && done.narrative).toContain('进度已确认');

    db.close();
  });

  it('db_query rejects writes', async () => {
    const db = openWorldDb(':memory:');
    const registry = createBuiltinToolRegistry();
    const tool = registry.get('db_query')!;
    await expect(
      tool.invoke(
        { sql: 'DELETE FROM projects' },
        { db, projectId: 'x' },
      ),
    ).rejects.toThrow(/read-only|SELECT/i);
    db.close();
  });
});
