/** Retry limits for audit-fix and goal-judge loops. */
export interface RetryPolicy {
  maxFix: number;
  maxJudge: number;
}

export const DEFAULT_RETRY_POLICY: RetryPolicy = {
  maxFix: 1,
  maxJudge: 1,
};
