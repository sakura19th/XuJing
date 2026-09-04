import { describe, expect, it } from 'vitest';
import { stageTools } from './stage-tools.js';

describe('stageTools', () => {
  it('returns generate whitelist for writer.loop generate', () => {
    expect(stageTools('writer', 'generate', 'loop')).toEqual([
      'db_query',
      'reference_read',
      'crafts_search',
      'crafts_get',
      'propose_changes',
      'submit_chapter',
      'progress',
    ]);
  });

  it('returns audit whitelist', () => {
    expect(stageTools('writer', 'audit', 'loop')).toEqual(['audit', 'db_query']);
  });

  it('omits crafts_search on fix', () => {
    const tools = stageTools('writer', 'fix', 'loop');
    expect(tools).not.toContain('crafts_search');
    expect(tools).toContain('propose_changes');
    expect(tools).toContain('submit_chapter');
  });

  it('returns empty for pending/done', () => {
    expect(stageTools('writer', 'pending', 'loop')).toEqual([]);
    expect(stageTools('writer', 'done', 'loop')).toEqual([]);
  });

  it('returns empty for non-writer agents', () => {
    expect(stageTools('director', 'generate', 'loop')).toEqual([]);
    expect(stageTools('outline', 'audit', 'loop')).toEqual([]);
  });
});
