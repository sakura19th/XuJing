import { describe, expect, it } from 'vitest';
import { extractChapterNumbers, planGoal } from './plan.js';

describe('planGoal heuristic', () => {
  it('maps 设定/world to setting', () => {
    const plan = planGoal('帮我补全世界观设定');
    expect(plan.items.some((i) => i.capability === 'setting')).toBe(true);
  });

  it('maps 大纲 to outline', () => {
    const plan = planGoal('先写一份大纲');
    expect(plan.items.some((i) => i.capability === 'outline')).toBe(true);
  });

  it('maps 第N章 / 写 to writer.loop items', () => {
    const plan = planGoal('写第3章和第5章');
    const loops = plan.items.filter((i) => i.capability === 'writer.loop');
    expect(loops.map((i) => i.chapterNo)).toEqual([3, 5]);
  });

  it('falls back to director clarify when brief is vague', () => {
    const plan = planGoal('你好');
    expect(plan.items[0]?.agent).toBe('director');
  });
});

describe('extractChapterNumbers', () => {
  it('parses spaced chapter markers', () => {
    expect(extractChapterNumbers('请写第 12 章')).toEqual([12]);
  });
});
