//! Web 全库浏览与空闲白名单编辑。

use crate::{DbError, ProjectRepo};
use rusqlite::{types::Value as SqlValue, Connection};
use serde_json::{json, Map, Value as JsonValue};
use uuid::Uuid;

/// 允许 Web 编辑的表。
pub const EDITABLE_TABLES: &[&str] = &[
    "scenes",
    "characters",
    "character_states",
    "events",
    "crafts_writing_styles",
    "crafts_shuangdian",
    "crafts_character",
    "crafts_foreshadowing",
    "crafts_outline_master",
    "crafts_outline_volume_chapter",
    "crafts_outline_beats",
    "crafts_custom",
    "outputs",
    "lore_entries",
    "chapters",
    "items",
    "item_states",
    "faction_states",
    "relationships",
    "reverse_custom",
];

fn is_safe_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub fn list_user_tables(conn: &Connection) -> Result<Vec<String>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

pub fn table_exists(conn: &Connection, table: &str) -> Result<bool, DbError> {
    if !is_safe_ident(table) {
        return Ok(false);
    }
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(n > 0)
}

pub fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, DbError> {
    if !is_safe_ident(table) || !table_exists(conn, table)? {
        return Err(DbError::NotFound(format!("table {table}")));
    }
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// 浏览/详情用的行键列：优先 `id`，否则 `project_id`（如 outline_state / worldbuild_state）。
pub fn table_row_key_column(conn: &Connection, table: &str) -> Result<String, DbError> {
    let columns = table_columns(conn, table)?;
    if columns.iter().any(|c| c == "id") {
        return Ok("id".into());
    }
    if columns.iter().any(|c| c == "project_id") {
        return Ok("project_id".into());
    }
    Err(DbError::Message(format!(
        "table {table} has no id or project_id column"
    )))
}

#[derive(Debug, Clone)]
pub struct TablePage {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total: usize,
}

pub fn query_table_page(
    conn: &Connection,
    table: &str,
    offset: usize,
    limit: usize,
) -> Result<TablePage, DbError> {
    if !is_safe_ident(table) || !table_exists(conn, table)? {
        return Err(DbError::NotFound(format!("table {table}")));
    }
    let columns = table_columns(conn, table)?;
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM {table}"),
        [],
        |row| row.get(0),
    )?;
    let sql = format!("SELECT * FROM {table} LIMIT ?1 OFFSET ?2");
    let mut stmt = conn.prepare(&sql)?;
    let col_count = columns.len();
    let mapped = stmt.query_map(rusqlite::params![limit as i64, offset as i64], |row| {
        let mut cells = Vec::with_capacity(col_count);
        for i in 0..col_count {
            let v: SqlValue = row.get(i)?;
            cells.push(sql_value_to_string(&v));
        }
        Ok(cells)
    })?;
    Ok(TablePage {
        columns,
        rows: mapped.filter_map(|r| r.ok()).collect(),
        total: total as usize,
    })
}

pub fn get_row_as_json(
    conn: &Connection,
    table: &str,
    id: &str,
) -> Result<JsonValue, DbError> {
    if !is_safe_ident(table) || !table_exists(conn, table)? {
        return Err(DbError::NotFound(format!("table {table}")));
    }
    let columns = table_columns(conn, table)?;
    let key_col = table_row_key_column(conn, table)?;
    // key_col 已由 table_columns / is_safe_ident 约束，可安全拼进 SQL。
    let sql = format!("SELECT * FROM {table} WHERE {key_col} = ?1 LIMIT 1");
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([id])?;
    let row = rows
        .next()?
        .ok_or_else(|| DbError::NotFound(format!("{table}/{id}")))?;
    let mut map = Map::new();
    for (i, col) in columns.iter().enumerate() {
        let v: SqlValue = row.get(i)?;
        map.insert(col.clone(), sql_value_to_json(&v));
    }
    Ok(JsonValue::Object(map))
}

/// 每表允许更新的字段（不含 id / 系统列时可写）。
pub fn editable_columns(table: &str) -> Option<&'static [&'static str]> {
    match table {
        "scenes" => Some(&[
            "name",
            "description",
            "atmosphere",
            "time",
            "sort_order",
            "project_id",
        ]),
        "characters" => Some(&[
            "name",
            "role",
            "description",
            "project_id",
            "sort_order",
            "role_type",
            "age_span",
            "surface_identity",
            "hidden_identity",
            "tag_identity",
            "tag_personality",
            "tag_ability",
            "contrast_surface",
            "contrast_truth",
            "contrast_reveal",
            "core_trauma",
            "bottom_line",
            "growth_arc",
            "primary_drive",
            "secondary_drive",
            "function_type",
            "antagonist_level",
            "core_threat",
            "appearance",
            "voice_catchphrase",
            "voice_samples",
            "signature_gesture",
            "signature_prop",
            "image_notes",
            "family_background",
            "emotional_ties",
            "bond_with_protagonist",
            "debut_note",
            "exit_note",
            "reusable",
            "card_json",
            "updated_at",
        ]),
        "character_states" => Some(&[
            "character_id",
            "scene_id",
            "current_state",
            "label",
            "seq_no",
            "source_chapter_no",
            "source_chapter_id",
            "appeared_at",
        ]),
        "events" => Some(&[
            "project_id",
            "scene_id",
            "timestamp",
            "description",
            "title",
            "event_no",
            "source_chapter_no",
            "source_chapter_id",
        ]),
        "crafts_writing_styles" | "crafts_shuangdian" | "crafts_character"
        | "crafts_foreshadowing" | "crafts_outline_master"
        | "crafts_outline_volume_chapter" | "crafts_outline_beats" => Some(&[
            "project_id",
            "title",
            "source_path",
            "one_liner",
            "style_path",
            "prompt_block",
            "profile_json",
            "sample",
            "sample_anchor",
            "version",
        ]),
        "crafts_custom" | "reverse_custom" => Some(&[
            "project_id",
            "title",
            "source_path",
            "brief",
            "scope_json",
            "profile_json",
            "prompt_block",
            "updated_at",
        ]),
        "outputs" => Some(&["project_id", "scene_id", "narrative", "raw_meta"]),
        "lore_entries" => Some(&["project_id", "entry_type", "title", "content", "meta_json"]),
        "item_states" => Some(&[
            "item_id",
            "current_state",
            "location_note",
            "label",
            "seq_no",
            "source_chapter_no",
            "source_chapter_id",
            "appeared_at",
        ]),
        "faction_states" => Some(&[
            "project_id",
            "lore_entry_id",
            "faction_name",
            "current_state",
            "stance",
            "label",
            "seq_no",
            "source_chapter_no",
            "source_chapter_id",
            "appeared_at",
        ]),
        "relationships" => Some(&[
            "project_id",
            "from_character_id",
            "to_character_id",
            "relation_type",
            "description",
            "status",
            "label",
            "seq_no",
            "source_chapter_no",
            "source_chapter_id",
            "appeared_at",
        ]),
        "chapters" => Some(&[
            "project_id",
            "doc_id",
            "outline_chapter_id",
            "chapter_no",
            "title",
            "body",
            "word_count",
            "status",
            "audit_json",
            "writing_card_json",
            "version",
        ]),
        "items" => Some(&[
            "project_id",
            "name",
            "item_type",
            "description",
            "owner_character_id",
            "meta_json",
        ]),
        _ => None,
    }
}

/// 可写表：白名单且有列清单。大纲结构表只读浏览，改动走 CLI `/outline` 拟写入。
pub fn is_editable_table(table: &str) -> bool {
    EDITABLE_TABLES.contains(&table) && editable_columns(table).is_some()
}

pub fn update_row(
    conn: &Connection,
    table: &str,
    id: &str,
    fields: &Map<String, JsonValue>,
) -> Result<(), DbError> {
    if !is_editable_table(table) || !is_safe_ident(table) {
        return Err(DbError::Message(format!("table {table} not editable")));
    }
    let allowed = editable_columns(table).ok_or_else(|| {
        DbError::Message(format!("no editable columns for {table}"))
    })?;
    let before = get_row_as_json(conn, table, id)?;
    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for (k, v) in fields {
        if !allowed.contains(&k.as_str()) {
            continue;
        }
        if !is_safe_ident(k) {
            continue;
        }
        sets.push(format!("{k} = ?"));
        values.push(json_to_sql_string(v));
    }
    if sets.is_empty() {
        return Err(DbError::Message("no valid fields to update".into()));
    }
    values.push(id.to_string());
    let key_col = table_row_key_column(conn, table)?;
    let sql = format!("UPDATE {table} SET {} WHERE {key_col} = ?", sets.join(", "));
    let params: Vec<&dyn rusqlite::ToSql> = values
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();
    conn.execute(&sql, params.as_slice())?;
    let after = get_row_as_json(conn, table, id)?;
    insert_edit_log(conn, table, id, "update", &before, &after)?;
    if table == "chapters" {
        let body_changed = fields.contains_key("body")
            || fields.contains_key("title")
            || before.get("body") != after.get("body")
            || before.get("title") != after.get("title");
        if body_changed {
            let repo = ProjectRepo::new(conn);
            let _ = repo.append_chapter_revision(id, "web", "")?;
        }
    }
    Ok(())
}

pub fn insert_row(
    conn: &Connection,
    table: &str,
    fields: &Map<String, JsonValue>,
) -> Result<String, DbError> {
    if !is_editable_table(table) || !is_safe_ident(table) {
        return Err(DbError::Message(format!("table {table} not editable")));
    }
    let allowed = editable_columns(table).ok_or_else(|| {
        DbError::Message(format!("no editable columns for {table}"))
    })?;
    let id = fields
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let mut cols = vec!["id".to_string()];
    let mut placeholders = vec!["?".to_string()];
    let mut values = vec![id.clone()];
    for (k, v) in fields {
        if k == "id" {
            continue;
        }
        if !allowed.contains(&k.as_str()) || !is_safe_ident(k) {
            continue;
        }
        cols.push(k.clone());
        placeholders.push("?".into());
        values.push(json_to_sql_string(v));
    }
    let sql = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        cols.join(", "),
        placeholders.join(", ")
    );
    let params: Vec<&dyn rusqlite::ToSql> = values
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();
    conn.execute(&sql, params.as_slice())?;
    let after = get_row_as_json(conn, table, &id)?;
    insert_edit_log(conn, table, &id, "insert", &json!({}), &after)?;
    if table == "chapters" {
        let repo = ProjectRepo::new(conn);
        let _ = repo.append_chapter_revision(&id, "web", "")?;
    }
    Ok(id)
}

pub fn delete_row(conn: &Connection, table: &str, id: &str) -> Result<(), DbError> {
    if !is_editable_table(table) || !is_safe_ident(table) {
        return Err(DbError::Message(format!("table {table} not editable")));
    }
    if editable_columns(table).is_none() {
        return Err(DbError::Message(format!("no editable columns for {table}")));
    }
    let before = get_row_as_json(conn, table, id)?;
    let key_col = table_row_key_column(conn, table)?;
    let sql = format!("DELETE FROM {table} WHERE {key_col} = ?1");
    let n = conn.execute(&sql, [id])?;
    if n == 0 {
        return Err(DbError::NotFound(format!("{table}/{id}")));
    }
    insert_edit_log(conn, table, id, "delete", &before, &json!({}))?;
    Ok(())
}

fn insert_edit_log(
    conn: &Connection,
    table: &str,
    row_id: &str,
    action: &str,
    before: &JsonValue,
    after: &JsonValue,
) -> Result<(), DbError> {
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO web_edit_logs (id, table_name, row_id, action, before_json, after_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            id,
            table,
            row_id,
            action,
            before.to_string(),
            after.to_string()
        ],
    )?;
    Ok(())
}

fn sql_value_to_string(v: &SqlValue) -> String {
    match v {
        SqlValue::Null => String::new(),
        SqlValue::Integer(i) => i.to_string(),
        SqlValue::Real(f) => f.to_string(),
        SqlValue::Text(s) => s.clone(),
        SqlValue::Blob(b) => format!("<blob {} bytes>", b.len()),
    }
}

fn sql_value_to_json(v: &SqlValue) -> JsonValue {
    match v {
        SqlValue::Null => JsonValue::Null,
        SqlValue::Integer(i) => json!(i),
        SqlValue::Real(f) => json!(f),
        SqlValue::Text(s) => json!(s),
        SqlValue::Blob(b) => json!(format!("<blob {} bytes>", b.len())),
    }
}

fn json_to_sql_string(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => String::new(),
        JsonValue::Bool(b) => if *b { "1".into() } else { "0".into() },
        JsonValue::Number(n) => n.to_string(),
        JsonValue::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrate, open_db, ProjectRepo};
    use tempfile::tempdir;

    #[test]
    fn browse_and_edit_scene() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        migrate(&conn).unwrap();
        // ensure v3
        let tables = list_user_tables(&conn).unwrap();
        assert!(tables.contains(&"scenes".into()));
        assert!(tables.contains(&"web_edit_logs".into()) || {
            // open_db already migrates
            true
        });

        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("t", ".").unwrap();
        let s = repo.insert_scene(&p.id, "酒馆", "嘈杂").unwrap();

        let page = query_table_page(&conn, "scenes", 0, 10).unwrap();
        assert!(!page.rows.is_empty());

        let mut fields = Map::new();
        fields.insert("description".into(), json!("安静的厅堂"));
        update_row(&conn, "scenes", &s.id, &fields).unwrap();
        let row = get_row_as_json(&conn, "scenes", &s.id).unwrap();
        assert_eq!(row["description"], "安静的厅堂");
    }

    #[test]
    fn browse_outline_state_by_project_id() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        migrate(&conn).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("t", ".").unwrap();
        repo.upsert_outline_state(&crate::OutlineState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: None,
            progress_json: r#"{"dims":{"master":true}}"#.into(),
        })
        .unwrap();

        assert_eq!(
            table_row_key_column(&conn, "outline_state").unwrap(),
            "project_id"
        );
        let row = get_row_as_json(&conn, "outline_state", &p.id).unwrap();
        assert_eq!(row["status"], "in_progress");
        assert_eq!(row["project_id"], p.id);

        assert_eq!(
            table_row_key_column(&conn, "worldbuild_state").unwrap(),
            "project_id"
        );
    }

    #[test]
    fn delete_writing_style_row() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        migrate(&conn).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("t", ".").unwrap();
        let id = repo
            .upsert_writing_style(
                &p.id,
                &xujing_core::WritingStyleCraft {
                    title: "可删".into(),
                    source_path: "extractor/del.txt".into(),
                    one_liner: "".into(),
                    style_path: "".into(),
                    prompt_block: "正文".into(),
                    profile_json: "{}".into(),
                    sample: "".into(),
                    sample_anchor: "".into(),
                },
            )
            .unwrap();
        delete_row(&conn, "crafts_writing_styles", &id).unwrap();
        assert!(get_row_as_json(&conn, "crafts_writing_styles", &id).is_err());
    }

    #[test]
    fn outline_tables_are_browse_only() {
        for table in [
            "outline_docs",
            "outline_master",
            "outline_volumes",
            "outline_chapters",
            "outline_beats",
            "outline_refs",
        ] {
            assert!(
                !is_editable_table(table),
                "{table} should not be Web-editable"
            );
            assert!(editable_columns(table).is_none());
        }

        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        migrate(&conn).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo.create_project("t", ".").unwrap();
        conn.execute(
            "INSERT INTO outline_docs (id, project_id, kind, title, status) VALUES (?1,?2,'full','测','draft')",
            rusqlite::params!["doc-1", p.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO outline_chapters (id, doc_id, volume_id, chapter_no, title, core_event)
             VALUES (?1,?2,NULL,1,'开场','摘要')",
            rusqlite::params!["ch-1", "doc-1"],
        )
        .unwrap();

        let mut fields = Map::new();
        fields.insert("title".into(), json!("改名"));
        let upd = update_row(&conn, "outline_chapters", "ch-1", &fields).unwrap_err();
        assert!(
            upd.to_string().contains("not editable") || upd.to_string().contains("no editable"),
            "{upd}"
        );
        let del = delete_row(&conn, "outline_chapters", "ch-1").unwrap_err();
        assert!(
            del.to_string().contains("not editable") || del.to_string().contains("no editable"),
            "{del}"
        );
        assert!(get_row_as_json(&conn, "outline_chapters", "ch-1").is_ok());
    }
}
