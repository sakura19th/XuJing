export type {
  ProposalAction,
  ProposedChange,
  CreateProposalInput,
  ProposalRow,
  ApplyContext,
  EntityHandler,
} from './types.js';

export {
  ProposalActionSchema,
  ProposedChangeSchema,
} from './types.js';

export {
  createDefaultRegistry,
  getEntityRegistry,
  registerEntity,
  listRegisteredEntities,
} from './registry.js';

export {
  createProposal,
  approveProposal,
  rejectProposal,
  commitProposal,
  getProposal,
} from './proposal.js';

export {
  proposeChanges,
  submitChapter,
  ProposeChangesArgsSchema,
  SubmitChapterArgsSchema,
  type ProposeChangesArgs,
  type ProposeChangesResult,
  type SubmitChapterArgs,
} from './tools.js';
