//! 模型对照台 body 模式：委托通用 agent_compare。

use crate::agent_compare::{build_agent_compare_prompt, AgentCompareError, AgentComparePrompt};
use rusqlite::Connection;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub use crate::agent_compare::load_project_instructions;

pub type BodyCompareError = AgentCompareError;

#[derive(Debug, Clone)]
pub struct BodyComparePrompt {
    pub system: String,
    pub user: String,
    pub chapter_no: u32,
}

/// 组装 body 等价 system + 对照 user（不写 writing_state、不跑 Agent）。
pub async fn build_body_compare_prompt(
    conn: Arc<Mutex<Connection>>,
    project_root: &Path,
    project_id: &str,
    chapter_no: u32,
    extra_user: Option<&str>,
) -> Result<BodyComparePrompt, BodyCompareError> {
    let built: AgentComparePrompt = build_agent_compare_prompt(
        conn,
        project_root,
        project_id,
        "body",
        Some(chapter_no),
        extra_user,
        false,
    )
    .await?;
    Ok(BodyComparePrompt {
        system: built.system,
        user: built.user,
        chapter_no: built.chapter_no.unwrap_or(chapter_no),
    })
}
