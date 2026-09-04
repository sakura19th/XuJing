import type Database from 'better-sqlite3';
import {
  DEFAULT_RETRY_POLICY,
  initialWriterLoopState,
  reduceWriterLoop,
  type AuditVerdict,
  type RetryPolicy,
  type WriterLoopState,
} from '@xujing/core';
import { randomUUID } from 'node:crypto';
import { OrchestratorBus, type OrchestratorEvent } from './events.js';
import { upsertSessionRuntime } from './session-runtime.js';
import { stageTools } from './stage-tools.js';

/**
 * Minimal proposal API — prefer `@xujing/proposal` when that package lands.
 * TODO(import @xujing/proposal): replace with ProposalStore from workspace package.
 */
export interface ProposalCreateInput {
  projectId: string;
  sessionId: string;
  agentId: string;
  narrative: string;
  changes: unknown[];
  audit?: { verdict: AuditVerdict; findings: string[] };
}

export interface ProposalHandle {
  id: string;
  status: string;
}

export interface ProposalPort {
  create(input: ProposalCreateInput): Promise<ProposalHandle>;
}

/**
 * Minimal agent/tool-loop port — prefer `@xujing/agent` when ready.
 * TODO(import @xujing/agent): wire real tool loop + templates.
 */
export interface WriterStagePort {
  /** Run generate/fix tool loop; return narrative (+ optional beats). */
  generate(opts: {
    chapterNo: number;
    brief?: string;
    tools: string[];
    priorNarrative?: string;
    findings?: string[];
  }): Promise<{ narrative: string; beats?: unknown }>;
  /** Run audit; return traffic-light verdict. */
  audit(opts: {
    chapterNo: number;
    narrative: string;
    tools: string[];
  }): Promise<{ verdict: AuditVerdict; findings: string[] }>;
}

export interface RunWriterLoopOpts {
  db: Database.Database;
  projectId: string;
  sessionId: string;
  chapterNo: number;
  brief?: string;
  agent?: WriterStagePort;
  proposals?: ProposalPort;
  policy?: RetryPolicy;
  bus?: OrchestratorBus;
}

export interface RunWriterLoopResult {
  state: WriterLoopState;
  proposalId: string;
  events: OrchestratorEvent[];
}

/** Default in-DB proposal insert when @xujing/proposal is absent. */
export function createDbProposalPort(db: Database.Database): ProposalPort {
  return {
    async create(input) {
      const id = randomUUID();
      db.prepare(
        `INSERT INTO proposals
           (id, project_id, session_id, agent_id, status, narrative, changes_json, audit_json)
         VALUES (?, ?, ?, ?, 'pending', ?, ?, ?)`,
      ).run(
        id,
        input.projectId,
        input.sessionId,
        input.agentId,
        input.narrative,
        JSON.stringify(input.changes),
        JSON.stringify(input.audit ?? {}),
      );
      return { id, status: 'pending' };
    },
  };
}

/** Stub agent that synthesizes placeholder narrative without LLM. */
export function createStubWriterPort(): WriterStagePort {
  return {
    async generate({ chapterNo, brief, priorNarrative, findings }) {
      if (priorNarrative && findings?.length) {
        return {
          narrative: `${priorNarrative}\n\n【改稿】针对：${findings.join('；')}`,
        };
      }
      return {
        narrative: `【第${chapterNo}章草稿】${brief?.trim() || '（无 brief）'}\n\n……`,
      };
    },
    async audit() {
      return { verdict: 'green' as const, findings: [] };
    },
  };
}

/**
 * Drive/writer.loop runner using @xujing/core reduceWriterLoop.
 * Flow: generate (tool loop) → audit → fix if red → submit → pending proposalId.
 */
export async function runWriterLoop(
  opts: RunWriterLoopOpts,
): Promise<RunWriterLoopResult> {
  const policy = opts.policy ?? DEFAULT_RETRY_POLICY;
  const bus = opts.bus ?? new OrchestratorBus();
  const agent = opts.agent ?? createStubWriterPort();
  const proposals = opts.proposals ?? createDbProposalPort(opts.db);
  const recorded: OrchestratorEvent[] = [];
  const push = (ev: OrchestratorEvent) => {
    recorded.push(ev);
    bus.emit(ev);
  };

  let state = reduceWriterLoop(
    initialWriterLoopState(),
    { type: 'start', chapterNo: opts.chapterNo, brief: opts.brief },
    policy,
  );
  push({
    type: 'stage_changed',
    stage: state.stage,
    chapterNo: opts.chapterNo,
    agentId: 'writer',
  });
  persistDrive(opts, state);

  // --- generate ---
  const genTools = stageTools('writer', 'generate', 'loop');
  const generated = await agent.generate({
    chapterNo: opts.chapterNo,
    brief: opts.brief,
    tools: genTools,
  });
  push({ type: 'content_delta', text: generated.narrative, role: 'narrative' });
  state = reduceWriterLoop(
    state,
    { type: 'generated', narrative: generated.narrative, beats: generated.beats },
    policy,
  );
  push({
    type: 'stage_changed',
    stage: state.stage,
    chapterNo: opts.chapterNo,
    agentId: 'writer',
  });
  persistDrive(opts, state);

  // --- audit / fix loop ---
  while (state.stage === 'audit' || state.stage === 'fix') {
    if (state.stage === 'audit') {
      const auditTools = stageTools('writer', 'audit', 'loop');
      const audited = await agent.audit({
        chapterNo: opts.chapterNo,
        narrative: state.narrative ?? '',
        tools: auditTools,
      });
      state = reduceWriterLoop(
        state,
        {
          type: 'audited',
          verdict: audited.verdict,
          findings: audited.findings,
        },
        policy,
      );
      push({
        type: 'stage_changed',
        stage: state.stage,
        chapterNo: opts.chapterNo,
        agentId: 'writer',
      });
      persistDrive(opts, state);
      continue;
    }

    // fix
    const fixTools = stageTools('writer', 'fix', 'loop');
    const fixed = await agent.generate({
      chapterNo: opts.chapterNo,
      brief: opts.brief,
      tools: fixTools,
      priorNarrative: state.narrative,
      findings: state.audit?.findings,
    });
    push({ type: 'content_delta', text: fixed.narrative, role: 'narrative' });
    state = reduceWriterLoop(
      state,
      { type: 'fixed', narrative: fixed.narrative },
      policy,
    );
    push({
      type: 'stage_changed',
      stage: state.stage,
      chapterNo: opts.chapterNo,
      agentId: 'writer',
    });
    persistDrive(opts, state);
  }

  // --- submit proposal (pending) ---
  const handle = await proposals.create({
    projectId: opts.projectId,
    sessionId: opts.sessionId,
    agentId: 'writer',
    narrative: state.narrative ?? '',
    changes: [
      {
        kind: 'chapter_body',
        chapter_no: opts.chapterNo,
        body: state.narrative ?? '',
      },
    ],
    audit: state.audit,
  });
  state = reduceWriterLoop(
    state,
    { type: 'submitted', proposalId: handle.id },
    policy,
  );
  push({
    type: 'proposal_ready',
    proposalId: handle.id,
    status: handle.status,
    chapterNo: opts.chapterNo,
  });
  push({
    type: 'stage_changed',
    stage: state.stage,
    chapterNo: opts.chapterNo,
    agentId: 'writer',
  });
  persistDrive(opts, state);
  push({ type: 'done' });

  return { state, proposalId: handle.id, events: recorded };
}

function persistDrive(opts: RunWriterLoopOpts, state: WriterLoopState): void {
  try {
    upsertSessionRuntime(opts.db, {
      sessionId: opts.sessionId,
      projectId: opts.projectId,
      agentThread: 'writer',
      drive: {
        mode: 'loop',
        chapterNo: opts.chapterNo,
        stage: state.stage,
        fixCount: state.fixCount,
        proposalId: state.proposalId,
        audit: state.audit,
      },
    });
  } catch {
    // session_runtime may be unavailable in unit tests without migrate
  }
}
