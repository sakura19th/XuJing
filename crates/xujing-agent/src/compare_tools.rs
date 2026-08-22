//! 对照台只读 tool：`db_query` + 全局技法 list/get。不写库、不审计、不协作。

use crate::narrative::{ensure_tools_guidance, tools_guidance_for_names};
use crate::tool::{
    CollabToolResult, DbQueryTool, GlobalCraftsGetTool, GlobalCraftsListTool, ToolRegistry,
};
use crate::tool_loop::run_tool_loop;
use async_trait::async_trait;
use rusqlite::Connection;
use std::sync::{Arc, Mutex};
use xujing_llm::{ChatMessage, CompareCandidateEngine, CompareEvent, CompareGenerateCtx};

/// 对照台开放的只读工具（顺序稳定，供 prompt / specs_for）。
pub const COMPARE_VIEW_TOOLS: &[&str] = &["db_query", "global_crafts_list", "global_crafts_get"];

pub fn compare_view_tool_names() -> Vec<String> {
    COMPARE_VIEW_TOOLS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

pub fn build_compare_view_registry(
    conn: Arc<Mutex<Connection>>,
    project_id: impl Into<String>,
    agent_id: impl Into<String>,
    get_tool: Arc<GlobalCraftsGetTool>,
) -> ToolRegistry {
    let project_id = project_id.into();
    let agent_id = Arc::new(Mutex::new(agent_id.into()));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(DbQueryTool::new(
        conn.clone(),
        project_id.clone(),
        agent_id,
    )));
    tools.register(Arc::new(GlobalCraftsListTool::new(conn, project_id)));
    tools.register(get_tool);
    tools
}

/// 自由模式勾选开启时：把与 Agent 相同的三项 tool 指引追加进 system。
pub fn with_compare_view_tools_guidance(system: String) -> String {
    let g = tools_guidance_for_names(&compare_view_tool_names());
    let mut out = ensure_tools_guidance(system, &g);
    if !out.contains("模型对照模式") {
        out.push_str(
            "\n\n【模型对照模式】**必须用**只读 tool calling：db_query / global_crafts_list / global_crafts_get。\
信息不足先查再写。不拟写入、不审计、勿调其它工具。查完后直接输出可读结果。",
        );
    }
    out
}

pub struct AgentCompareEngine {
    registry: Arc<ToolRegistry>,
    specs: Vec<xujing_llm::ToolSpec>,
    max_rounds: u32,
}

impl AgentCompareEngine {
    pub fn new(registry: ToolRegistry, max_rounds: u32) -> Self {
        let names = compare_view_tool_names();
        let specs = registry.specs_for(&names);
        Self {
            registry: Arc::new(registry),
            specs,
            max_rounds: max_rounds.clamp(1, 32),
        }
    }
}

/// Web 对照 create 调用：每 run 一个引擎，多路生成共享技法卡缓存。
pub fn compare_view_engine(
    conn: Arc<Mutex<Connection>>,
    project_id: impl Into<String>,
    agent_id: impl Into<String>,
    max_rounds: u32,
) -> Arc<dyn CompareCandidateEngine> {
    let get_tool = Arc::new(GlobalCraftsGetTool::new());
    let registry = build_compare_view_registry(conn, project_id, agent_id, get_tool);
    Arc::new(AgentCompareEngine::new(registry, max_rounds))
}

#[async_trait]
impl CompareCandidateEngine for AgentCompareEngine {
    async fn generate(&self, ctx: CompareGenerateCtx) -> Result<String, String> {
        let messages = vec![
            ChatMessage::system(ctx.system),
            ChatMessage::user(ctx.prompt),
        ];
        let index = ctx.index;
        let events_delta = ctx.events.clone();
        let events_tool = ctx.events;
        let result = run_tool_loop(
            ctx.generator.provider.clone(),
            &ctx.generator.model,
            messages,
            self.specs.clone(),
            self.registry.as_ref(),
            self.max_rounds,
            None,
            ctx.generator.temperature,
            ctx.generator.extra_body.clone(),
            |s| {
                let _ = events_delta.send(CompareEvent::CandidateDelta {
                    index,
                    text: s.to_string(),
                });
            },
            |_| {},
            |s| {
                if s.trim().is_empty() {
                    return;
                }
                let _ = events_tool.send(CompareEvent::CandidateTool {
                    index,
                    summary: s.to_string(),
                });
            },
            |_| async { None },
            |_| async {
                CollabToolResult {
                    summary: "对照台不可用协作委派".into(),
                }
            },
            false,
        )
        .await?;
        if result.cancelled {
            return Err("已取消".into());
        }
        if result.narrative.trim().is_empty() {
            return Err("模型返回空正文".into());
        }
        Ok(result.narrative)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_db::migrate;

    #[test]
    fn view_registry_specs_are_exactly_three() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let conn = Arc::new(Mutex::new(conn));
        let get = Arc::new(GlobalCraftsGetTool::new());
        let reg = build_compare_view_registry(conn, "p", "body", get);
        let mut names: Vec<_> = reg
            .specs_for(&compare_view_tool_names())
            .into_iter()
            .map(|s| s.function.name)
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "db_query".to_string(),
                "global_crafts_get".to_string(),
                "global_crafts_list".to_string()
            ]
        );
        let extra = reg.specs_for(&["db_query".into(), "db_write".into(), "body_audit".into()]);
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].function.name, "db_query");
    }

    #[test]
    fn free_system_appends_tools_guidance() {
        let out = with_compare_view_tools_guidance("你是写作者。".into());
        assert!(out.contains("db_query"));
        assert!(out.contains("global_crafts_list"));
        assert!(out.contains("模型对照模式"));
        assert!(!out.contains("body_audit"));
    }
}
