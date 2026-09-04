import { z } from 'zod';
import type { ProposalStatus } from '@xujing/core';

export const ProposalActionSchema = z.enum([
  'create',
  'update',
  'delete',
  'merge',
]);
export type ProposalAction = z.infer<typeof ProposalActionSchema>;

export const ProposedChangeSchema = z.object({
  entity: z.string().min(1),
  action: ProposalActionSchema,
  payload: z.record(z.unknown()).default({}),
  summary: z.string().optional(),
});
export type ProposedChange = z.infer<typeof ProposedChangeSchema>;

export interface CreateProposalInput {
  projectId: string;
  sessionId?: string;
  agentId?: string;
  narrative?: string;
  changes: ProposedChange[];
}

export interface ProposalRow {
  id: string;
  project_id: string;
  session_id: string;
  agent_id: string;
  status: ProposalStatus;
  narrative: string;
  changes_json: string;
  audit_json: string;
  error: string;
  created_at: string;
  updated_at: string;
}

export interface ApplyContext {
  projectId: string;
  sessionId: string;
  agentId: string;
  narrative: string;
  proposalId: string;
}

export interface EntityHandler {
  schema: z.ZodType;
  apply(
    db: import('better-sqlite3').Database,
    change: ProposedChange,
    ctx: ApplyContext,
  ): void;
}
