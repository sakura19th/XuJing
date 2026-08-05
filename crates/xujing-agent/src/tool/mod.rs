use async_trait::async_trait;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use xujing_core::DbSandbox;
use xujing_db::ProjectRepo;
use xujing_llm::ToolSpec;

use crate::parse_chapter_nos_from_text;
mod core;
pub use core::*;
mod util;
use util::*;
mod db_query;
pub use db_query::*;
mod db_write;
pub use db_write::*;
mod craft_lookup;
pub use craft_lookup::*;
mod global_crafts;
pub use global_crafts::*;
mod progress;
pub use progress::*;
mod polish_chapter;
pub use polish_chapter::*;
mod stubs;
pub use stubs::*;
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use xujing_db::{open_db, ProjectRepo};

    #[test]
    fn global_crafts_list_parse_args_ignores_summary() {
        // summary 仅作 LLM 意图备注，绝不当搜索词：只传 summary 时 q 必须为 None
        let (domain, q, limit) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "summary": "列出全局段落效果技法目录"
        }));
        assert_eq!(domain, xujing_db::DOMAIN_PARAGRAPH_EFFECT);
        assert_eq!(q, None);
        assert_eq!(limit, 80);

        // 同时带 q 与 summary 时，以 q 为准
        let (_, q, _) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "domain": "paragraph_effect",
            "q": "开篇",
            "summary": "搜索开篇技法"
        }));
        assert_eq!(q.as_deref(), Some("开篇"));

        // 显式 limit 生效
        let (_, _, limit) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "limit": 100
        }));
        assert_eq!(limit, 100);
    }

    #[tokio::test]
    async fn tool_registry_smoke() {
        let mut r = ToolRegistry::new();
        r.register(Arc::new(StubDbQuery));
        let t = r.get("db_query").unwrap();
        let res = t
            .invoke(serde_json::json!({"summary": "查询在场角色"}))
            .await
            .unwrap();
        assert!(res.summary.contains("db_query"));
        assert!(!res.summary.contains("SELECT"));
    }

    #[tokio::test]
    async fn db_write_forbidden_in_readonly() {
        let sandbox = Arc::new(Mutex::new(DbSandbox::ReadOnly));
        let tool = DbWriteTool::new(sandbox);
        let err = tool
            .invoke(serde_json::json!({"summary": "试写"}))
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::Forbidden(_)));
    }

    #[tokio::test]
    async fn db_query_reads_real_db() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "酒馆", "热闹").unwrap();
        drop(repo);
        let tool = DbQueryTool::new(
            Arc::new(Mutex::new(conn)),
            p.id,
            Arc::new(Mutex::new("main".into())),
        );
        let res = tool
            .invoke(serde_json::json!({"scope": "scenes", "query": "酒馆"}))
            .await
            .unwrap();
        assert!(res.summary.contains("酒馆"));
        assert!(!res.summary.contains("SELECT"));
    }

    #[tokio::test]
    async fn db_query_scopes_and_specs_for_hides_db_write() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "客栈", "安静").unwrap();
        let pid = p.id.clone();
        drop(repo);

        let mut r = ToolRegistry::new();
        r.register(Arc::new(DbQueryTool::new(
            Arc::new(Mutex::new(conn)),
            pid,
            Arc::new(Mutex::new("main".into())),
        )));
        r.register(Arc::new(DbWriteTool::new(Arc::new(Mutex::new(
            DbSandbox::WorkspaceWrite,
        )))));

        let specs = r.specs_for(&["db_query".into(), "craft_lookup".into()]);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].function.name, "db_query");
        assert!(!specs.iter().any(|s| s.function.name == "db_write"));

        let tool = r.get("db_query").unwrap();
        let scenes = tool
            .invoke(serde_json::json!({"scope": "scenes"}))
            .await
            .unwrap();
        assert!(scenes.summary.contains("客栈"));
        let summary = tool
            .invoke(serde_json::json!({"scope": "summary"}))
            .await
            .unwrap();
        assert!(summary.summary.contains("summary"));
        assert!(summary.summary.contains("客栈"));
    }

    #[tokio::test]
    async fn polish_chapter_get_and_set_current() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("润", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = "doc-polish-1";
        let oc1 = "oc-1";
        let oc2 = "oc-2";
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,1,'开篇','事件1','planned')",
            rusqlite::params![oc1, doc_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,2,'夜雨','事件2','planned')",
            rusqlite::params![oc2, doc_id],
        )
        .unwrap();
        let body1 = "第一章正文".to_string() + &"甲".repeat(80);
        let body2 = "第二章正文".to_string() + &"乙".repeat(80);
        conn.execute(
            "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
             VALUES ('ch1',?1,?2,?3,1,'开篇',?4,100,'accepted',1)",
            rusqlite::params![p.id, doc_id, oc1, body1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
             VALUES ('ch2',?1,?2,?3,2,'夜雨',?4,100,'accepted',1)",
            rusqlite::params![p.id, doc_id, oc2, body2],
        )
        .unwrap();
        repo.upsert_writing_state(&xujing_db::WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.into()),
            current_chapter_no: 1,
            current_outline_chapter_id: Some(oc1.into()),
            progress_json: "{}".into(),
        })
        .unwrap();
        drop(repo);

        let tool = PolishChapterTool::new(Arc::new(Mutex::new(conn)), p.id.clone());
        let get2 = tool
            .invoke(serde_json::json!({"action": "get", "chapter_no": 2}))
            .await
            .unwrap();
        assert!(get2.summary.contains("第2章"));
        assert!(get2.data["body"].as_str().unwrap().contains("第二章正文"));
        assert_eq!(get2.data["pointer_chapter_no"].as_i64(), Some(1));

        let set2 = tool
            .invoke(serde_json::json!({"action": "set_current", "chapter_no": 2}))
            .await
            .unwrap();
        assert!(set2.summary.contains("set_current"));
        assert_eq!(set2.data["current_chapter_no"].as_i64(), Some(2));
        assert!(set2.data["body"].as_str().unwrap().contains("第二章正文"));
        assert_eq!(set2.data["outline_located"].as_bool(), Some(true));
    }
}
