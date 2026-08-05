//! 大纲表 CRUD、写回与全文渲染。

use crate::{DbError, ProjectRepo};
use uuid::Uuid;
use xujing_core::{PendingWriteback, StateChange, WritebackError, WritebackResult};

#[derive(Debug, Clone)]
pub struct OutlineState {
    pub project_id: String,
    pub status: String,
    pub active_doc_id: Option<String>,
    pub progress_json: String,
}

#[derive(Debug, Clone)]
pub struct OutlineDoc {
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub scope_json: String,
    pub route: String,
    pub platform: String,
    pub word_target: String,
    pub user_notes: String,
    pub premise_snapshot: String,
    pub summary: String,
    pub version: i64,
    pub parent_doc_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OutlineMaster {
    pub id: String,
    pub doc_id: String,
    pub one_liner: String,
    pub theme: String,
    pub conflict_primary: String,
    pub conflict_secondary_json: String,
    pub conflict_internal: String,
    pub conflict_interpersonal: String,
    pub conflict_external: String,
    pub ending_type: String,
    pub ending_detail: String,
    /// 已停用写入；列保留兼容。结构请看 `structure_json`。
    pub act1: String,
    pub act2: String,
    pub act3: String,
    pub development_arc: String,
    pub structure_json: String,
    pub hard_rules_excerpt: String,
    pub meta_json: String,
}

#[derive(Debug, Clone)]
pub struct OutlineVolume {
    pub id: String,
    pub doc_id: String,
    pub volume_no: i64,
    pub title: String,
    pub word_target: String,
    pub core_conflict: String,
    pub stage_goal: String,
    pub theme: String,
    pub theme_note: String,
    pub role_in_book: String,
    pub cast_json: String,
    pub development_arc: String,
    pub structure_json: String,
    pub map_change: String,
    pub shuangdian_json: String,
    pub foreshadow_json: String,
    pub faction_ref_ids_json: String,
    pub geo_ref_ids_json: String,
    pub status: String,
    pub meta_json: String,
}

#[derive(Debug, Clone)]
pub struct OutlineChapter {
    pub id: String,
    pub doc_id: String,
    pub volume_id: Option<String>,
    pub chapter_no: i64,
    pub title: String,
    pub core_event: String,
    pub emotion_arc: String,
    pub ending_hook: String,
    pub conflict_type: String,
    pub shuangdian: String,
    pub plot_enrichment: String,
    pub cast_ids_json: String,
    pub lore_ref_ids_json: String,
    pub causal_from_prev: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct OutlineBeat {
    pub id: String,
    pub chapter_id: String,
    pub beat_no: i64,
    pub function: String,
    pub summary: String,
    pub dialogue: String,
    pub description_focus: String,
    pub pace: String,
    pub word_estimate: String,
    pub emotion_beat: String,
    pub foreshadow_action: String,
}

#[derive(Debug, Clone)]
pub struct OutlineRef {
    pub id: String,
    pub doc_id: String,
    pub outline_entity: String,
    pub outline_row_id: String,
    pub source_table: String,
    pub source_id: String,
    pub ref_role: String,
    pub source_hash: String,
    pub conflict_status: String,
    pub note: String,
}

pub(super) const MIN_OUTLINE_BODY: usize = 15;

/// 去掉字符串两端成对引号（模型常把正文包进 `"..."`）。
pub(super) fn strip_outer_quotes(s: &str) -> &str {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() >= 2 {
        let pair = (b[0], b[b.len() - 1]);
        if pair == (b'"', b'"') || pair == (b'\'', b'\'') {
            return &s[1..s.len() - 1];
        }
    }
    s
}

pub(super) fn payload_str<'a>(payload: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = payload.get(*k).and_then(|v| v.as_str()) {
            return Some(strip_outer_quotes(s));
        }
    }
    None
}

/// JSON 字段：字符串原样；对象/数组序列化；缺省用 default。
pub(super) fn payload_json_text(payload: &serde_json::Value, keys: &[&str], default: &str) -> String {
    for k in keys {
        if let Some(v) = payload.get(*k) {
            return if v.is_string() {
                v.as_str().unwrap_or(default).to_string()
            } else {
                v.to_string()
            };
        }
    }
    default.to_string()
}

pub(super) fn looks_like_uuid(s: &str) -> bool {
    Uuid::parse_str(s).is_ok()
}

/// 解析占位卷 id：`volume_1` / `vol_1` / `第1卷` → 卷号。
pub(super) fn parse_volume_placeholder(s: &str) -> Option<i64> {
    let t = s.trim();
    let lower = t.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("volume_")
        .or_else(|| lower.strip_prefix("vol_"))
    {
        return rest.parse().ok();
    }
    if t.starts_with('第') && t.ends_with('卷') {
        let digits: String = t
            .chars()
            .skip(1)
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            return digits.parse().ok();
        }
    }
    None
}

pub(super) fn format_volume_heading(volume_no: i64, title: &str) -> String {
    let t = title.trim();
    let prefix = format!("第{volume_no}卷");
    if t.is_empty() {
        format!("{prefix} 未命名")
    } else if t.contains(&prefix) || (t.starts_with('第') && t.contains('卷')) {
        t.to_string()
    } else {
        format!("{prefix} {t}")
    }
}

pub(super) fn format_chapter_heading(chapter_no: i64, title: &str) -> String {
    let t = title.trim();
    let prefix = format!("第{chapter_no}章");
    if t.is_empty() {
        format!("{prefix} 未命名")
    } else if t.contains(&prefix) || (t.starts_with('第') && t.contains('章')) {
        t.to_string()
    } else {
        format!("{prefix} {t}")
    }
}

pub(super) fn payload_i64(payload: &serde_json::Value, keys: &[&str], default: i64) -> i64 {
    for k in keys {
        if let Some(n) = payload.get(*k).and_then(|v| v.as_i64()) {
            return n;
        }
        if let Some(s) = payload.get(*k).and_then(|v| v.as_str()) {
            if let Ok(n) = s.parse::<i64>() {
                return n;
            }
        }
    }
    default
}

pub(super) fn count_non_ws(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

/// 大纲写回批内依赖顺序：doc → master → volume → chapter → beat → ref → state。
pub(super) fn outline_entity_apply_order(entity: &str) -> u8 {
    match entity.to_ascii_lowercase().as_str() {
        "outline_doc" | "outline_docs" => 0,
        "outline_master" | "outline_masters" => 1,
        "outline_volume" | "outline_volumes" => 2,
        "outline_chapter" | "outline_chapters" => 3,
        "outline_beat" | "outline_beats" => 4,
        "outline_ref" | "outline_refs" => 5,
        "outline_state" | "outline_states" => 6,
        _ => 7,
    }
}

pub(super) fn format_outline_apply_err(entity: &str, action: &str, err: &DbError) -> String {
    let msg = err.to_string();
    if msg.contains("foreign key") {
        format!(
            "跳过失败 {entity}/{action}: {msg}（doc/volume/chapter 引用无效）"
        )
    } else {
        format!("跳过失败 {entity}/{action}: {msg}")
    }
}

mod resolve;
mod crud;
mod drive;
mod render;
mod commit;

pub(super) fn map_outline_doc(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutlineDoc> {
    Ok(OutlineDoc {
        id: row.get(0)?,
        project_id: row.get(1)?,
        kind: row.get(2)?,
        title: row.get(3)?,
        status: row.get(4)?,
        scope_json: row.get(5)?,
        route: row.get(6)?,
        platform: row.get(7)?,
        word_target: row.get(8)?,
        user_notes: row.get(9)?,
        premise_snapshot: row.get(10)?,
        summary: row.get(11)?,
        version: row.get(12)?,
        parent_doc_id: row.get(13)?,
    })
}

pub(super) fn map_volume(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutlineVolume> {
    Ok(OutlineVolume {
        id: row.get(0)?,
        doc_id: row.get(1)?,
        volume_no: row.get(2)?,
        title: row.get(3)?,
        word_target: row.get(4)?,
        core_conflict: row.get(5)?,
        stage_goal: row.get(6)?,
        theme: row.get(7)?,
        theme_note: row.get(8)?,
        role_in_book: row.get(9)?,
        cast_json: row.get(10)?,
        development_arc: row.get(11)?,
        structure_json: row.get(12)?,
        map_change: row.get(13)?,
        shuangdian_json: row.get(14)?,
        foreshadow_json: row.get(15)?,
        faction_ref_ids_json: row.get(16)?,
        geo_ref_ids_json: row.get(17)?,
        status: row.get(18)?,
        meta_json: row.get(19)?,
    })
}

pub(super) fn map_chapter(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutlineChapter> {
    Ok(OutlineChapter {
        id: row.get(0)?,
        doc_id: row.get(1)?,
        volume_id: row.get(2)?,
        chapter_no: row.get(3)?,
        title: row.get(4)?,
        core_event: row.get(5)?,
        emotion_arc: row.get(6)?,
        ending_hook: row.get(7)?,
        conflict_type: row.get(8)?,
        shuangdian: row.get(9)?,
        plot_enrichment: row.get(10)?,
        cast_ids_json: row.get(11)?,
        lore_ref_ids_json: row.get(12)?,
        causal_from_prev: row.get(13)?,
        status: row.get(14)?,
    })
}

pub fn outline_body_guard(change: &StateChange) -> Result<(), String> {
    let entity = change.entity.to_ascii_lowercase();
    let action = change.action.to_ascii_lowercase();
    if action != "upsert" && action != "sync" {
        return Ok(());
    }
    let p = &change.payload;
    let check = |field: &str, label: &str| -> Result<(), String> {
        let s = p.get(field).and_then(|v| v.as_str()).unwrap_or("");
        let n = count_non_ws(s);
        if n > 0 && n < MIN_OUTLINE_BODY {
            return Err(format!(
                "{label} 过短（有效 {n} 字，至少 {MIN_OUTLINE_BODY} 字）"
            ));
        }
        Ok(())
    };
    match entity.as_str() {
        "outline_master" => {
            check("one_liner", "one_liner")?;
            check("theme", "theme")?;
            check("ending_detail", "ending_detail")?;
            check("conflict_primary", "conflict_primary")?;
            check("development_arc", "development_arc")?;
        }
        "outline_volume" => {
            check("core_conflict", "core_conflict")?;
            check("theme", "theme")?;
            check("role_in_book", "role_in_book")?;
            check("development_arc", "development_arc")?;
        }
        "outline_chapter" => {
            check("core_event", "core_event")?;
        }
        "outline_beat" => {
            check("summary", "summary")?;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;
    use xujing_core::{PendingWriteback, StateChange, StateChanges};

    #[test]
    fn outline_upsert_and_commit_no_output() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({
                    "kind": "full",
                    "title": "试作大纲",
                    "platform": "番茄",
                    "route": "event",
                    "summary": "主角在金钱修仙世界逆袭",
                    "premise_snapshot": "硬规则：灵石决定资源分配，穷人无正统上升通道。"
                }),
            )
            .unwrap();
        repo.upsert_outline_master(
            &doc_id,
            &serde_json::json!({
                "one_liner": "张羽在金钱修仙世界靠复制道种逆袭，最终打破阶级壁垒。",
                "theme": "通过底层逆袭故事，探讨阶级固化与个人奋斗，传达向上攀爬的勇气。",
                "conflict_primary": "底层修士与金钱门阀垄断资源的结构性冲突。",
                "development_arc": "负债少年得金手指→冲突升级→核心挫败觉醒→巅峰改写规则。",
                "ending_type": "圆满",
                "ending_detail": "主角站上巅峰并改写底层规则。",
                "structure_json": [
                    {"stage_no": 1, "title": "入局", "summary": "负债少年获得金手指并踏入修仙。"},
                    {"stage_no": 2, "title": "升级", "summary": "与权贵冲突升级，核心挫败后觉醒。"},
                    {"stage_no": 3, "title": "收束", "summary": "最终对决与阶级壁垒松动。"}
                ]
            }),
        )
        .unwrap();
        repo.upsert_outline_volume(
            &doc_id,
            &serde_json::json!({
                "volume_no": 1,
                "title": "边城起势",
                "core_conflict": "主角在边城对抗本地权贵对资源的垄断。"
            }),
        )
        .unwrap();
        for i in 1..=10 {
            repo.upsert_outline_chapter(
                &doc_id,
                &serde_json::json!({
                    "chapter_no": i,
                    "volume_no": 1,
                    "core_event": format!("第{i}章核心事件：推进边城冲突并展示金手指代价。"),
                    "emotion_arc": "压抑→燃起",
                    "ending_hook": "更大的债主找上门"
                }),
            )
            .unwrap();
        }
        assert_eq!(repo.count_outline_chapters(&doc_id).unwrap(), 10);

        let mut pending = PendingWriteback::new(
            "ok".to_string(),
            StateChanges {
                changes: vec![StateChange {
                    entity: "outline_state".into(),
                    action: "upsert".into(),
                    summary: "冻结".into(),
                    payload: serde_json::json!({"status": "frozen", "active_doc_id": doc_id}),
                }],
                warnings: Vec::new(),
            },
        );
        let r = repo
            .commit_outline_pending(&p.id, &mut pending, None)
            .unwrap();
        assert_eq!(r.applied, 1);
        assert!(r.output_id.is_empty());
        let st = repo.get_outline_state(&p.id).unwrap().unwrap();
        assert_eq!(st.status, "frozen");
        let block = repo.render_outline_full_block(&p.id).unwrap();
        assert!(block.contains("一句话主线"));
        assert!(block.contains("第10章"));
    }

    #[test]
    fn outline_state_accepts_update_state_action() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o2.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o2", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({
                    "title": "doc",
                    "kind": "full",
                }),
            )
            .unwrap();
        let change = StateChange {
            entity: "outline_state".into(),
            action: "update_state".into(),
            summary: "审阅".into(),
            payload: serde_json::json!({
                "status": "reviewing",
                "active_doc_id": doc_id,
            }),
        };
        assert!(repo.apply_outline_change(&p.id, &change).unwrap());
        let st = repo.get_outline_state(&p.id).unwrap().unwrap();
        assert_eq!(st.status, "reviewing");
    }

    #[test]
    fn commit_parsed_write_block_writes_master_and_volume() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o3.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o3", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({
                    "title": "试作",
                    "kind": "full",
                    "platform": "番茄",
                    "route": "event_driven",
                }),
            )
            .unwrap();
        let long = "甲".repeat(45);
        let narrative = format!(
            "【本轮拟写入】\n\
entity: outline_master\n\
doc_id: {doc_id}\n\
one_liner: {long}\n\
theme: {long}\n\
ending_detail: {long}\n\
conflict_primary: {long}\n\
development_arc: {long}\n\
conflict_internal: {long}\n\
structure_json: [{{\"stage_no\":1,\"title\":\"启程\",\"summary\":\"{long}\"}}]\n\
\n\
entity: outline_volume\n\
doc_id: {doc_id}\n\
volume_no: 1\n\
title: 废柴崛起\n\
theme: {long}\n\
role_in_book: {long}\n\
core_conflict: {long}\n\
stage_goal: {long}\n\
development_arc: {long}\n\
structure_json: [{{\"stage_no\":1,\"title\":\"入局\",\"summary\":\"{long}\"}}]\n\
【拟写入结束】"
        );
        let parsed = crate::parse_outline_write_block(&narrative);
        assert_eq!(parsed.changes.len(), 2);
        let mut pending = PendingWriteback::new(narrative, parsed);
        let r = repo
            .commit_outline_pending(&p.id, &mut pending, None)
            .unwrap();
        assert_eq!(r.applied, 2, "warnings: {:?}", r.warnings);
        assert!(repo.get_outline_master(&doc_id).unwrap().is_some());
        assert_eq!(repo.count_outline_volumes(&doc_id).unwrap(), 1);
    }

    #[test]
    fn outline_ref_sync_refs_array() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o4.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o4", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d"}))
            .unwrap();
        let change = StateChange {
            entity: "outline_ref".into(),
            action: "sync".into(),
            summary: "同步引用".into(),
            payload: serde_json::json!({
                "doc_id": doc_id,
                "refs": [
                    {
                        "outline_entity": "outline_chapter",
                        "outline_row_id": "ch1",
                        "source_table": "lore_entries",
                        "source_id": "lore1",
                        "ref_role": "depends_on"
                    },
                    {
                        "outline_entity": "outline_volume",
                        "outline_row_id": "v1",
                        "source_table": "characters",
                        "source_id": "c1",
                        "ref_role": "cast"
                    }
                ]
            }),
        };
        assert!(repo.apply_outline_change(&p.id, &change).unwrap());
        assert_eq!(repo.list_outline_refs(&doc_id).unwrap().len(), 2);
    }

    #[test]
    fn outline_ref_update_aliases_upsert() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o4u.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o4u", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d"}))
            .unwrap();
        let change = StateChange {
            entity: "outline_ref".into(),
            action: "update".into(),
            summary: "更新引用".into(),
            payload: serde_json::json!({
                "doc_id": doc_id,
                "outline_entity": "outline_chapter",
                "outline_row_id": "ch1",
                "source_table": "characters",
                "source_id": "c1",
                "ref_role": "cast"
            }),
        };
        assert!(
            repo.apply_outline_change(&p.id, &change).unwrap(),
            "update should alias upsert"
        );
        assert_eq!(repo.list_outline_refs(&doc_id).unwrap().len(), 1);
    }

    #[test]
    fn master_upsert_placeholder_doc_id_auto_creates_doc() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o5.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o5", dir.path().to_str().unwrap())
            .unwrap();
        let long = "甲".repeat(45);
        let mut pending = PendingWriteback::new(
            "m",
            StateChanges {
                changes: vec![StateChange {
                    entity: "outline_master".into(),
                    action: "upsert".into(),
                    summary: "总纲".into(),
                    payload: serde_json::json!({
                        "doc_id": "doc-1",
                        "one_liner": long,
                        "theme": long,
                        "ending_detail": long,
                        "conflict_primary": long,
                        "development_arc": long,
                        "conflict_internal": long,
                        "structure_json": [{"stage_no": 1, "title": "启程", "summary": long}],
                    }),
                }],
                warnings: Vec::new(),
            },
        );
        let r = repo
            .commit_outline_pending(&p.id, &mut pending, None)
            .unwrap();
        assert_eq!(r.skipped, 0, "warnings: {:?}", r.warnings);
        assert_eq!(r.applied, 1);
        let docs = repo.list_outline_docs(&p.id).unwrap();
        assert_eq!(docs.len(), 1);
        assert!(repo.get_outline_master(&docs[0].id).unwrap().is_some());
    }

    #[test]
    fn commit_orders_master_before_doc_still_applies() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o6.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o6", dir.path().to_str().unwrap())
            .unwrap();
        let long = "乙".repeat(45);
        let mut pending = PendingWriteback::new(
            "ord",
            StateChanges {
                changes: vec![
                    StateChange {
                        entity: "outline_master".into(),
                        action: "upsert".into(),
                        summary: "总纲先".into(),
                        payload: serde_json::json!({
                            "doc_id": "doc-1",
                            "one_liner": long,
                            "theme": long,
                            "ending_detail": long,
                        }),
                    },
                    StateChange {
                        entity: "outline_volume".into(),
                        action: "upsert".into(),
                        summary: "卷".into(),
                        payload: serde_json::json!({
                            "doc_id": "doc-1",
                            "volume_no": 1,
                            "title": "卷一",
                            "core_conflict": long,
                        }),
                    },
                    StateChange {
                        entity: "outline_doc".into(),
                        action: "upsert".into(),
                        summary: "文档后".into(),
                        payload: serde_json::json!({
                            "title": "排序测试大纲",
                            "kind": "full",
                            "platform": "番茄",
                            "route": "event_driven",
                        }),
                    },
                ],
                warnings: Vec::new(),
            },
        );
        let r = repo
            .commit_outline_pending(&p.id, &mut pending, None)
            .unwrap();
        assert_eq!(r.applied, 3, "warnings: {:?}", r.warnings);
        assert_eq!(r.skipped, 0);
        let docs = repo.list_outline_docs(&p.id).unwrap();
        // 排序后 doc 先写；master/volume 会挂到该 doc（或 ensure 再建，最终至少有 master）
        assert!(!docs.is_empty());
        let active = repo
            .get_outline_state(&p.id)
            .unwrap()
            .unwrap()
            .active_doc_id
            .unwrap();
        assert!(repo.get_outline_master(&active).unwrap().is_some());
        assert_eq!(repo.count_outline_volumes(&active).unwrap(), 1);
    }

    #[test]
    fn chapter_fake_volume_id_falls_back_to_volume_no() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o7.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o7", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d", "kind": "full"}))
            .unwrap();
        let vol_id = repo
            .upsert_outline_volume(
                &doc_id,
                &serde_json::json!({
                    "volume_no": 1,
                    "title": "卷一",
                    "core_conflict": "甲".repeat(45),
                }),
            )
            .unwrap();
        let ch_id = repo
            .upsert_outline_chapter(
                &doc_id,
                &serde_json::json!({
                    "chapter_no": 1,
                    "volume_id": "vol-fake",
                    "volume_no": 1,
                    "core_event": "甲".repeat(45),
                    "emotion_arc": "压抑→燃",
                    "ending_hook": "钩子",
                }),
            )
            .unwrap();
        let chapters = repo.list_outline_chapters(&doc_id).unwrap();
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].id, ch_id);
        assert_eq!(chapters[0].volume_id.as_deref(), Some(vol_id.as_str()));
    }

    #[test]
    fn beat_fake_chapter_id_falls_back_to_chapter_no() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o8.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o8", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d", "kind": "full"}))
            .unwrap();
        let real_ch = repo
            .upsert_outline_chapter(
                &doc_id,
                &serde_json::json!({
                    "chapter_no": 3,
                    "core_event": "甲".repeat(45),
                }),
            )
            .unwrap();
        let beat_id = repo
            .upsert_outline_beat(&serde_json::json!({
                "chapter_id": "ch-fake",
                "doc_id": doc_id,
                "chapter_no": 3,
                "beat_no": 1,
                "function": "hook",
                "summary": "甲".repeat(45),
            }))
            .unwrap();
        let beats = repo.list_outline_beats(&real_ch).unwrap();
        assert_eq!(beats.len(), 1);
        assert_eq!(beats[0].id, beat_id);
        assert_eq!(beats[0].chapter_id, real_ch);
    }

    #[test]
    fn invalid_payload_doc_id_uses_active_doc() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o9.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o9", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "active", "kind": "full"}))
            .unwrap();
        repo.upsert_outline_state(&OutlineState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            progress_json: "{}".into(),
        })
        .unwrap();
        let long = "丙".repeat(45);
        let change = StateChange {
            entity: "outline_master".into(),
            action: "upsert".into(),
            summary: "总纲".into(),
            payload: serde_json::json!({
                "doc_id": "doc-1",
                "one_liner": long,
                "theme": long,
                "ending_detail": long,
            }),
        };
        assert!(repo.apply_outline_change(&p.id, &change).unwrap());
        assert!(repo.get_outline_master(&doc_id).unwrap().is_some());
        assert_eq!(repo.list_outline_docs(&p.id).unwrap().len(), 1);
    }

    #[test]
    fn doc_upsert_without_id_reuses_active_not_spawn_shells() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o10.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o10", dir.path().to_str().unwrap())
            .unwrap();
        let id1 = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({"title": "正本", "kind": "full", "status": "drafting"}),
            )
            .unwrap();
        repo.upsert_outline_state(&OutlineState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(id1.clone()),
            progress_json: "{}".into(),
        })
        .unwrap();
        let id2 = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({"title": "正本改", "kind": "full", "id": "doc-fake"}),
            )
            .unwrap();
        assert_eq!(id1, id2);
        assert_eq!(repo.list_outline_docs(&p.id).unwrap().len(), 1);
        let doc = repo.get_outline_doc(&id1).unwrap().unwrap();
        assert_eq!(doc.title, "正本改");
    }

    #[test]
    fn chapter_volume_1_placeholder_resolves_by_no() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o11.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o11", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d", "kind": "full"}))
            .unwrap();
        let vol_id = repo
            .upsert_outline_volume(
                &doc_id,
                &serde_json::json!({
                    "volume_no": 1,
                    "title": "觉醒",
                    "core_conflict": "甲".repeat(45),
                }),
            )
            .unwrap();
        let ch_id = repo
            .upsert_outline_chapter(
                &doc_id,
                &serde_json::json!({
                    "chapter_no": 1,
                    "title": "试炼",
                    "volume_id": "volume_1",
                    "core_event": "甲".repeat(45),
                }),
            )
            .unwrap();
        let ch = repo
            .list_outline_chapters(&doc_id)
            .unwrap()
            .into_iter()
            .find(|c| c.id == ch_id)
            .unwrap();
        assert_eq!(ch.volume_id.as_deref(), Some(vol_id.as_str()));
        assert_eq!(ch.title, "试炼");
        let block = repo.render_outline_full_block(&p.id).unwrap();
        assert!(block.contains("第1章 试炼"), "{block}");
        assert!(block.contains("第1卷 觉醒"), "{block}");
        assert!(block.contains("总纲 · d"), "{block}");
    }

    #[test]
    fn payload_strips_outer_quotes_on_text_fields() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o12.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o12", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d", "kind": "full"}))
            .unwrap();
        repo.upsert_outline_master(
            &doc_id,
            &serde_json::json!({
                "one_liner": format!("\"{}\"", "乙".repeat(45)),
                "theme": format!("'{}'", "丙".repeat(45)),
                "ending_detail": "丁".repeat(45),
            }),
        )
        .unwrap();
        let m = repo.get_outline_master(&doc_id).unwrap().unwrap();
        assert!(!m.one_liner.starts_with('"'), "{}", m.one_liner);
        assert!(!m.theme.starts_with('\''), "{}", m.theme);
        assert!(m.one_liner.starts_with('乙'));
    }

    #[test]
    fn scoped_render_prioritizes_focus_chapters() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("o9.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("o9", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(&p.id, &serde_json::json!({"title": "d", "kind": "full"}))
            .unwrap();
        for i in 1..=5 {
            repo.upsert_outline_chapter(
                &doc_id,
                &serde_json::json!({
                    "chapter_no": i,
                    "volume_no": 1,
                    "core_event": format!("第{i}章事件"),
                    "emotion_arc": "压抑→燃",
                    "ending_hook": "钩子"
                }),
            )
            .unwrap();
        }
        let full = repo.render_outline_full_block(&p.id).unwrap();
        // 全量按序：第1章在第2章前
        let ch1 = full.find("第1章").unwrap();
        let ch2 = full.find("第2章").unwrap();
        assert!(ch1 < ch2);
        let scoped = repo
            .render_outline_full_block_scoped(&p.id, &[4, 5])
            .unwrap();
        // focus 章 4/5 优先于非 focus 章 1
        let ch4 = scoped.find("第4章").unwrap();
        let ch5 = scoped.find("第5章").unwrap();
        let ch1s = scoped.find("第1章").unwrap();
        assert!(ch4 < ch1s, "focus 章应优先渲染：\n{scoped}");
        assert!(ch5 < ch1s, "focus 章应优先渲染：\n{scoped}");
        assert!(ch4 < ch5, "focus 内部保持原序：\n{scoped}");
        // 聚焦章仍完整可读（核心事件字段可见）
        assert!(scoped.contains("第4章事件"));
        assert!(scoped.contains("第5章事件"));
    }
}
