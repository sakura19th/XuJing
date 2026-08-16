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
mod reference_docs;
pub use reference_docs::*;
mod collab_tools;
pub use collab_tools::*;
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
        let (domain, q, limit, tone) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "summary": "列出全局段落效果技法目录"
        }));
        assert_eq!(domain, xujing_db::DOMAIN_PARAGRAPH_EFFECT);
        assert_eq!(q, None);
        assert_eq!(limit, 80);
        assert_eq!(tone, None);

        // 同时带 q 与 summary 时，以 q 为准
        let (_, q, _, _) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "domain": "paragraph_effect",
            "q": "开篇",
            "summary": "搜索开篇技法"
        }));
        assert_eq!(q.as_deref(), Some("开篇"));

        // 显式 limit 生效（上限 200）
        let (_, _, limit, _) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "limit": 200
        }));
        assert_eq!(limit, 200);
        // 超上限被 clamp 回 200
        let (_, _, clamped, _) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "limit": 9999
        }));
        assert_eq!(clamped, 200);

        let (_, _, _, tone) = GlobalCraftsListTool::parse_args(&serde_json::json!({
            "tone": "comedy"
        }));
        assert_eq!(tone.as_deref(), Some("comedy"));
    }

    #[test]
    fn parse_profile_json_skips_empty() {
        use super::global_crafts::parse_profile_json;
        // 空串/空对象/空数组/null/空白字符串 → 无结构化参考
        assert!(parse_profile_json("").is_none());
        assert!(parse_profile_json("   ").is_none());
        assert!(parse_profile_json("{}").is_none());
        assert!(parse_profile_json("[]").is_none());
        assert!(parse_profile_json("null").is_none());
        assert!(parse_profile_json("\"  \"").is_none());
        // 非法 JSON → 无
        assert!(parse_profile_json("not-json").is_none());
        // 非空保留
        let v = parse_profile_json(r#"{"tags":["修仙"]}"#).unwrap();
        assert_eq!(v["tags"][0].as_str(), Some("修仙"));
    }

    #[test]
    fn global_crafts_get_returns_profile_json() {
        use xujing_db::{GcEffectInput, GcVariantInput, PendingGlobalEffectsUpdate};

        let dir = tempdir().unwrap();
        let path = dir.path().join("g.db");
        let conn = xujing_db::open_global_crafts_db_at(&path).unwrap();
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        repo.commit_pending(&PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "蒸汽世界观".into(),
                slug: "steam-world".into(),
                when_to_use: "异能长篇".into(),
                prompt_block: "遵守序列规则".into(),
                domain: xujing_db::DOMAIN_WORLDVIEW.into(),
                profile_json: r#"{"tags":["蒸汽","异能"],"era":"星海纪元","notes":"骨架"}"#.into(),
                variants: vec![GcVariantInput {
                    label: "骨架摘要".into(),
                    structure: "序列升级".into(),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })
        .unwrap();

        let res = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_WORLDVIEW,
            &[],
            &["蒸汽世界观".into()],
            &[],
            None,
        )
        .unwrap();
        let data = res.data;
        assert_eq!(data["count"].as_u64(), Some(1));
        assert!(data["profile_note"].as_str().unwrap().contains("禁止照抄"));
        assert_eq!(data["effects"][0]["profile"]["tags"][0].as_str(), Some("蒸汽"));
        assert_eq!(
            data["effects"][0]["variants"][0]["structure"].as_str(),
            Some("序列升级")
        );
        // summary 须短于 80 字符，保证 format_tool_result 会附带完整 data 注入上下文
        assert!(
            res.summary.chars().count() < 80,
            "summary 须短于 80 字符：{}",
            res.summary
        );
    }

    #[test]
    fn global_crafts_get_omits_empty_profile() {
        use xujing_db::{GcEffectInput, PendingGlobalEffectsUpdate};

        let dir = tempdir().unwrap();
        let path = dir.path().join("g2.db");
        let conn = xujing_db::open_global_crafts_db_at(&path).unwrap();
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        repo.commit_pending(&PendingGlobalEffectsUpdate {
            source_path: "extractor/b.txt".into(),
            source_title: "b".into(),
            effects: vec![GcEffectInput {
                name: "零叙述开篇".into(),
                slug: String::new(),
                when_to_use: "章首把读者丢进对话".into(),
                prompt_block: "前几句全对话".into(),
                domain: xujing_db::DOMAIN_PARAGRAPH_EFFECT.into(),
                profile_json: String::new(),
                variants: vec![],
            }],
            ..Default::default()
        })
        .unwrap();

        let res = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_PARAGRAPH_EFFECT,
            &[],
            &["零叙述开篇".into()],
            &[],
            None,
        )
        .unwrap();
        assert_eq!(res.data["effects"][0].get("profile").is_none(), true);
    }

    #[test]
    fn global_crafts_get_respects_max_slots() {
        use super::global_crafts::GC_GET_MAX_SLOTS;
        use xujing_db::{GcEffectInput, PendingGlobalEffectsUpdate};

        let dir = tempdir().unwrap();
        let path = dir.path().join("g3.db");
        let conn = xujing_db::open_global_crafts_db_at(&path).unwrap();
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        let mut effects = Vec::new();
        let mut names = Vec::new();
        for i in 0..9 {
            let name = format!("世界观骨架{i}");
            names.push(name.clone());
            effects.push(GcEffectInput {
                name: name.clone(),
                slug: format!("wv-{i}"),
                when_to_use: "长篇".into(),
                prompt_block: "约束".into(),
                domain: xujing_db::DOMAIN_WORLDVIEW.into(),
                profile_json: format!(r#"{{"tags":["t{i}"]}}"#),
                variants: vec![],
            });
        }
        repo.commit_pending(&PendingGlobalEffectsUpdate {
            source_path: "extractor/c.txt".into(),
            source_title: "c".into(),
            effects,
            ..Default::default()
        })
        .unwrap();

        let res = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_WORLDVIEW,
            &[],
            &names,
            &[],
            None,
        )
        .unwrap();
        assert_eq!(res.data["count"].as_u64(), Some(GC_GET_MAX_SLOTS as u64));
        assert_eq!(res.data["effects"].as_array().unwrap().len(), GC_GET_MAX_SLOTS);
    }

    #[test]
    fn global_crafts_get_filters_variants_by_label() {
        use xujing_db::{GcEffectInput, GcVariantInput, PendingGlobalEffectsUpdate};

        let dir = tempdir().unwrap();
        let path = dir.path().join("g4.db");
        let conn = xujing_db::open_global_crafts_db_at(&path).unwrap();
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        repo.commit_pending(&PendingGlobalEffectsUpdate {
            source_path: "extractor/d.txt".into(),
            source_title: "d".into(),
            effects: vec![GcEffectInput {
                name: "开场造势".into(),
                slug: "open-push".into(),
                when_to_use: "章首".into(),
                prompt_block: "造势".into(),
                domain: xujing_db::DOMAIN_PARAGRAPH_EFFECT.into(),
                profile_json: String::new(),
                variants: vec![
                    GcVariantInput {
                        label: "冷开场".into(),
                        structure: "[环]→[触]".into(),
                        ..Default::default()
                    },
                    GcVariantInput {
                        label: "热开场".into(),
                        structure: "[冲]→[撞]".into(),
                        ..Default::default()
                    },
                    GcVariantInput {
                        label: "静开场".into(),
                        structure: "[静]→[变]".into(),
                        ..Default::default()
                    },
                ],
            }],
            ..Default::default()
        })
        .unwrap();

        let res = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_PARAGRAPH_EFFECT,
            &[],
            &["开场造势".into()],
            &["冷开场".into(), "静开场".into()],
            None,
        )
        .unwrap();
        let vars = res.data["effects"][0]["variants"].as_array().unwrap();
        assert_eq!(vars.len(), 2);
        let labels: Vec<&str> = vars
            .iter()
            .filter_map(|v| v["label"].as_str())
            .collect();
        assert!(labels.contains(&"冷开场"));
        assert!(labels.contains(&"静开场"));
        assert!(!labels.contains(&"热开场"));
    }

    #[test]
    fn global_crafts_get_session_cache_hits() {
        use std::sync::Mutex;
        use std::collections::HashMap;
        use xujing_db::{GcEffectInput, GcVariantInput, PendingGlobalEffectsUpdate};

        let dir = tempdir().unwrap();
        let path = dir.path().join("g5.db");
        let conn = xujing_db::open_global_crafts_db_at(&path).unwrap();
        let repo = xujing_db::GlobalCraftsRepo::new(&conn);
        repo.commit_pending(&PendingGlobalEffectsUpdate {
            source_path: "extractor/e.txt".into(),
            source_title: "e".into(),
            effects: vec![GcEffectInput {
                name: "缓存卡".into(),
                slug: "cache-card".into(),
                when_to_use: "测".into(),
                prompt_block: "测".into(),
                domain: xujing_db::DOMAIN_PARAGRAPH_EFFECT.into(),
                profile_json: String::new(),
                variants: vec![GcVariantInput {
                    label: "A".into(),
                    structure: "[A]".into(),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })
        .unwrap();

        let cache: Mutex<HashMap<String, Arc<serde_json::Value>>> = Mutex::new(HashMap::new());
        let r1 = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_PARAGRAPH_EFFECT,
            &[],
            &["缓存卡".into()],
            &[],
            Some(&cache),
        )
        .unwrap();
        assert_eq!(r1.data["count"].as_u64(), Some(1));
        assert_eq!(cache.lock().unwrap().len(), 1);

        // 第二次命中缓存；即使 labels 过滤也走缓存后过滤
        let r2 = GlobalCraftsGetTool::run_with(
            &conn,
            xujing_db::DOMAIN_PARAGRAPH_EFFECT,
            &[],
            &["缓存卡".into()],
            &["A".into()],
            Some(&cache),
        )
        .unwrap();
        assert_eq!(r2.data["count"].as_u64(), Some(1));
        assert_eq!(cache.lock().unwrap().len(), 1);
        assert_eq!(
            r2.data["effects"][0]["variants"].as_array().unwrap().len(),
            1
        );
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
    async fn reference_read_list_and_read() {
        let dir = tempdir().unwrap();
        let ref_dir = dir.path().join("reference");
        std::fs::create_dir_all(&ref_dir).unwrap();
        std::fs::write(ref_dir.join("势力.md"), "# 势力\n天渊帝国。")
            .unwrap();
        std::fs::write(ref_dir.join("README.txt"), "说明").unwrap();

        let tool = ReferenceReadTool::new(dir.path().to_path_buf());
        let list = tool
            .invoke(serde_json::json!({"action": "list"}))
            .await
            .unwrap();
        assert!(list.summary.contains("1/1"));
        assert!(list.summary.contains("势力.md"));
        assert!(!list.summary.contains("README"));
        assert!(list.summary.chars().count() < 80, "{}", list.summary);

        let read = tool
            .invoke(serde_json::json!({"action": "read", "file": "势力.md"}))
            .await
            .unwrap();
        assert!(read.summary.contains("reference_read"));
        assert!(read.data["text"].as_str().unwrap().contains("天渊帝国"));

        let err = tool
            .invoke(serde_json::json!({"action": "read", "file": "../style_reference.txt"}))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("..") || err.to_string().contains("不支持"));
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
    async fn db_query_multi_term_or_matches() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(
            &p.id,
            "废弃疗养院",
            "D级新人副本，规则怪谈+密室生存",
        )
        .unwrap();
        repo.insert_character(
            &p.id,
            "唐伟华",
            "反派",
            "玄阶老玩家，专带新人进本",
        )
        .unwrap();
        let pid = p.id.clone();
        drop(repo);
        let tool = DbQueryTool::new(
            Arc::new(Mutex::new(conn)),
            pid,
            Arc::new(Mutex::new("main".into())),
        );
        // 多关键词（空格分隔）任一分词命中即命中，不再整体子串匹配导致无匹配
        let scenes = tool
            .invoke(serde_json::json!({
                "scope": "scenes",
                "query": "废弃疗养院 D级 新人副本 规则"
            }))
            .await
            .unwrap();
        assert!(scenes.summary.contains("废弃疗养院"), "{}", scenes.summary);
        let chars = tool
            .invoke(serde_json::json!({
                "scope": "characters",
                "query": "唐伟华 玄阶 带新人"
            }))
            .await
            .unwrap();
        assert!(chars.summary.contains("唐伟华"), "{}", chars.summary);
        // 无匹配仍保持原提示
        let none = tool
            .invoke(serde_json::json!({
                "scope": "scenes",
                "query": "不存在 的词"
            }))
            .await
            .unwrap();
        assert!(none.summary.contains("无匹配"), "{}", none.summary);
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
