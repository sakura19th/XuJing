//! Agent 生命周期、Tool Registry、Narrative 回合（二阶段提取）。

pub mod audit_tool;
pub mod agent_compare;
pub mod body_compare;
pub mod compact;
pub mod config;
pub mod drive;
pub mod earth_name;
pub mod goal;
pub mod history;
pub mod mcp;
pub mod narrative;
pub mod output;
pub mod registry;
pub mod selection_revise;
pub mod shared_llm;
pub mod subagent;
pub mod tool;
pub mod tool_loop;
pub mod ui_progress;
pub mod user_input;

pub use audit_tool::{
    enrich_body_audit_args, extract_body_from_markers, extract_fix_draft, find_draft_chapter_text,
    normalize_audit_report, parse_commit_advice, parse_fix_routes, resolve_body_audit_chapter_no,
    run_nested_audit, run_nested_audit_labeled, BodyAuditTool, DriveBeatsAuditTool,
    DriveShotAuditTool, EditorAuditTool, FixRouteItem, MaintainAuditTool, OutlineAuditTool,
    WorldbuildAuditTool,
};
pub use agent_compare::{
    build_agent_compare_prompt, compare_mode_catalog, is_compare_agent, load_project_instructions,
    AgentCompareError, AgentComparePrompt, CompareModeMeta, COMPARE_AGENT_IDS,
};
pub use body_compare::{build_body_compare_prompt, BodyCompareError, BodyComparePrompt};
pub use compact::{estimate_transcript_tokens, Compactor, LlmCompactor};
pub use drive::{
    condense_audit_report_for_revise, decide_shot_next, extract_beats_draft, extract_effect_draft,
    extract_lock_terms, extract_prose_draft, extract_shot_body_plain, parse_drive_beat_summaries,
    parse_drive_ending_hook, parse_drive_title, render_drive_accept,
    render_drive_beats_audit_revise, render_drive_beats_gen, render_drive_beats_revise,
    render_drive_clarify, render_drive_clarify_continue, render_drive_prose_audit_revise,
    render_drive_prose_gen, render_drive_prose_precheck_revise, render_drive_prose_revise,
    render_drive_prose_shot_audit_revise, render_drive_prose_shot_gen,
    render_drive_prose_shot_precheck_revise, render_lock_terms_block, render_shot_audit_digest,
    resolve_stitch_title, shot_handoff_tail, split_beat_pe, split_prose_draft,
    stitch_shot_bodies_to_prose_draft, validate_beats_draft, ShotNextAction,
};
pub use config::AgentConfig;
pub use earth_name::{
    generate_earth_names, EarthName, GenderFilter, GenerateEarthNameTool, EARTH_NAME_TOOL,
    EARTH_NAME_TOOL_LEGACY,
};
pub use history::{drop_trailing_current_user, transcript_to_chat_history};
pub use mcp::{McpBridge, McpRegistry, NoopMcpBridge};
pub use narrative::{
    render_system_prompt, NarrativeAgent, NarrativeTurnResult, TurnPhase, TurnSampling,
};
pub use output::{OutputHandler, Phase2JsonHandler, ToolCallSummary};
pub use registry::{
    AgentFactory, AgentRegistry, BodyAgentFactory, CharacterAgentFactory, DriveAgentFactory,
    EditorAgentFactory, MaintainAgentFactory, NarrativeAgentFactory, OutlineAgentFactory,
    PolishAgentFactory, ShuangdianAgentFactory, WorldbuildAgentFactory,
};
pub use selection_revise::{
    extract_marked_block, locate_selection_in_body, parse_selection_revise_output,
    route_selection_agent, SelectionReviseParsed,
};
pub use shared_llm::SharedLlmHandle;
pub use subagent::{LoreLookupAgent, Subagent, SubagentRegistry};
pub use tool::{
    is_collab_tool_name, parse_collab_tool_call, parse_spawn_agent_args, parse_wait_agent_args,
    CollabToolCall, CollabToolResult, CraftLookupTool, DbQueryTool, DbWriteTool,
    GlobalCraftsGetTool, GlobalCraftsListTool, ListAgentsTool, OutlineProgressTool,
    PolishChapterTool, ReferenceReadTool, SpawnAgentArgs, SpawnAgentTool, StubCraftLookup,
    StubDbQuery, StubDbWrite, Tool, ToolError, ToolKind, ToolRegistry, ToolResult, WaitAgentTool,
    WorldbuildProgressTool, WritingProgressTool, LIST_AGENTS_TOOL_NAME, SPAWN_AGENT_TOOL_NAME,
    WAIT_AGENT_TOOL_NAME,
};
pub use tool_loop::{run_tool_loop, ToolLoopResult};
pub use ui_progress::UiProgressBridge;
pub use goal::{
    apply_body_target, apply_body_target_ex, build_goal_from_objective,
    build_goal_from_objective_ex, fallback_items_from_heuristic, goal_item_audit_focus,
    infer_audit_mode, parse_chapter_no_from_text, parse_chapter_nos_from_text, parse_goal_gate_json,
    parse_goal_item_done_json, parse_goal_plan_json, parse_goal_verify_json, plan_next,
    render_audit_fix_nudge, render_continuation_nudge, render_domain_nudge, render_goal_gate_prompt,
    render_goal_item_done_prompt, render_goal_item_task_brief, render_goal_plan_prompt,
    render_goal_verify_prompt, CapabilityId, CapabilityRegistry, DomainSnapshot, GetGoalTool,
    GoalRuntime, GoalVerifyDecision, NudgeDomain, ParsedGoalGate, ParsedGoalPlan, ParsedGoalVerify,
    PlanStep, SharedGoalHandle, UpdateGoalTool, CAPABILITY_CATALOG, MAX_AUDIT_FIX_ROUNDS,
    MAX_CHAPTER_EXPAND, MAX_ITEM_JUDGE_ROUNDS,
};
pub use user_input::{
    choice3_request, format_response_summary, normalize_user_input_request, parse_user_input_args,
    request_user_input_schema, yes_no_request, RequestUserInputTool, UserInputAnswer,
    UserInputRequest, UserInputResponse, UserQuestion, UserQuestionOption,
    OTHER_OPTION_DESCRIPTION, OTHER_OPTION_LABEL, REQUEST_USER_INPUT_TOOL_NAME, USER_NOTE_PREFIX,
};
