import { describe, expect, it } from 'vitest';
import { isGoalItemDone } from './goal.js';

describe('isGoalItemDone', () => {
  it('is true when committed and green', () => {
    expect(
      isGoalItemDone({ proposalCommitted: true, verdict: 'green' }),
    ).toBe(true);
  });

  it('is true when committed and yellow', () => {
    expect(
      isGoalItemDone({ proposalCommitted: true, verdict: 'yellow' }),
    ).toBe(true);
  });

  it('is true when committed with null verdict', () => {
    expect(isGoalItemDone({ proposalCommitted: true, verdict: null })).toBe(
      true,
    );
  });

  it('is false when committed but red', () => {
    expect(
      isGoalItemDone({ proposalCommitted: true, verdict: 'red' }),
    ).toBe(false);
  });

  it('is false when not committed', () => {
    expect(
      isGoalItemDone({ proposalCommitted: false, verdict: 'green' }),
    ).toBe(false);
    expect(isGoalItemDone({ proposalCommitted: false, verdict: null })).toBe(
      false,
    );
  });
});
