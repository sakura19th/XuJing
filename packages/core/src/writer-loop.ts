import type { AuditVerdict, WriterLoopStage } from './types.js';
import { DEFAULT_RETRY_POLICY, type RetryPolicy } from './retry.js';

export interface WriterAuditResult {
  verdict: AuditVerdict;
  findings: string[];
}

export interface WriterLoopState {
  stage: WriterLoopStage;
  chapterNo?: number;
  title?: string;
  narrative?: string;
  beats?: unknown;
  audit?: WriterAuditResult;
  fixCount: number;
  proposalId?: string;
}

export type WriterLoopEvent =
  | { type: 'start'; chapterNo: number; brief?: string }
  | { type: 'generated'; narrative: string; beats?: unknown }
  | { type: 'audited'; verdict: AuditVerdict; findings: string[] }
  | { type: 'fixed'; narrative: string }
  | { type: 'submitted'; proposalId: string }
  | { type: 'committed' }
  | { type: 'reset' };

export function initialWriterLoopState(): WriterLoopState {
  return { stage: 'done', fixCount: 0 };
}

/**
 * Pure reducer for Drive writer.loop:
 * idle/done → generate → audit → (red && fixCount < maxFix → fix → audit)* → pending → done
 */
export function reduceWriterLoop(
  state: WriterLoopState,
  event: WriterLoopEvent,
  policy: RetryPolicy = DEFAULT_RETRY_POLICY,
): WriterLoopState {
  switch (event.type) {
    case 'start':
      return {
        stage: 'generate',
        chapterNo: event.chapterNo,
        title: event.brief,
        fixCount: 0,
      };
    case 'generated':
      return {
        ...state,
        stage: 'audit',
        narrative: event.narrative,
        beats: event.beats,
      };
    case 'audited': {
      const audit: WriterAuditResult = {
        verdict: event.verdict,
        findings: event.findings,
      };
      const needsFix =
        event.verdict === 'red' && state.fixCount < policy.maxFix;
      return {
        ...state,
        audit,
        stage: needsFix ? 'fix' : 'pending',
      };
    }
    case 'fixed':
      return {
        ...state,
        stage: 'audit',
        narrative: event.narrative,
        fixCount: state.fixCount + 1,
      };
    case 'submitted':
      return {
        ...state,
        stage: 'pending',
        proposalId: event.proposalId,
      };
    case 'committed':
      return {
        ...state,
        stage: 'done',
      };
    case 'reset':
      return initialWriterLoopState();
  }
}
