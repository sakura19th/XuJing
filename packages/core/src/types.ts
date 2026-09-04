/** Agent identifiers in the TypeScript rewrite architecture. */
export type AgentId = 'director' | 'setting' | 'outline' | 'writer' | 'curator';

/** Writer execution modes. */
export type WriterMode = 'loop' | 'free' | 'polish';

/** Drive / writer.loop pipeline stages. */
export type WriterLoopStage = 'generate' | 'audit' | 'fix' | 'pending' | 'done';

/** Goal orchestration phases. */
export type GoalPhase = 'planning' | 'executing' | 'verifying' | 'complete' | 'blocked';

/** Proposal lifecycle status. */
export type ProposalStatus =
  | 'pending'
  | 'approved'
  | 'rejected'
  | 'committed'
  | 'failed';

/** Audit traffic-light verdict. */
export type AuditVerdict = 'red' | 'yellow' | 'green';
