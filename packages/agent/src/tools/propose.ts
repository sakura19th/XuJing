import { z } from 'zod';
import {
  ProposeChangesArgsSchema,
  SubmitChapterArgsSchema,
  proposeChanges,
  submitChapter,
} from '@xujing/proposal';
import type { ToolDefinition } from '../types.js';

export const proposeChangesTool: ToolDefinition = {
  name: 'propose_changes',
  description:
    'Validate structured entity changes and create a pending proposal for write-back.',
  schema: ProposeChangesArgsSchema.omit({ projectId: true }).extend({
    projectId: z.string().optional(),
  }),
  async invoke(args, ctx) {
    const projectId =
      (typeof args.projectId === 'string' && args.projectId) || ctx.projectId;
    return proposeChanges(ctx.db, {
      ...args,
      projectId,
      sessionId:
        (typeof args.sessionId === 'string' && args.sessionId) ||
        ctx.sessionId,
      agentId:
        (typeof args.agentId === 'string' && args.agentId) || ctx.agentId,
      narrative: typeof args.narrative === 'string' ? args.narrative : undefined,
      changes: args.changes as never,
    });
  },
};

export const submitChapterTool: ToolDefinition = {
  name: 'submit_chapter',
  description:
    'Create a proposal that writes a single chapter_body from narrative/body.',
  schema: SubmitChapterArgsSchema.omit({ projectId: true }).extend({
    projectId: z.string().optional(),
  }),
  async invoke(args, ctx) {
    const projectId =
      (typeof args.projectId === 'string' && args.projectId) || ctx.projectId;
    return submitChapter(ctx.db, {
      projectId,
      sessionId:
        (typeof args.sessionId === 'string' && args.sessionId) ||
        ctx.sessionId,
      agentId:
        (typeof args.agentId === 'string' && args.agentId) || ctx.agentId,
      narrative: String(args.narrative ?? ''),
      chapterNo: Number(args.chapterNo),
      title: typeof args.title === 'string' ? args.title : undefined,
      body: typeof args.body === 'string' ? args.body : undefined,
      docId: typeof args.docId === 'string' ? args.docId : undefined,
      outlineChapterId:
        typeof args.outlineChapterId === 'string'
          ? args.outlineChapterId
          : undefined,
      payload:
        args.payload && typeof args.payload === 'object'
          ? (args.payload as Record<string, unknown>)
          : undefined,
    });
  },
};
