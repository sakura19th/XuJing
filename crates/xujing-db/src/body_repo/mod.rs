//! 正文章节 / 写作进度 / 物品·势力·关系 CRUD 与写回。

use crate::{DbError, ProjectRepo};
use uuid::Uuid;
use xujing_core::{PendingWriteback, StateChange, WritebackError, WritebackResult};

#[derive(Debug, Clone)]
pub struct WritingState {
    pub project_id: String,
    pub status: String,
    pub active_doc_id: Option<String>,
    pub current_chapter_no: i64,
    pub current_outline_chapter_id: Option<String>,
    pub progress_json: String,
}

#[derive(Debug, Clone)]
pub struct ChapterRow {
    pub id: String,
    pub project_id: String,
    pub doc_id: String,
    pub outline_chapter_id: String,
    pub chapter_no: i64,
    pub title: String,
    pub body: String,
    pub word_count: i64,
    pub status: String,
    pub audit_json: String,
    pub writing_card_json: String,
    pub version: i64,
}

/// 正文章节修订元数据（列表用；不含全文）。
#[derive(Debug, Clone)]
pub struct ChapterRevisionMeta {
    pub id: String,
    pub chapter_id: String,
    pub project_id: String,
    pub rev_no: i64,
    pub title: String,
    pub word_count: i64,
    pub source: String,
    pub note: String,
    pub created_at: String,
    pub is_current: bool,
}

/// 正文章节修订（含全文）。
#[derive(Debug, Clone)]
pub struct ChapterRevision {
    pub id: String,
    pub chapter_id: String,
    pub project_id: String,
    pub rev_no: i64,
    pub title: String,
    pub body: String,
    pub word_count: i64,
    pub source: String,
    pub note: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ItemRow {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub item_type: String,
    pub description: String,
    pub owner_character_id: Option<String>,
    pub meta_json: String,
}

#[derive(Debug, Clone)]
pub struct ItemWithState {
    pub item: ItemRow,
    pub current_state: String,
    pub location_note: String,
    pub label: String,
    pub source_chapter_no: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct FactionStateRow {
    pub id: String,
    pub project_id: String,
    pub lore_entry_id: Option<String>,
    pub faction_name: String,
    pub current_state: String,
    pub stance: String,
    pub label: String,
    pub source_chapter_no: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct RelationshipRow {
    pub id: String,
    pub project_id: String,
    pub from_character_id: String,
    pub to_character_id: String,
    pub relation_type: String,
    pub description: String,
    pub status: String,
    pub label: String,
    pub source_chapter_no: Option<i64>,
}

pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// 正文首约 800 字 + 末约 400 字，中间过长则插省略标记。
pub(super) fn compress_chapter_body_for_repetition(body: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = body.chars().collect();
    let n = chars.len();
    const HEAD: usize = 800;
    const TAIL: usize = 400;
    if n <= HEAD + TAIL {
        return body.to_string();
    }
    let head: String = chars[..HEAD].iter().collect();
    let tail: String = chars[n - TAIL..].iter().collect();
    format!("{head}\n…（中段省略）…\n{tail}")
}

pub(super) fn resolve_source_chapter_meta(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    payload: &serde_json::Value,
) -> (Option<i64>, Option<String>) {
    let no = payload_i64(payload, &["source_chapter_no", "chapter_no"])
        .or_else(|| repo.latest_chapter_no(project_id).ok().flatten());
    let id = payload_str(payload, &["source_chapter_id"]).map(|s| s.to_string());
    (no, id)
}

pub(super) fn payload_str<'a>(payload: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = payload.get(*k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if t.is_empty() {
                continue;
            }
            return Some(t);
        }
    }
    None
}

/// 剥掉「第N章」前缀，只保留短名（与大纲约定一致）。
/// 若整串只是「第N章」而无短名，则原样返回（避免误清空）。
pub fn normalize_chapter_title(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.first() != Some(&'第') {
        return t.to_string();
    }
    let mut i = 1;
    let mut saw_digit = false;
    while i < chars.len() && chars[i].is_ascii_digit() {
        saw_digit = true;
        i += 1;
    }
    if !saw_digit || i >= chars.len() || chars[i] != '章' {
        return t.to_string();
    }
    i += 1;
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    let stripped: String = chars[i..].iter().collect();
    let stripped = stripped.trim().to_string();
    if stripped.is_empty() {
        t.to_string()
    } else {
        stripped
    }
}

/// 人眼展示标题：「第N章 {短名}」；短名为空时用「未命名」。
pub fn display_chapter_heading(chapter_no: i64, title: &str) -> String {
    let short = if title.trim().is_empty() {
        "未命名"
    } else {
        title.trim()
    };
    format!("第{chapter_no}章 {short}")
}

pub(super) fn payload_i64(payload: &serde_json::Value, keys: &[&str]) -> Option<i64> {
    for k in keys {
        if let Some(v) = payload.get(*k) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub(super) fn body_entity_order(entity: &str) -> u8 {
    match entity {
        "writing_state" => 0,
        "character" => 1,
        "item" => 2,
        "chapter_body" => 3,
        "character_state" | "item_state" | "faction_state" | "relationship" => 4,
        "event" | "scene" => 5,
        _ => 9,
    }
}

mod writing_state;
mod chapters;
mod outline_bridge;
mod world_entities;
mod render;
mod commit;
mod world_upsert;

pub(super) fn resolve_char_ref(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    payload: &serde_json::Value,
    keys: &[&str],
) -> Result<String, DbError> {
    if let Some(id) = payload_str(payload, keys) {
        if Uuid::parse_str(id).is_ok() {
            return Ok(id.to_string());
        }
        if let Some(c) = repo.find_character_by_name(project_id, id)? {
            return Ok(c.id);
        }
        return Ok(id.to_string());
    }
    // 备用 from_name / to_name
    let alt: &[&str] = if keys[0].starts_with("from") {
        &["from_name"]
    } else {
        &["to_name"]
    };
    if let Some(name) = payload_str(payload, alt) {
        if let Some(c) = repo.find_character_by_name(project_id, name)? {
            return Ok(c.id);
        }
        return Err(DbError::NotFound(format!("character {name}")));
    }
    Err(DbError::Message(format!(
        "relationship 缺少 {}",
        keys.join("/")
    )))
}

pub(super) fn map_chapter(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChapterRow> {
    Ok(ChapterRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        doc_id: row.get(2)?,
        outline_chapter_id: row.get(3)?,
        chapter_no: row.get(4)?,
        title: row.get(5)?,
        body: row.get(6)?,
        word_count: row.get(7)?,
        status: row.get(8)?,
        audit_json: row.get(9)?,
        writing_card_json: row.get(10)?,
        version: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;
    use xujing_core::StateChanges;

    #[test]
    fn commit_chapter_and_item() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        // minimal outline chapter
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        let oc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,1,'开篇','事件', 'planned')",
            rusqlite::params![oc_id, doc_id],
        )
        .unwrap();
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            current_chapter_no: 1,
            current_outline_chapter_id: Some(oc_id.clone()),
            progress_json: "{}".into(),
        })
        .unwrap();

        let body_text = "甲".repeat(100);
        let mut pending = PendingWriteback::new(
            "ok".to_string(),
            StateChanges {
                changes: vec![
                    StateChange {
                        entity: "chapter_body".into(),
                        action: "upsert".into(),
                        summary: "第1章".into(),
                        payload: serde_json::json!({
                            "outline_chapter_id": oc_id,
                            "doc_id": doc_id,
                            "chapter_no": 1,
                            "title": "开篇",
                            "body": body_text,
                            "status": "accepted"
                        }),
                    },
                    StateChange {
                        entity: "item".into(),
                        action: "upsert".into(),
                        summary: "残卷".into(),
                        payload: serde_json::json!({
                            "name": "残卷",
                            "item_type": "法宝",
                            "description": "上古残卷"
                        }),
                    },
                    StateChange {
                        entity: "item_state".into(),
                        action: "upsert".into(),
                        summary: "残卷状态".into(),
                        payload: serde_json::json!({
                            "name": "残卷",
                            "current_state": "未认主",
                            "location_note": "行囊"
                        }),
                    },
                ],
                warnings: Vec::new(),
            },
        );
        let r = repo.commit_body_pending(&p.id, &mut pending, None).unwrap();
        assert!(r.applied >= 3);
        let ch = repo.get_chapter_by_no(&p.id, &doc_id, 1).unwrap().unwrap();
        assert_eq!(ch.title, "开篇");
        assert_eq!(ch.version, 1);
        let items = repo.list_items_with_state(&p.id).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].current_state, "未认主");
        let st = repo.get_writing_state(&p.id).unwrap().unwrap();
        assert_eq!(st.current_chapter_no, 2);
    }

    #[test]
    fn append_character_state_seq_and_dedup() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let ch = repo
            .insert_character(&p.id, "张三", "protagonist", "主角")
            .unwrap();

        assert!(repo
            .append_character_state(
                &ch.id,
                None,
                "负伤未愈",
                "第1章后 · 张三 · 负伤未愈",
                Some(1),
                None,
                None,
            )
            .unwrap());
        // 相同正文应跳过
        assert!(!repo
            .append_character_state(
                &ch.id,
                None,
                "负伤未愈",
                "第2章后 · 张三 · 负伤未愈",
                Some(2),
                None,
                None,
            )
            .unwrap());
        assert!(repo
            .append_character_state(
                &ch.id,
                None,
                "伤势好转",
                "第2章后 · 张三 · 伤势好转",
                Some(2),
                None,
                None,
            )
            .unwrap());

        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM character_states WHERE character_id=?1",
                [&ch.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(n, 2);
        let max_seq: i64 = conn
            .query_row(
                "SELECT MAX(seq_no) FROM character_states WHERE character_id=?1",
                [&ch.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(max_seq, 2);
        let with = repo.list_characters_with_state(&p.id).unwrap();
        assert_eq!(with[0].current_state, "伤势好转");
        assert!(with[0].label.contains("伤势好转"));
        assert_eq!(with[0].source_chapter_no, Some(2));

        let delta = repo.render_world_delta_block(&p.id).unwrap();
        assert!(delta.contains("张三"));
        assert!(delta.contains("伤势好转"));
    }

    #[test]
    fn world_delta_before_chapter_excludes_later_updates() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let ch = repo
            .insert_character(&p.id, "张三", "protagonist", "主角")
            .unwrap();

        assert!(repo
            .append_character_state(
                &ch.id,
                None,
                "初入江湖",
                "第1章后 · 张三 · 初入江湖",
                Some(1),
                None,
                None,
            )
            .unwrap());
        assert!(repo
            .append_character_state(
                &ch.id,
                None,
                "负伤未愈",
                "第4章后 · 张三 · 负伤未愈",
                Some(4),
                None,
                None,
            )
            .unwrap());
        assert!(repo
            .append_character_state(
                &ch.id,
                None,
                "已成宗师（第15章剧透）",
                "第15章后 · 张三 · 已成宗师",
                Some(15),
                None,
                None,
            )
            .unwrap());

        let full = repo.render_world_delta_block(&p.id).unwrap();
        assert!(full.contains("已成宗师"));

        // 重写第5章：只应看到第4章及以前的状态
        let as_of_5 = repo.render_world_delta_block_before(&p.id, 5).unwrap();
        assert!(as_of_5.contains("负伤未愈"));
        assert!(!as_of_5.contains("已成宗师"));
        assert!(as_of_5.contains("截至第5章开写前"));

        let snap = repo
            .list_characters_with_state_before(&p.id, Some(5))
            .unwrap();
        assert_eq!(snap[0].current_state, "负伤未愈");
        assert_eq!(snap[0].source_chapter_no, Some(4));
    }

    #[test]
    fn character_state_upsert_accepts_character_id_alias() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let ch = repo
            .insert_character(&p.id, "沉桑", "protagonist", "主角")
            .unwrap();

        let applied = repo
            .apply_body_change(
                &p.id,
                &StateChange {
                    entity: "character_state".into(),
                    action: "upsert".into(),
                    summary: "规则免疫确认".into(),
                    payload: serde_json::json!({
                        "character_id": ch.id,
                        "current_state": "确认规则免疫，S级封锁困局",
                        "label": "第2章后 · 沉桑 · 规则免疫确认",
                        "source_chapter_no": 2
                    }),
                },
                None,
            )
            .unwrap();
        assert!(applied);

        let with = repo.list_characters_with_state(&p.id).unwrap();
        assert_eq!(with[0].current_state, "确认规则免疫，S级封锁困局");
        assert!(with[0].label.contains("规则免疫确认"));
    }

    #[test]
    fn render_prev_chapter_for_audit_empty_on_first_chapter() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let out = repo.render_prev_chapter_for_audit(&p.id, 1).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn render_prev_chapter_for_audit_includes_full_prev_body() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        let mut oc1 = String::new();
        for no in [1i64, 2] {
            let oc_id = Uuid::new_v4().to_string();
            if no == 1 {
                oc1 = oc_id.clone();
            }
            conn.execute(
                "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, ending_hook, causal_from_prev, status)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,'planned')",
                rusqlite::params![
                    oc_id,
                    doc_id,
                    no,
                    format!("第{no}章"),
                    format!("事件{no}"),
                    format!("钩子{no}"),
                    if no == 1 { "" } else { "承接上章" }
                ],
            )
            .unwrap();
        }
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            current_chapter_no: 2,
            current_outline_chapter_id: None,
            progress_json: "{}".into(),
        })
        .unwrap();
        let prev_body = "上一章完整正文内容：主角在城门口发现异象。".to_string();
        let ch_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
             VALUES (?1,?2,?3,?4,1,'第1章',?5,?6,'accepted',1)",
            rusqlite::params![
                ch_id,
                p.id,
                doc_id,
                oc1,
                prev_body,
                prev_body.chars().count() as i64
            ],
        )
        .unwrap();

        let out = repo.render_prev_chapter_for_audit(&p.id, 2).unwrap();
        assert!(out.contains("钩子1"), "应含上章章纲 ending_hook: {out}");
        assert!(out.contains(&prev_body), "应含完整上章正文: {out}");
        assert!(out.contains("第1章正文（完整）"), "{out}");
    }

    #[test]
    fn render_earlier_chapters_for_repetition_empty_on_early_chapters() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        assert!(repo
            .render_earlier_chapters_for_repetition_audit(&p.id, 1, 3)
            .unwrap()
            .is_empty());
        assert!(repo
            .render_earlier_chapters_for_repetition_audit(&p.id, 2, 3)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn render_earlier_chapters_for_repetition_lookback_excludes_prev() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        for no in 1i64..=5 {
            let oc_id = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, ending_hook, status)
                 VALUES (?1,?2,?3,?4,?5,?6,'planned')",
                rusqlite::params![
                    oc_id,
                    doc_id,
                    no,
                    format!("短名{no}"),
                    format!("事件{no}"),
                    format!("钩子{no}"),
                ],
            )
            .unwrap();
            let body = format!("第{no}章正文标记UNIQUE{no}。{}", "甲".repeat(50));
            let ch_id = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO chapters (id, project_id, doc_id, outline_chapter_id, chapter_no, title, body, word_count, status, version)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'accepted',1)",
                rusqlite::params![
                    ch_id,
                    p.id,
                    doc_id,
                    oc_id,
                    no,
                    format!("短名{no}"),
                    body,
                    body.chars().count() as i64
                ],
            )
            .unwrap();
        }
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            current_chapter_no: 5,
            current_outline_chapter_id: None,
            progress_json: "{}".into(),
        })
        .unwrap();

        // 审第5章、lookback=3 → 再前第1–3章；不含第4（上章全文另块）、不含第5
        let out = repo
            .render_earlier_chapters_for_repetition_audit(&p.id, 5, 3)
            .unwrap();
        assert!(out.contains("UNIQUE1"), "应含第1章: {out}");
        assert!(out.contains("UNIQUE2"), "应含第2章: {out}");
        assert!(out.contains("UNIQUE3"), "应含第3章: {out}");
        assert!(out.contains("事件1") && out.contains("事件3"), "{out}");
        assert!(
            !out.contains("UNIQUE4"),
            "不应含上一章第4正文: {out}"
        );
        assert!(
            !out.contains("UNIQUE5"),
            "不应含待审第5章: {out}"
        );
        assert!(out.contains("去重压缩"), "{out}");
    }

    #[test]
    fn normalize_chapter_title_strips_prefix() {
        assert_eq!(normalize_chapter_title("夜雨"), "夜雨");
        assert_eq!(normalize_chapter_title("第1章 夜雨"), "夜雨");
        assert_eq!(normalize_chapter_title("第12章　开篇"), "开篇");
        assert_eq!(normalize_chapter_title("第1章"), "第1章");
        assert_eq!(normalize_chapter_title(""), "");
    }

    #[test]
    fn upsert_chapter_fills_outline_id_from_chapter_no() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        let oc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,1,'门缝','事件', 'planned')",
            rusqlite::params![oc_id, doc_id],
        )
        .unwrap();
        repo.upsert_writing_state(&WritingState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            current_chapter_no: 1,
            current_outline_chapter_id: Some(oc_id.clone()),
            progress_json: "{}".into(),
        })
        .unwrap();
        let body_text = "甲".repeat(100);
        let id = repo
            .upsert_chapter(
                &p.id,
                &serde_json::json!({
                    "chapter_no": 1,
                    "title": "门缝",
                    "body": body_text,
                }),
            )
            .expect("应能按章号补全 outline_chapter_id");
        let ch = repo.get_chapter_by_id(&p.id, &id).unwrap().unwrap();
        assert_eq!(ch.outline_chapter_id, oc_id);
        assert_eq!(ch.title, "门缝");
    }

    #[test]
    fn upsert_chapter_rejects_empty_title() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        let oc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,1,'','事件', 'planned')",
            rusqlite::params![oc_id, doc_id],
        )
        .unwrap();
        let body_text = "甲".repeat(100);
        let err = repo
            .upsert_chapter(
                &p.id,
                &serde_json::json!({
                    "outline_chapter_id": oc_id,
                    "doc_id": doc_id,
                    "chapter_no": 1,
                    "title": "",
                    "body": body_text,
                }),
            )
            .unwrap_err();
        assert!(
            err.to_string().contains("标题") || err.to_string().contains("title"),
            "{err}"
        );
    }

    #[test]
    fn upsert_chapter_strips_title_prefix_and_export_txt() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, p.id],
        )
        .unwrap();
        let oc1 = Uuid::new_v4().to_string();
        let oc2 = Uuid::new_v4().to_string();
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
        let body1 = "甲".repeat(100);
        let body2 = "乙".repeat(100);
        repo.upsert_chapter(
            &p.id,
            &serde_json::json!({
                "outline_chapter_id": oc1,
                "doc_id": doc_id,
                "chapter_no": 1,
                "title": "第1章 开篇",
                "body": body1,
                "status": "accepted"
            }),
        )
        .unwrap();
        repo.upsert_chapter(
            &p.id,
            &serde_json::json!({
                "outline_chapter_id": oc2,
                "doc_id": doc_id,
                "chapter_no": 2,
                "title": "夜雨",
                "body": body2,
                "status": "accepted"
            }),
        )
        .unwrap();
        let ch1 = repo.get_chapter_by_no(&p.id, &doc_id, 1).unwrap().unwrap();
        assert_eq!(ch1.title, "开篇");
        let list = repo.list_chapters_for_reader(&p.id).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].chapter_no, 1);
        assert_eq!(list[1].chapter_no, 2);
        let txt = repo.export_chapters_txt(&p.id).unwrap();
        assert!(txt.starts_with("第1章 开篇\n\n"), "{txt}");
        assert!(txt.contains("第2章 夜雨"), "{txt}");
        assert!(txt.contains(&body1), "{txt}");
        assert!(txt.contains(&body2), "{txt}");
    }

    fn seed_outline_chapter(conn: &rusqlite::Connection, project_id: &str) -> (String, String) {
        let doc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','frozen')",
            rusqlite::params![doc_id, project_id],
        )
        .unwrap();
        let oc_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, chapter_no, title, core_event, status)
             VALUES (?1,?2,1,'开篇','事件', 'planned')",
            rusqlite::params![oc_id, doc_id],
        )
        .unwrap();
        (doc_id, oc_id)
    }

    #[test]
    fn chapter_revisions_skip_identical_and_restore() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rev.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let (doc_id, oc_id) = seed_outline_chapter(&conn, &p.id);
        let body1 = "甲".repeat(80);
        let body2 = "乙".repeat(80);
        let ch_id = repo
            .upsert_chapter(
                &p.id,
                &serde_json::json!({
                    "outline_chapter_id": oc_id,
                    "doc_id": doc_id,
                    "chapter_no": 1,
                    "title": "开篇",
                    "body": body1,
                    "status": "accepted"
                }),
            )
            .unwrap();
        let list1 = repo.list_chapter_revisions(&ch_id).unwrap();
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].rev_no, 1);
        assert!(list1[0].is_current);
        assert_eq!(list1[0].source, "agent");

        // 同文再写 → 跳过
        assert!(repo
            .append_chapter_revision(&ch_id, "agent", "noop")
            .unwrap()
            .is_none());
        assert_eq!(repo.list_chapter_revisions(&ch_id).unwrap().len(), 1);

        repo.upsert_chapter(
            &p.id,
            &serde_json::json!({
                "outline_chapter_id": oc_id,
                "doc_id": doc_id,
                "chapter_no": 1,
                "title": "开篇",
                "body": body2,
                "status": "accepted"
            }),
        )
        .unwrap();
        let list2 = repo.list_chapter_revisions(&ch_id).unwrap();
        assert_eq!(list2.len(), 2);
        assert_eq!(list2[0].rev_no, 2);
        assert!(list2[0].is_current);
        assert!(!list2[1].is_current);

        let first_id = list2[1].id.clone();
        let (restored, new_rev) = repo.restore_chapter_revision(&first_id).unwrap();
        assert_eq!(restored.body, body1);
        assert!(new_rev.is_some());
        let list3 = repo.list_chapter_revisions(&ch_id).unwrap();
        assert_eq!(list3.len(), 3);
        assert_eq!(list3[0].source, "restore");
        assert_eq!(list3[0].rev_no, 3);
        assert!(list3[0].is_current);
        let detail = repo.get_chapter_revision(&list3[0].id).unwrap().unwrap();
        assert_eq!(detail.body, body1);
    }

    #[test]
    fn event_scene_id_by_name_resolves_to_uuid() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("ev.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("试", dir.path().to_str().unwrap()).unwrap();
        let scene_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO scenes (id, project_id, name, description) VALUES (?1,?2,?3,?4)",
            rusqlite::params![scene_id, p.id, "废弃疗养院", "D级副本"],
        )
        .unwrap();

        // 模型把中文场景名直接填在 scene_id 里：必须按名解析为 UUID，
        // 禁止把「废弃疗养院」当 FK 写入导致整条 event 失败。
        let mut pending = PendingWriteback::new(
            "ok".to_string(),
            StateChanges {
                changes: vec![StateChange {
                    entity: "event".into(),
                    action: "append".into(),
                    summary: "首拉进入废弃疗养院".into(),
                    payload: serde_json::json!({
                        "scene_id": "废弃疗养院",
                        "description": "苏晚第一次被拉进轮回盘，落在D级废弃疗养院副本入口。",
                        "timestamp": "第1章",
                    }),
                }],
                warnings: Vec::new(),
            },
        );
        let r = repo.commit_pending(&p.id, &mut pending, None).unwrap();
        assert_eq!(r.applied, 1, "event 不应因 scene 名解析失败而跳过");
        assert!(r.warnings.is_empty(), "warnings: {:?}", r.warnings);
        let stored: String = conn
            .query_row(
                "SELECT scene_id FROM events WHERE project_id=?1",
                [&p.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, scene_id, "event.scene_id 应解析为真实 scene UUID");

        // 找不到名字时：落空而非写中文名
        let mut pending2 = PendingWriteback::new(
            "ok".to_string(),
            StateChanges {
                changes: vec![StateChange {
                    entity: "event".into(),
                    action: "append".into(),
                    summary: "无名地点".into(),
                    payload: serde_json::json!({
                        "scene_id": "不存在的场景",
                        "description": "发生在未登记地点。",
                    }),
                }],
                warnings: Vec::new(),
            },
        );
        let r2 = repo.commit_pending(&p.id, &mut pending2, None).unwrap();
        assert_eq!(r2.applied, 1);
        let null_cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM events WHERE project_id=?1 AND scene_id IS NULL",
                [&p.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(null_cnt, 1);
    }
}
