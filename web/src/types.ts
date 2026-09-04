export type Meta = {
  name: string;
  project: string;
  version: string;
};

export type Health = { ok: boolean };

export type ProjectInfo = {
  id: string;
  name: string;
  root: string;
};

export type ChapterListItem = {
  id: string;
  chapter_no: number;
  title: string;
  word_count: number;
  status: string;
};

export type ChapterDetail = {
  id: string;
  project_id: string;
  chapter_no: number;
  title: string;
  body: string;
  word_count: number;
  status: string;
  version?: number;
  outline_chapter_id?: string;
  updated_at?: string;
};

export type OutlineChapter = {
  id: string;
  volume_id: string | null;
  chapter_no: number;
  title: string;
  core_event?: string;
  status_light?: "green" | "yellow" | "grey" | string;
  body_status?: string;
  body_chapter_id?: string | null;
};

export type OutlineVolume = {
  id: string;
  title: string;
  volume_no: number;
  doc_id?: string;
  chapters: OutlineChapter[];
};

export type OutlineTree = {
  volumes: OutlineVolume[];
  orphan_chapters: OutlineChapter[];
};

export type Proposal = {
  id: string;
  project_id: string;
  session_id: string;
  agent_id: string;
  status: string;
  created_at: string;
  updated_at: string;
  narrative?: string;
};

export type SessionItem = {
  id: string;
  path: string;
  created_at: string;
};

export type SessionsResponse = {
  sessions: SessionItem[];
  runtime: unknown;
};

export type DbTable = {
  name: string;
  editable: boolean;
};

export type DbTablesResponse = {
  tables: DbTable[];
  editable_tables: string[];
};

export type DbPage = {
  table: string;
  editable: boolean;
  rows: Record<string, unknown>[];
  limit: number;
  offset: number;
};

export type GlobalCraftEffect = {
  id: string;
  domain: string;
  slug: string;
  name: string;
  when_to_use?: string;
  prompt_block?: string;
  profile_json?: string;
  updated_at?: string;
};

export type GlobalCraftsResponse = {
  domain: string;
  total: number;
  offset: number;
  limit: number;
  effects: GlobalCraftEffect[];
};

export type LlmProfile = {
  provider: string;
  model: string;
  base_url: string;
  api_key: string;
  temperature?: number;
  extra_body?: Record<string, unknown>;
};

export type LlmConfig = {
  default: string;
  profiles: Record<string, LlmProfile>;
  routing: Record<string, string>;
  http_proxy?: string;
  schema_version?: number;
};

export type AgentKind = "director" | "setting" | "outline" | "writer" | "curator";

export type GoalItem = {
  id: string;
  status: string;
  title: string;
};

export type ChatEvent =
  | {
      type: "stage_changed";
      stage: string;
      chapterNo?: number;
      agentId?: string;
    }
  | { type: "content_delta"; text: string; role?: "assistant" | "narrative" }
  | {
      type: "proposal_ready";
      proposalId: string;
      status: string;
      chapterNo?: number;
    }
  | {
      type: "goal_updated";
      phase: string;
      items: GoalItem[];
    }
  | { type: "error"; message: string }
  | { type: "done" }
  | { type: string; [key: string]: unknown };

export type WriterStage =
  | "generate"
  | "audit"
  | "fix"
  | "pending"
  | "done"
  | string;

export type RightPaneSection = "proposals" | "lore" | "characters" | "meta" | "goals";
