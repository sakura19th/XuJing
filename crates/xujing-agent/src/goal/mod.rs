//! Goal 跨域编排：Capability 注册表、确定性 planner、空闲续跑。

mod capability;
mod nudge;
mod parse;
mod planner;
mod runtime;
mod tools;

pub use capability::{
    CapabilityId, CapabilityKind, CapabilityMeta, CapabilityRegistry, CAPABILITY_CATALOG,
};
pub use nudge::{
    goal_item_audit_focus, render_audit_fix_nudge, render_continuation_nudge, render_domain_nudge,
    render_goal_gate_prompt, render_goal_item_done_prompt, render_goal_item_task_brief,
    render_goal_plan_prompt, render_goal_verify_prompt, NudgeDomain,
};
pub use parse::{
    extract_json_slice, format_snapshot_summary_value, parse_goal_gate_json, parse_goal_item_done_json,
    parse_goal_plan_json, parse_goal_verify_json, GoalVerifyDecision, ParsedGoalGate,
    ParsedGoalItemDone, ParsedGoalPlan, ParsedGoalVerify,
};
pub use planner::{
    fallback_items_from_heuristic, goal_wants_revision, infer_audit_mode, item_ready_to_judge,
    parse_chapter_no_from_text, parse_chapter_nos_from_text, plan_next, DomainSnapshot, PlanStep,
    MAX_AUDIT_FIX_ROUNDS, MAX_CHAPTER_EXPAND, MAX_ITEM_JUDGE_ROUNDS, REVISION_INTENT_KEYWORDS,
};
pub use runtime::{
    apply_body_target, apply_body_target_ex, build_goal_from_objective,
    build_goal_from_objective_ex, GoalRuntime,
};
pub use tools::{GetGoalTool, SharedGoalHandle, UpdateGoalTool};
