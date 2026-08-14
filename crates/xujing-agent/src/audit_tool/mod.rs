//! 独立审计 Tool：嵌套 LLM 返回【审计】报告（body / outline / worldbuild）。

use crate::parse_chapter_nos_from_text;
use crate::shared_llm::SharedLlmHandle;
use crate::tool::{Tool, ToolError, ToolKind, ToolResult};
use crate::ui_progress::UiProgressBridge;
use async_trait::async_trait;
use futures::StreamExt;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use xujing_db::ProjectRepo;
use xujing_llm::{is_benign_stream_eof_msg, ChatMessage, LlmRequest, LlmStreamEvent};

mod common;
pub use common::*;
mod body;
pub use body::*;
mod drive_beats;
pub use drive_beats::*;
mod drive_shot;
pub use drive_shot::*;
mod outline;
pub use outline::*;
mod worldbuild;
pub use worldbuild::*;
mod maintain;
pub use maintain::*;
mod editor_parse;
pub use editor_parse::*;
mod editor;
pub use editor::*;
#[cfg(test)]
mod tests {
    use super::*;
    use xujing_db::{open_db, WritingState};
    use xujing_llm::StubProvider;

    #[test]
    fn parse_fix_routes_extracts_agents() {
        let report = r#"【审计】
总评黄灯
【修复路由】
1. character — 林玄底线冲突 — 证据：第12章
2. outline — 连续无爽点 — 证据：第18–22章
3. unknown — 应忽略 — x
（本轮无必修项）
【修复路由结束】
"#;
        let routes = parse_fix_routes(report);
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].agent, "character");
        assert!(routes[0].issue.contains("林玄"));
        assert_eq!(routes[1].agent, "outline");
    }

    #[test]
    fn parse_commit_advice_pass_and_fail() {
        let ok = parse_commit_advice(
            "【入库建议】\n通过 — 人物底线已对齐，可入库\n【入库建议结束】",
        );
        assert_eq!(
            ok,
            Some((true, "人物底线已对齐，可入库".into()))
        );
        let bad = parse_commit_advice(
            "前言\n【入库建议】\n不通过 — 仍缺第12章证据\n【入库建议结束】\n后记",
        );
        assert_eq!(
            bad,
            Some((false, "仍缺第12章证据".into()))
        );
        assert!(parse_commit_advice("无标记").is_none());
    }

    #[test]
    fn extract_fix_draft_prefers_markers() {
        let t = "说明\n【修改草案】\n改人物卡字段X\n【修改草案结束】\n其它";
        assert_eq!(extract_fix_draft(t, 4000), "改人物卡字段X");
        let plain = "只有全文草案内容";
        assert_eq!(extract_fix_draft(plain, 4000), plain);
    }

    #[test]
    fn normalize_wraps_when_missing_markers() {
        let s = normalize_audit_report("总评：黄灯\n- 章纲兑现：绿");
        assert!(s.starts_with("【审计】"));
        assert!(s.contains("【审计结束】"));
        assert!(s.contains("黄灯"));
    }

    #[test]
    fn normalize_keeps_existing_markers() {
        let raw = "【审计】\n绿\n【审计结束】";
        assert_eq!(normalize_audit_report(raw), raw);
    }

    #[tokio::test]
    async fn nested_audit_stub_returns_wrapped_report() {
        let llm = SharedLlmHandle::new(Arc::new(StubProvider::new()), "stub-model");
        let report = run_nested_audit(&llm, "你是审计器，只输出报告。", "请审计")
            .await
            .unwrap();
        assert!(report.contains("【审计】"));
        assert!(report.contains("【审计结束】"));
    }

    #[tokio::test]
    async fn nested_audit_stream_emits_progress() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        UiProgressBridge::global().attach(tx);
        let llm = SharedLlmHandle::new(Arc::new(StubProvider::new()), "stub-model");
        let report = run_nested_audit_labeled(
            &llm,
            "你是审计器，只输出报告。",
            "请审计",
            "审计 · test",
        )
        .await
        .unwrap();
        UiProgressBridge::global().clear();
        assert!(report.contains("【审计】"));
        let mut saw_thinking = false;
        let mut saw_delta = false;
        while let Ok(p) = rx.try_recv() {
            match p {
                xujing_craft::ExtractProgress::Thinking { stage } => {
                    assert!(stage.contains("审计"));
                    saw_thinking = true;
                }
                xujing_craft::ExtractProgress::ReasoningDelta { stage, text } => {
                    assert!(stage.contains("审计"));
                    assert!(!text.is_empty());
                    saw_thinking = true;
                }
                xujing_craft::ExtractProgress::LlmDelta { stage, text } => {
                    assert!(stage.contains("审计"));
                    assert!(!text.is_empty());
                    saw_delta = true;
                }
                _ => {}
            }
        }
        assert!(saw_thinking || saw_delta, "应至少有 Thinking/ReasoningDelta 或 LlmDelta");
    }

    #[test]
    fn resolve_chapter_prefers_latest_written_when_pointer_advanced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = "doc-audit-1";
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        for no in [1i64, 2] {
            conn.execute(
                "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
                 VALUES (?1,?2,?3,?4,'事件','planned')",
                rusqlite::params![format!("oc-{no}"), doc_id, no, format!("章标题{no}")],
            )
            .unwrap();
        }
        let body1 = "甲".repeat(100);
        conn.execute(
            "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
             VALUES ('ch1',?1,?2,'oc-1',1,'开篇',?3,100,'accepted',1)",
            rusqlite::params![p.id, doc_id, body1],
        )
        .unwrap();
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.into()),
            current_chapter_no: 2,
            current_outline_chapter_id: None,
            progress_json: "{}".into(),
        })
        .unwrap();

        let n = resolve_body_audit_chapter_no(&repo, &p.id, None, "").unwrap();
        assert_eq!(n, 1, "无草稿且指针在2、仅有第1章正文时，应重审第1章");

        let ctx = repo.render_chapter_block_by_no(&p.id, n).unwrap();
        assert!(
            ctx.contains("章标题1"),
            "章纲须为第1章标题，got: {ctx}"
        );
        assert!(
            !ctx.contains("章标题2"),
            "不得注入第2章章纲，got: {ctx}"
        );

        assert_eq!(
            resolve_body_audit_chapter_no(&repo, &p.id, Some(1), "").unwrap(),
            1
        );

        // 有第2章草稿（未入库）时应跟写作指针 → 2
        let draft2 = format!("【正文】\ntitle: 次章\n---\n{}\n【正文结束】", "丙".repeat(80));
        let n2 = resolve_body_audit_chapter_no(&repo, &p.id, None, &draft2).unwrap();
        assert_eq!(n2, 2, "有草稿未入库时应审写作指针章");
    }

    #[test]
    fn resolve_chapter_matches_body_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = "doc-audit-2";
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES ('oc-a',?1,1,'开篇','事件','planned')",
            rusqlite::params![doc_id],
        )
        .unwrap();
        let body1 = format!("{}专属正文标记", "乙".repeat(80));
        conn.execute(
            "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
             VALUES ('ch-a',?1,?2,'oc-a',1,'开篇',?3,100,'accepted',1)",
            rusqlite::params![p.id, doc_id, body1],
        )
        .unwrap();
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.into()),
            current_chapter_no: 9,
            current_outline_chapter_id: None,
            progress_json: "{}".into(),
        })
        .unwrap();
        let n = resolve_body_audit_chapter_no(&repo, &p.id, None, &body1).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn enrich_body_audit_fills_from_messages_markers() {
        let body = format!("【正文】\ntitle: 测\n---\n{}\n【正文结束】", "丁".repeat(60));
        let messages = vec![
            ChatMessage::user("写第2章"),
            ChatMessage::assistant(body.clone()),
        ];
        let enriched = enrich_body_audit_args(serde_json::json!({}), "", &messages);
        let text = enriched.get("chapter_text").and_then(|v| v.as_str()).unwrap();
        assert!(text.contains("丁"), "应注入会话【正文】");
        assert!(!text.contains("【正文结束】") || text.contains("丁"));

        let already = enrich_body_audit_args(
            serde_json::json!({ "chapter_text": "已有草稿".to_string() + &"甲".repeat(50) }),
            &body,
            &messages,
        );
        assert!(
            already
                .get("chapter_text")
                .and_then(|v| v.as_str())
                .unwrap()
                .starts_with("已有草稿"),
            "已有 chapter_text 不得覆盖"
        );

        let from_round = enrich_body_audit_args(serde_json::json!({}), &body, &[]);
        assert!(
            from_round
                .get("chapter_text")
                .and_then(|v| v.as_str())
                .unwrap()
                .contains("丁"),
            "应优先本轮旁白"
        );
    }

    #[test]
    fn worldbuild_audit_context_keeps_long_lore_and_l1_tags() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wb-audit.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("审计上下文", dir.path().to_str().unwrap())
            .unwrap();

        let power_body = format!(
            "双轴力量体系：感知五层见象寻迹知构见理通根；操纵五层蕴体外放成术精微创生。{}",
            "层级细则与理蚀代价。".repeat(40)
        );
        repo.upsert_lore_entry(&p.id, "power_system", "理与灵能", &power_body, "{}")
            .unwrap();
        repo.upsert_lore_entry(
            &p.id,
            "premise",
            "主旨",
            &format!("类型迪化流喜剧。{}", "卖点金手指与主旨公式。".repeat(30)),
            "{}",
        )
        .unwrap();

        conn.execute(
            "INSERT INTO characters (
                id, project_id, name, role, description, role_type,
                tag_identity, tag_personality, tag_ability, primary_drive, appearance
             ) VALUES (
                'c1', ?1, '周宁', '主角', '普通店老板', 'protagonist',
                '穿越者', '摸鱼', '不自知满级', '混日子', '长相普通'
             )",
            rusqlite::params![p.id],
        )
        .unwrap();

        // 旧 bug：max_bytes=60 会把力量体系截成碎片；新默认须保留关键词
        let tiny = build_worldbuild_audit_context(&repo, &p.id, 60, 16000);
        assert!(
            !tiny.contains("通根") || tiny.chars().count() < 200,
            "60 字节摘要应明显偏短或截断"
        );

        let ctx = build_worldbuild_audit_context(
            &repo,
            &p.id,
            WORLDBUILD_AUDIT_LORE_MAX_BYTES,
            WORLDBUILD_AUDIT_TOTAL_MAX_CHARS,
        );
        assert!(
            ctx.contains("通根") && ctx.contains("创生"),
            "力量体系正文不得被 60 字节级截断，got len={} head={}",
            ctx.chars().count(),
            trunc(&ctx, 120)
        );
        assert!(
            ctx.contains("周宁") && ctx.contains("摸鱼") && ctx.contains("混日子"),
            "角色须含 L1 标签/驱动力，got: {}",
            trunc(&ctx, 400)
        );
        assert!(
            ctx.chars().count() > 200,
            "完整上下文应明显长于旧 60 字节摘要"
        );
    }
}
