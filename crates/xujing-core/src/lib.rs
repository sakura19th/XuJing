//! 虚静核心：沙箱 × 审批、pending 写回、会话相关类型。

pub mod approval;
pub mod collab;
pub mod collaboration;
pub mod config;
pub mod craft;
pub mod drive;
pub mod evaluator;
pub mod goal;
pub mod reverse_kind;
pub mod lock;
pub mod pending;
pub mod policy;
pub mod sandbox;
pub mod session;
pub mod snapshot;
pub mod writeback;

pub use approval::ApprovalPolicy;
pub use goal::{
    decide_writeback_with_goal, default_imitate_extract_queue, default_imitate_reverse_queue,
    parse_goal_body_target, parse_goal_intent, parse_goal_volumes_target, GoalAuditMemos,
    GoalConfirm, GoalItemStatus, GoalPhase, GoalPlanItem, GoalStatus, ParsedBodyTarget,
    ParsedGoalIntent, ThreadGoal, ThreadGoalRuntime,
};
pub use collaboration::{CollaborationHub, CollaborationRegistry, NoopCollaborationHub};
pub use config::{
    default_routing_keys, ensure_default_llm_config, ensure_global_dir, global_dir,
    llm_config_path, load_config, load_llm_config, load_llm_config_at, resolve_key,
    save_app_config, save_llm_config, save_llm_config_at, set_llm_http_proxy, set_llm_http_proxy_at,
    set_llm_profile_sampling, set_llm_profile_sampling_at, write_default_config,
    write_default_llm_toml_at, AgentSection, AppConfig, ContextSection, ExtractorSection,
    GoalSection, LlmProfile, LlmProfileSampling, LlmSection, ProjectSection, SecuritySection,
    UsageSection, WritingSection, CURRENT_LLM_SCHEMA, DEFAULT_LLM_TOML,
    resolve_extractor_root, validate_extractor_dir,
};
pub use craft::{
    craft_diff_summary, CraftExtractKind, CraftProfileRow, PendingCraftUpdate, WritingStyleCraft,
};
pub use collab::{
    clamp_wait_timeout_ms, is_collab_spawn_agent, normalize_task_name, CollabRuntime, CollabTask,
    CollabTaskStatus, ForkTurns, COLLAB_DEFAULT_MAX_CONCURRENT, COLLAB_DEFAULT_WAIT_TIMEOUT_MS,
    COLLAB_MAX_WAIT_TIMEOUT_MS, COLLAB_MIN_WAIT_TIMEOUT_MS, COLLAB_SPAWN_AGENTS,
    COLLAB_SUMMARY_MAX_CHARS,
};
pub use drive::{
    DriveRuntime, DriveStage, DRIVE_MAX_AUDIT_FIX_ROUNDS, DRIVE_MAX_PRECHECK_FIX_ROUNDS,
};
pub use reverse_kind::ReverseKind;
pub use evaluator::{EvaluationResult, Evaluator, NoopEvaluator};
pub use lock::{CliLockInfo, LockError, ProjectLock, LOCK_FILENAME};
pub use pending::{PendingWriteback, StateChange, StateChanges};
pub use policy::{
    decide_writeback, pending_diff_summary, WriteOpKind, WritebackDecision,
};
pub use sandbox::DbSandbox;
pub use session::{
    clamp_session_selection, format_session_time, is_safe_path_id, move_session_selection,
    session_has_substance, truncate_user_preview, JsonlSessionStore, SessionError, SessionMeta,
    SessionStore, TranscriptEvent, TranscriptKind,
};
pub use snapshot::{SnapshotError, SnapshotInfo, WorldSnapshotStore};
pub use writeback::{WritebackError, WritebackResult};

/// 指令文件默认字节上限（32 KiB）。
pub const INSTRUCTION_BYTE_LIMIT: usize = 32 * 1024;

/// 默认上下文窗口与预算比例。
pub const DEFAULT_WINDOW_TOKENS: u32 = 128_000;
pub const DEFAULT_BUDGET_RATIO: f64 = 0.55;
