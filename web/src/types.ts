export type LockInfo = {
  held: boolean;
  message: string;
  info?: { session_id?: string; pid?: number } | null;
};

export type Meta = {
  project_name: string;
  project_id: string;
  db_path: string;
  lock: LockInfo;
};

export type OutputItem = {
  id: string;
  project_id: string;
  scene_id: string | null;
  preview: string;
  created_at: string;
};

export type OutputDetail = {
  id: string;
  project_id: string;
  scene_id: string | null;
  narrative: string;
  created_at: string;
};

export type SessionItem = {
  id: string;
  title: string;
  turn_count: number;
  updated_at: string;
  updated_at_fmt: string;
  last_user_preview: string;
  current_snapshot_id: string | null;
  agent_thread?: string;
};

export type TranscriptEvent = {
  id: string;
  turn: number;
  kind: string;
  text: string;
  snapshot_id?: string | null;
  ts: string;
};

export type SessionDetail = {
  meta: SessionItem & Record<string, unknown>;
  events: TranscriptEvent[];
};

export type DbTable = {
  name: string;
  editable: boolean;
};

export type DbTablesResponse = {
  tables: DbTable[];
  editable_tables: string[];
  lock: LockInfo;
};

export type DbPage = {
  table: string;
  columns: string[];
  rows: Record<string, string>[];
  total: number;
  offset: number;
  limit: number;
  editable: boolean;
  editable_columns: string[];
  /** 行主键列：通常为 id；outline_state / worldbuild_state 为 project_id */
  id_column?: string;
};

export type DbRowResponse = {
  table: string;
  id: string;
  row: Record<string, unknown>;
  editable: boolean;
  editable_columns: string[];
};

export type ChapterListItem = {
  id: string;
  chapter_no: number;
  title: string;
  display_title: string;
  word_count: number;
  status: string;
};

export type ChapterDetail = {
  id: string;
  project_id: string;
  doc_id: string;
  outline_chapter_id: string;
  chapter_no: number;
  title: string;
  display_title: string;
  body: string;
  word_count: number;
  status: string;
  version: number;
};

export type ChapterRevisionMeta = {
  id: string;
  chapter_id: string;
  rev_no: number;
  title: string;
  word_count: number;
  source: string;
  note: string;
  created_at: string;
  is_current: boolean;
};

export type ChapterRevisionDetail = {
  id: string;
  chapter_id: string;
  project_id: string;
  rev_no: number;
  title: string;
  body: string;
  word_count: number;
  source: string;
  note: string;
  created_at: string;
};

export type SelectionReviseRequest = {
  selected_text: string;
  before?: string;
  after?: string;
  instruction: string;
};

export type SelectionReviseDone = {
  routed_agent: string;
  revised_fragment: string | null;
  modify_summary: string | null;
  craft_block: string | null;
  raw: string;
};

export type AppConfig = {
  project: { name: string };
  security: {
    db_sandbox: string;
    approval_policy: string;
  };
  context: {
    assembler: string;
    window_tokens: number;
    budget_ratio: number;
  };
  usage: { enabled: boolean };
};

export type Selection =
  | { kind: "none" }
  | { kind: "output"; id: string }
  | { kind: "session"; id: string }
  | { kind: "chapter"; id: string }
  | { kind: "db"; table: string; id: string }
  | { kind: "settings" }
  | { kind: "compare"; runId?: string }
  | { kind: "global"; domain: import("./globalCraftDomains").GlobalCraftDomain; id?: string };

export type LeftTab = "outputs" | "sessions" | "chapters" | "compare" | "global";

export type GlobalEffectListItem = {
  id: string;
  domain: string;
  slug: string;
  name: string;
  when_to_use: string;
  /** 列表接口（catalog）不返回全文；详情再取 */
  prompt_block?: string;
  profile_json?: string;
  version?: number;
  variant_count?: number;
  tone_fit?: string;
};

export type GlobalVariant = {
  id: string;
  effect_id: string;
  label: string;
  factors_json: string;
  structure: string;
  example_anon: string;
  fit: string;
  avoid: string;
  source_refs: string;
  sort_order: number;
};

export type GlobalEffectDetail = GlobalEffectListItem & {
  variants: GlobalVariant[];
};

export type GlobalEffectsListResponse = {
  total: number;
  offset: number;
  limit: number;
  domain: string;
  effects: GlobalEffectListItem[];
};

export type EffectsMergeCluster = {
  keep_id: string;
  merge_ids: string[];
  reason?: string;
  name?: string;
  when_to_use?: string;
  prompt_block?: string;
};

export type EffectsMergeProposeResponse = {
  domain: string;
  profile: string;
  clusters: EffectsMergeCluster[];
  warnings: string[];
};

export type EffectsMergeApplyResponse = {
  applied: number;
  deleted_effect_ids: string[];
  warnings: string[];
};

export type GlobalExtractorNovelsResponse = {
  dir: string;
  novels: { name: string; path: string }[];
};

export type GlobalExtractJob = {
  id: string;
  status: "running" | "awaiting_confirm" | "failed" | "committed" | "discarded";
  file: string;
  chapters?: string | null;
  chunks?: string | null;
  progress: string;
  error?: string | null;
  summary?: {
    effects: number;
    variants: number;
    paragraphs: number;
    chapters_analyzed: number;
    source_path: string;
  } | null;
};

export type CompareProfile = {
  name: string;
  provider: string;
  model: string;
  has_api_key: boolean;
};

export type CompareModeMeta = {
  id: string;
  label: string;
  needs_chapter: boolean;
  chapter_optional: boolean;
  needs_task: boolean;
};

export type CompareScore = {
  overall: number;
  scores: Record<string, number>;
  strengths?: string[];
  weaknesses?: string[];
  comment?: string;
};

export type CompareCandidate = {
  index: number;
  profile: string;
  model: string;
  text: string;
  error?: string | null;
  done: boolean;
  score?: CompareScore | null;
  audit_error?: string | null;
  tool_summaries?: string[];
};

export type CompareBatchCandidate = {
  index: number;
  score: CompareScore;
};

export type CompareRunSnapshot = {
  id: string;
  status: "running" | "done" | "failed";
  prompt: string;
  system: string;
  auditor: string;
  generators: string[];
  candidates: CompareCandidate[];
  ranking: number[];
  best_index?: number | null;
  verdict?: string;
  auditing?: boolean;
  error?: string | null;
  mode?: string;
  chapter_no?: number | null;
  enable_tools?: boolean;
  created_at?: string;
};

export type CompareRunListItem = {
  id: string;
  status: string;
  mode: string;
  chapter_no?: number | null;
  created_at: string;
  created_at_fmt: string;
  auditor: string;
  generators: string[];
  preview: string;
  best_profile?: string | null;
};

export type CompareEvent =
  | { type: "candidate_started"; index: number; profile: string }
  | { type: "candidate_delta"; index: number; text: string }
  | { type: "candidate_done"; index: number; text: string; error?: string }
  | { type: "candidate_tool"; index: number; summary: string }
  | { type: "audit_started" }
  | {
      type: "audit_done";
      best_index?: number;
      ranking?: number[];
      verdict?: string;
      candidates?: CompareBatchCandidate[];
      error?: string;
    }
  | { type: "run_done"; ranking: number[] };
