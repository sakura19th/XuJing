//! get_goal / update_goal 模型 tools。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};
use xujing_core::{GoalStatus, ThreadGoal};

use crate::tool::{Tool, ToolError, ToolKind, ToolResult};

pub type SharedGoalHandle = Arc<Mutex<Option<ThreadGoal>>>;

pub struct GetGoalTool {
    goal: SharedGoalHandle,
}

impl GetGoalTool {
    pub fn new(goal: SharedGoalHandle) -> Self {
        Self { goal }
    }
}

#[async_trait]
impl Tool for GetGoalTool {
    fn name(&self) -> &str {
        "get_goal"
    }

    fn description(&self) -> &str {
        "读取当前会话 Goal（objective、status、正文上限章号）。无 Goal 时返回 null。"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        let g = self
            .goal
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let value = match g.as_ref() {
            Some(goal) => json!({
                "goal": {
                    "objective": goal.objective,
                    "status": goal.status.as_str(),
                    "phase": goal.phase.as_str(),
                    "plan_version": goal.plan_version,
                    "verify_rounds": goal.verify_rounds,
                    "checklist": goal.format_checklist(),
                    "body_chapter_limit": goal.body_chapter_limit,
                    "body_chapter_limit_label": goal.body_chapter_limit_label(),
                    "body_start_chapter": goal.body_start_chapter,
                    "tokens_used": goal.tokens_used,
                    "block_reason": goal.block_reason,
                }
            }),
            None => json!({ "goal": null }),
        };
        Ok(ToolResult {
            data: value,
            summary: if g.is_some() {
                "已读取 Goal".into()
            } else {
                "无 Goal".into()
            },
        })
    }
}

pub struct UpdateGoalTool {
    goal: SharedGoalHandle,
}

impl UpdateGoalTool {
    pub fn new(goal: SharedGoalHandle) -> Self {
        Self { goal }
    }
}

#[async_trait]
impl Tool for UpdateGoalTool {
    fn name(&self) -> &str {
        "update_goal"
    }

    fn description(&self) -> &str {
        r#"更新当前 Goal 状态。仅允许 status=complete 或 blocked。
complete：仅当目标已用证据证明全部达成。
blocked：仅当同一阻塞连续多轮无法进展、必须用户介入。
不可用本工具 pause/resume（由用户 /goal pause|resume 控制）。"#
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "enum": ["complete", "blocked"]
                },
                "reason": {
                    "type": "string",
                    "description": "blocked 时必填原因；complete 时可简述验收依据"
                }
            },
            "required": ["status"],
            "additionalProperties": false
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let status_s = args
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let reason = args
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let status = match status_s {
            "complete" => GoalStatus::Complete,
            "blocked" => GoalStatus::Blocked,
            _ => {
                return Err(ToolError::Message(
                    "update_goal 仅允许 status=complete 或 blocked".into(),
                ));
            }
        };
        if status == GoalStatus::Blocked && reason.is_empty() {
            return Err(ToolError::Message(
                "status=blocked 时必须提供 reason".into(),
            ));
        }

        let mut g = self
            .goal
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let Some(goal) = g.as_mut() else {
            return Err(ToolError::Message("当前会话没有 Goal".into()));
        };
        if goal.status.is_terminal() {
            return Err(ToolError::Message(format!(
                "Goal 已结束（{}），无法再 update",
                goal.status.as_str()
            )));
        }
        goal.status = status;
        goal.block_reason = if status == GoalStatus::Blocked {
            reason
        } else {
            String::new()
        };
        let summary = format!("Goal → {}", goal.status.as_str());
        Ok(ToolResult {
            data: json!({
                "goal": {
                    "objective": goal.objective,
                    "status": goal.status.as_str(),
                    "body_chapter_limit": goal.body_chapter_limit,
                    "body_chapter_limit_label": goal.body_chapter_limit_label(),
                    "block_reason": goal.block_reason,
                }
            }),
            summary,
        })
    }
}
