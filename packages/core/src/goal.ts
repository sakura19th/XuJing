import type { AuditVerdict } from './types.js';

export interface GoalItemDoneInput {
  proposalCommitted: boolean;
  /** null means no audit yet; allowed when committed. */
  verdict: AuditVerdict | null;
}

/**
 * A goal item is done iff its proposal was committed and audit is not red.
 * A null verdict is OK once committed (e.g. free/polish without audit).
 */
export function isGoalItemDone(input: GoalItemDoneInput): boolean {
  return input.proposalCommitted && input.verdict !== 'red';
}
