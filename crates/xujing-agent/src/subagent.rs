//! Subagent：设定检索（lore_lookup）。

use async_trait::async_trait;
use rusqlite::Connection;
use std::sync::{Arc, Mutex};
use xujing_db::ProjectRepo;
use xujing_llm::{ChatMessage, LlmProvider, LlmRequest};

#[async_trait]
pub trait Subagent: Send + Sync {
    fn id(&self) -> &str;
    fn title(&self) -> &str;

    /// 处理用户问题；禁止写库。
    async fn handle(
        &self,
        question: &str,
        provider: Arc<dyn LlmProvider>,
        model: &str,
    ) -> Result<String, String>;
}

pub struct LoreLookupAgent {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
}

impl LoreLookupAgent {
    pub fn new(conn: Arc<Mutex<Connection>>, project_id: impl Into<String>) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
        }
    }

    fn lore_context(&self) -> Result<String, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let repo = ProjectRepo::new(&conn);
        let scenes = repo
            .list_scenes(&self.project_id)
            .map_err(|e| e.to_string())?;
        let chars = repo
            .list_characters_with_state(&self.project_id)
            .map_err(|e| e.to_string())?;
        let lore = repo
            .list_lore_entries(&self.project_id, None, 32)
            .map_err(|e| e.to_string())?;
        let mut buf = String::from("== 场景 ==\n");
        for s in &scenes {
            buf.push_str(&format!("- {}：{}\n", s.name, s.description));
        }
        buf.push_str("== 角色 ==\n");
        for c in &chars {
            buf.push_str(&format!(
                "- {}（{}）：{}\n",
                c.character.name, c.character.role, c.current_state
            ));
        }
        buf.push_str("== 设定条目 ==\n");
        if lore.is_empty() {
            buf.push_str("（无）\n");
        } else {
            for e in &lore {
                buf.push_str(&format!(
                    "- [{}] {}：{}\n",
                    e.entry_type, e.title, e.content
                ));
            }
        }
        Ok(buf)
    }
}

#[async_trait]
impl Subagent for LoreLookupAgent {
    fn id(&self) -> &str {
        "lore"
    }

    fn title(&self) -> &str {
        "设定检索"
    }

    async fn handle(
        &self,
        question: &str,
        provider: Arc<dyn LlmProvider>,
        model: &str,
    ) -> Result<String, String> {
        let lore = self.lore_context()?;
        let request = LlmRequest {
            messages: vec![
                ChatMessage::system(format!(
                    "你是虚静设定检索助手。只根据给定世界设定回答，不要编造未列出的事实。\n{lore}"
                )),
                ChatMessage::user(question.to_string()),
            ],
            model: model.to_string(),
            stream: false,
            tools: None,
            temperature: None,
            extra_body: None,
        };
        let answer = provider
            .complete(&request)
            .await
            .map_err(|e| e.to_string())?
            .content;
        Ok(answer)
    }
}

use std::collections::HashMap;

#[derive(Default)]
pub struct SubagentRegistry {
    agents: HashMap<String, Arc<dyn Subagent>>,
}

impl SubagentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, agent: Arc<dyn Subagent>) {
        self.agents.insert(agent.id().to_string(), agent);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Subagent>> {
        self.agents.get(id).cloned()
    }

    pub fn list(&self) -> Vec<(String, String)> {
        let mut v: Vec<_> = self
            .agents
            .values()
            .map(|a| (a.id().to_string(), a.title().to_string()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use xujing_db::{open_db, ProjectRepo};
    use xujing_llm::StubProvider;

    #[tokio::test]
    async fn lore_lookup_answers() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("w.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "酒馆", "热闹").unwrap();
        repo.insert_character(&p.id, "艾伦", "主角", "").unwrap();
        drop(repo);
        let agent = LoreLookupAgent::new(Arc::new(Mutex::new(conn)), p.id);
        let ans = agent
            .handle("有哪些角色？", Arc::new(StubProvider::new()), "stub")
            .await
            .unwrap();
        assert!(!ans.is_empty());
    }
}
