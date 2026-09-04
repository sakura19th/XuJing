import type Database from 'better-sqlite3';
import { z } from 'zod';
import { createProposal } from './proposal.js';
import { getEntityRegistry, listRegisteredEntities } from './registry.js';
import {
  ProposedChangeSchema,
  type ProposedChange,
} from './types.js';

export const ProposeChangesArgsSchema = z.object({
  projectId: z.string().min(1),
  sessionId: z.string().optional(),
  agentId: z.string().optional(),
  narrative: z.string().optional(),
  changes: z.array(ProposedChangeSchema).min(1),
});

export type ProposeChangesArgs = z.infer<typeof ProposeChangesArgsSchema>;

export interface ProposeChangesResult {
  proposalId: string;
  summaries: string[];
  entities: string[];
}

function summarize(change: ProposedChange): string {
  if (change.summary?.trim()) return change.summary.trim();
  const title =
    (typeof change.payload.title === 'string' && change.payload.title) ||
    (typeof change.payload.name === 'string' && change.payload.name) ||
    '';
  return `${change.action} ${change.entity}${title ? `: ${title}` : ''}`.trim();
}

/** Validate changes against the entity registry, create a pending proposal. */
export function proposeChanges(
  db: Database.Database,
  args: ProposeChangesArgs,
): ProposeChangesResult {
  const parsed = ProposeChangesArgsSchema.parse(args);
  const registry = getEntityRegistry();
  for (const change of parsed.changes) {
    if (!registry.has(change.entity)) {
      throw new Error(
        `Unknown entity "${change.entity}". Known: ${listRegisteredEntities().join(', ')}`,
      );
    }
    registry.get(change.entity)!.schema.parse(change.payload);
  }

  const row = createProposal(db, {
    projectId: parsed.projectId,
    sessionId: parsed.sessionId,
    agentId: parsed.agentId,
    narrative: parsed.narrative,
    changes: parsed.changes,
  });

  return {
    proposalId: row.id,
    summaries: parsed.changes.map(summarize),
    entities: parsed.changes.map((c) => c.entity),
  };
}

export const SubmitChapterArgsSchema = z.object({
  projectId: z.string().min(1),
  sessionId: z.string().optional(),
  agentId: z.string().optional(),
  narrative: z.string().min(1),
  chapterNo: z.number().int().positive(),
  title: z.string().optional(),
  body: z.string().optional(),
  docId: z.string().optional(),
  outlineChapterId: z.string().optional(),
  payload: z.record(z.unknown()).optional(),
});

export type SubmitChapterArgs = z.infer<typeof SubmitChapterArgsSchema>;

/** Create a proposal with a single chapter_body change; body defaults to narrative. */
export function submitChapter(
  db: Database.Database,
  args: SubmitChapterArgs,
): ProposeChangesResult {
  const parsed = SubmitChapterArgsSchema.parse(args);
  const body = parsed.body?.trim() ? parsed.body : parsed.narrative;
  const payload: Record<string, unknown> = {
    ...(parsed.payload ?? {}),
    chapter_no: parsed.chapterNo,
    title: parsed.title ?? (parsed.payload?.title as string | undefined) ?? '',
    body,
  };
  if (parsed.docId) payload.doc_id = parsed.docId;
  if (parsed.outlineChapterId) {
    payload.outline_chapter_id = parsed.outlineChapterId;
  }

  return proposeChanges(db, {
    projectId: parsed.projectId,
    sessionId: parsed.sessionId,
    agentId: parsed.agentId,
    narrative: parsed.narrative,
    changes: [
      {
        entity: 'chapter_body',
        action: 'create',
        payload,
        summary: `chapter_body #${parsed.chapterNo}`,
      },
    ],
  });
}
