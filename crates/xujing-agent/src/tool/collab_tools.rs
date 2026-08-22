//! Main 协作委派工具：spawn_agent / wait_agent / list_agents。
//! invoke 一律报错，须由 Tool Loop 经编排层回调处理（对齐 request_user_input）。

use super::{Tool, ToolError, ToolKind, ToolResult};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use xujing_core::{
    is_collab_spawn_agent, normalize_task_name, ForkTurns, COLLAB_DEFAULT_WAIT_TIMEOUT_MS,
    COLLAB_MAX_WAIT_TIMEOUT_MS, COLLAB_MIN_WAIT_TIMEOUT_MS, COLLAB_SPAWN_AGENTS,
};

pub const SPAWN_AGENT_TOOL_NAME: &str = "spawn_agent";
pub const WAIT_AGENT_TOOL_NAME: &str = "wait_agent";
pub const LIST_AGENTS_TOOL_NAME: &str = "list_agents";

pub fn is_collab_tool_name(name: &str) -> bool {
    matches!(
        name,
        SPAWN_AGENT_TOOL_NAME | WAIT_AGENT_TOOL_NAME | LIST_AGENTS_TOOL_NAME
    )
}

/// Tool Loop → 编排层的协作调用。
#[derive(Debug, Clone)]
pub enum CollabToolCall {
    Spawn(SpawnAgentArgs),
    Wait { timeout_ms: u64 },
    List { path_prefix: Option<String> },
}

/// 编排层回灌给模型的结果文本（已格式化，可直接作 tool message content）。
#[derive(Debug, Clone)]
pub struct CollabToolResult {
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpawnAgentArgs {
    /// 域 agent id。
    pub agent: String,
    /// 任务指令。
    pub task: String,
    /// 任务名；空则由编排层根据 agent+章号生成。
    #[serde(default)]
    pub task_name: Option<String>,
    #[serde(default)]
    pub chapter_no: Option<i64>,
    /// none | all | 正整数；默认 none。
    #[serde(default = "default_fork_turns")]
    pub fork_turns: String,
}

fn default_fork_turns() -> String {
    "none".into()
}

impl SpawnAgentArgs {
    pub fn validate(&self) -> Result<(), String> {
        let agent = self.agent.trim();
        if agent.is_empty() {
            return Err("agent 不能为空".into());
        }
        if !is_collab_spawn_agent(agent) {
            return Err(format!(
                "agent `{agent}` 不在委派白名单；可选：{}",
                COLLAB_SPAWN_AGENTS.join(", ")
            ));
        }
        if self.task.trim().is_empty() {
            return Err("task/message 不能为空".into());
        }
        ForkTurns::parse(&self.fork_turns)?;
        if let Some(n) = self.chapter_no {
            if n < 1 {
                return Err("chapter_no 须 ≥ 1".into());
            }
        }
        Ok(())
    }

    pub fn resolved_task_name(&self) -> String {
        if let Some(n) = self
            .task_name
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return normalize_task_name(n);
        }
        let base = match self.chapter_no {
            Some(c) => format!("{}_{c}", self.agent.trim()),
            None => self.agent.trim().to_string(),
        };
        normalize_task_name(&base)
    }
}

pub fn parse_spawn_agent_args(args: &Value) -> Result<SpawnAgentArgs, String> {
    // 兼容 message 与 task 二选一（勿同时 alias+手动映射，会 duplicate field）
    let mut v = args.clone();
    if let Some(obj) = v.as_object_mut() {
        if !obj.contains_key("task") {
            if let Some(m) = obj.remove("message") {
                obj.insert("task".into(), m);
            }
        } else {
            obj.remove("message");
        }
    }
    let parsed: SpawnAgentArgs =
        serde_json::from_value(v).map_err(|e| format!("spawn_agent 参数无效：{e}"))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_wait_agent_args(args: &Value) -> Result<u64, String> {
    #[derive(Deserialize)]
    struct W {
        timeout_ms: Option<u64>,
    }
    let w: W =
        serde_json::from_value(args.clone()).map_err(|e| format!("wait_agent 参数无效：{e}"))?;
    if let Some(ms) = w.timeout_ms {
        if ms < COLLAB_MIN_WAIT_TIMEOUT_MS {
            return Err(format!("timeout_ms 须 ≥ {COLLAB_MIN_WAIT_TIMEOUT_MS}"));
        }
        if ms > COLLAB_MAX_WAIT_TIMEOUT_MS {
            return Err(format!("timeout_ms 须 ≤ {COLLAB_MAX_WAIT_TIMEOUT_MS}"));
        }
        return Ok(ms);
    }
    Ok(COLLAB_DEFAULT_WAIT_TIMEOUT_MS)
}

pub fn parse_list_agents_args(args: &Value) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct L {
        path_prefix: Option<String>,
    }
    let l: L =
        serde_json::from_value(args.clone()).map_err(|e| format!("list_agents 参数无效：{e}"))?;
    Ok(l.path_prefix
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

pub fn parse_collab_tool_call(name: &str, args: &Value) -> Result<CollabToolCall, String> {
    match name {
        SPAWN_AGENT_TOOL_NAME => Ok(CollabToolCall::Spawn(parse_spawn_agent_args(args)?)),
        WAIT_AGENT_TOOL_NAME => Ok(CollabToolCall::Wait {
            timeout_ms: parse_wait_agent_args(args)?,
        }),
        LIST_AGENTS_TOOL_NAME => Ok(CollabToolCall::List {
            path_prefix: parse_list_agents_args(args)?,
        }),
        other => Err(format!("未知协作工具：{other}")),
    }
}

// --- Tool 注册（schema 暴露给 LLM） ---

pub struct SpawnAgentTool;

#[async_trait]
impl Tool for SpawnAgentTool {
    fn name(&self) -> &str {
        SPAWN_AGENT_TOOL_NAME
    }

    fn description(&self) -> &str {
        "异步派发域 Agent 处理具体创作任务。立即返回 task_name，不阻塞。\
用 wait_agent 等待结果；可用 list_agents 查看进度。\
agent 可选：worldbuild/outline/body/drive/character/shuangdian/polish/maintain/editor。\
默认写章用 body（协作单轮直接出正文+拟写入块）；drive 的写章闭环需 Goal 多轮编排，单轮 spawn 不落库。\
fork_turns 默认 none（隔离）；需要上文时用 all 或正整数。"
    }

    fn schema(&self) -> Value {
        let agents: Vec<Value> = COLLAB_SPAWN_AGENTS
            .iter()
            .map(|a| Value::String((*a).into()))
            .collect();
        json!({
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "enum": agents,
                    "description": "域 Agent id"
                },
                "task": {
                    "type": "string",
                    "description": "给该域助手的完整任务指令：写清目标（含章号）、方向、硬约束（专名/数值/因果/伏笔须原值）、交付与写库要求。由你根据用户要求自行组织，勿只写标题或只抄用户原话。"
                },
                "message": {
                    "type": "string",
                    "description": "task 的别名"
                },
                "task_name": {
                    "type": "string",
                    "description": "任务名（小写字母/数字/下划线）；省略则自动生成"
                },
                "chapter_no": {
                    "type": "integer",
                    "description": "写章/审章时的章号（可选）"
                },
                "fork_turns": {
                    "type": "string",
                    "description": "上下文继承：none（默认隔离）| all | 正整数（最近 N 轮）"
                }
            },
            "required": ["agent"],
            "additionalProperties": false
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Dispatch
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        Err(ToolError::Message(
            "spawn_agent 须由 Tool Loop 编排层处理，不能直接 invoke".into(),
        ))
    }
}

pub struct WaitAgentTool;

#[async_trait]
impl Tool for WaitAgentTool {
    fn name(&self) -> &str {
        WAIT_AGENT_TOOL_NAME
    }

    fn description(&self) -> &str {
        "等待协作子任务有更新（完成/失败/中断）或超时。\
不返回全文，只返回摘要。timeout_ms 默认 120000（1s..600s）。\
仅当下一步依赖子任务结果时再调用；勿忙等。"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "timeout_ms": {
                    "type": "integer",
                    "description": format!(
                        "超时毫秒，默认 {COLLAB_DEFAULT_WAIT_TIMEOUT_MS}，\
        min {COLLAB_MIN_WAIT_TIMEOUT_MS}，max {COLLAB_MAX_WAIT_TIMEOUT_MS}"
                    )
                }
            },
            "additionalProperties": false
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Dispatch
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        Err(ToolError::Message(
            "wait_agent 须由 Tool Loop 编排层处理，不能直接 invoke".into(),
        ))
    }
}

pub struct ListAgentsTool;

#[async_trait]
impl Tool for ListAgentsTool {
    fn name(&self) -> &str {
        LIST_AGENTS_TOOL_NAME
    }

    fn description(&self) -> &str {
        "列出当前会话协作子任务（状态、摘要、是否有待入库）。可选 path_prefix 过滤 task_name 前缀。"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path_prefix": {
                    "type": "string",
                    "description": "task_name 前缀过滤（可选）"
                }
            },
            "additionalProperties": false
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Dispatch
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        Err(ToolError::Message(
            "list_agents 须由 Tool Loop 编排层处理，不能直接 invoke".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_spawn_ok() {
        let a = parse_spawn_agent_args(&json!({
            "agent": "drive",
            "task": "写第3章",
            "chapter_no": 3,
            "fork_turns": "none"
        }))
        .unwrap();
        assert_eq!(a.agent, "drive");
        assert_eq!(a.resolved_task_name(), "drive_3");
    }

    #[test]
    fn parse_spawn_message_alias() {
        let a = parse_spawn_agent_args(&json!({
            "agent": "outline",
            "message": "梳理前三章"
        }))
        .unwrap();
        assert_eq!(a.task, "梳理前三章");
    }

    #[test]
    fn parse_spawn_rejects_main() {
        let e = parse_spawn_agent_args(&json!({
            "agent": "main",
            "task": "x"
        }))
        .unwrap_err();
        assert!(e.contains("白名单"));
    }

    #[test]
    fn parse_wait_clamp_errors() {
        assert!(parse_wait_agent_args(&json!({"timeout_ms": 10})).is_err());
        assert_eq!(
            parse_wait_agent_args(&json!({})).unwrap(),
            COLLAB_DEFAULT_WAIT_TIMEOUT_MS
        );
    }
}
