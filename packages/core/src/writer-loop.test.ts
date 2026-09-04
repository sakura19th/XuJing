import { describe, expect, it } from 'vitest';
import { DEFAULT_RETRY_POLICY } from './retry.js';
import {
  initialWriterLoopState,
  reduceWriterLoop,
  type WriterLoopState,
} from './writer-loop.js';

describe('reduceWriterLoop', () => {
  it('starts from idle/done into generate', () => {
    const next = reduceWriterLoop(initialWriterLoopState(), {
      type: 'start',
      chapterNo: 3,
      brief: '夜雨',
    });
    expect(next).toEqual({
      stage: 'generate',
      chapterNo: 3,
      title: '夜雨',
      fixCount: 0,
    });
  });

  it('runs generate → audit → pending → done on green', () => {
    let s: WriterLoopState = reduceWriterLoop(initialWriterLoopState(), {
      type: 'start',
      chapterNo: 1,
    });
    s = reduceWriterLoop(s, {
      type: 'generated',
      narrative: '甲推开门。',
      beats: [{ order: 1 }],
    });
    expect(s.stage).toBe('audit');
    expect(s.narrative).toBe('甲推开门。');

    s = reduceWriterLoop(s, {
      type: 'audited',
      verdict: 'green',
      findings: [],
    });
    expect(s.stage).toBe('pending');
    expect(s.audit?.verdict).toBe('green');

    s = reduceWriterLoop(s, { type: 'submitted', proposalId: 'p1' });
    expect(s.proposalId).toBe('p1');
    expect(s.stage).toBe('pending');

    s = reduceWriterLoop(s, { type: 'committed' });
    expect(s.stage).toBe('done');
  });

  it('fixes once on red then proceeds when still red after maxFix', () => {
    let s = reduceWriterLoop(initialWriterLoopState(), {
      type: 'start',
      chapterNo: 2,
    });
    s = reduceWriterLoop(s, { type: 'generated', narrative: '草稿' });
    s = reduceWriterLoop(s, {
      type: 'audited',
      verdict: 'red',
      findings: ['AI味'],
    });
    expect(s.stage).toBe('fix');
    expect(s.fixCount).toBe(0);

    s = reduceWriterLoop(s, { type: 'fixed', narrative: '改稿' });
    expect(s.stage).toBe('audit');
    expect(s.fixCount).toBe(1);
    expect(s.narrative).toBe('改稿');

    s = reduceWriterLoop(s, {
      type: 'audited',
      verdict: 'red',
      findings: ['仍弱'],
    });
    expect(s.stage).toBe('pending');
    expect(s.fixCount).toBe(DEFAULT_RETRY_POLICY.maxFix);
  });

  it('skips fix on yellow', () => {
    let s = reduceWriterLoop(initialWriterLoopState(), {
      type: 'start',
      chapterNo: 1,
    });
    s = reduceWriterLoop(s, { type: 'generated', narrative: '稿' });
    s = reduceWriterLoop(s, {
      type: 'audited',
      verdict: 'yellow',
      findings: ['节奏略平'],
    });
    expect(s.stage).toBe('pending');
  });

  it('reset clears to done', () => {
    let s = reduceWriterLoop(initialWriterLoopState(), {
      type: 'start',
      chapterNo: 9,
    });
    s = reduceWriterLoop(s, { type: 'reset' });
    expect(s).toEqual(initialWriterLoopState());
  });
});
