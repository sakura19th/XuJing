//! 角色 CRUD 与状态。
use super::*;
use std::collections::HashMap;

impl<'a> ProjectRepo<'a> {

    pub fn insert_character(
        &self,
        project_id: &str,
        name: &str,
        role: &str,
        description: &str,
    ) -> Result<Character, DbError> {
        self.insert_character_ex(project_id, name, role, description, false)
    }


    pub fn insert_character_ex(
        &self,
        project_id: &str,
        name: &str,
        role: &str,
        description: &str,
        is_placeholder: bool,
    ) -> Result<Character, DbError> {
        self.insert_character_full(
            project_id,
            name,
            role,
            description,
            is_placeholder,
            &serde_json::json!({}),
        )
    }


    /// 插入角色；`payload` 可含人物卡加列（仅非空写入）。
    pub fn insert_character_full(
        &self,
        project_id: &str,
        name: &str,
        role: &str,
        description: &str,
        is_placeholder: bool,
        payload: &serde_json::Value,
    ) -> Result<Character, DbError> {
        use crate::character_card::{payload_reusable, payload_str};
        let id = Uuid::new_v4().to_string();
        let ph = if is_placeholder { 1 } else { 0 };
        let reusable = if payload_reusable(payload).unwrap_or(false) {
            1
        } else {
            0
        };
        let g = |k: &str| payload_str(payload, k).unwrap_or("");
        self.conn.execute(
            r#"INSERT INTO characters (
                id, project_id, name, role, description, is_placeholder,
                role_type, age_span, surface_identity, hidden_identity,
                tag_identity, tag_personality, tag_ability,
                contrast_surface, contrast_truth, contrast_reveal,
                core_trauma, bottom_line, growth_arc,
                primary_drive, secondary_drive, function_type, antagonist_level, core_threat,
                appearance, voice_catchphrase, voice_samples, signature_gesture, signature_prop, image_notes,
                family_background, emotional_ties, bond_with_protagonist,
                debut_note, exit_note, reusable, card_json, updated_at
            ) VALUES (
                ?1,?2,?3,?4,?5,?6,
                ?7,?8,?9,?10,
                ?11,?12,?13,
                ?14,?15,?16,
                ?17,?18,?19,
                ?20,?21,?22,?23,?24,
                ?25,?26,?27,?28,?29,?30,
                ?31,?32,?33,
                ?34,?35,?36,?37, datetime('now')
            )"#,
            rusqlite::params![
                id,
                project_id,
                name,
                role,
                description,
                ph,
                g("role_type"),
                g("age_span"),
                g("surface_identity"),
                g("hidden_identity"),
                g("tag_identity"),
                g("tag_personality"),
                g("tag_ability"),
                g("contrast_surface"),
                g("contrast_truth"),
                g("contrast_reveal"),
                g("core_trauma"),
                g("bottom_line"),
                g("growth_arc"),
                g("primary_drive"),
                g("secondary_drive"),
                g("function_type"),
                g("antagonist_level"),
                g("core_threat"),
                g("appearance"),
                g("voice_catchphrase"),
                g("voice_samples"),
                g("signature_gesture"),
                g("signature_prop"),
                g("image_notes"),
                g("family_background"),
                g("emotional_ties"),
                g("bond_with_protagonist"),
                g("debut_note"),
                g("exit_note"),
                reusable,
                payload_str(payload, "card_json").unwrap_or("{}"),
            ],
        )?;
        self.get_character_by_id(&id)?
            .ok_or_else(|| DbError::NotFound(format!("character {id}")))
    }


    pub fn get_character_by_id(&self, id: &str) -> Result<Option<Character>, DbError> {
        let sql = format!("SELECT {CHARACTER_SELECT_COLS} FROM characters WHERE id = ?1 LIMIT 1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map([id], map_character_row)?;
        Ok(rows.next().transpose()?)
    }


    /// 按 payload 部分更新已有角色行（未出现的字段保持原值）。
    pub fn apply_character_card_patch(
        &self,
        character_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        use crate::character_card::{payload_reusable, payload_str, CARD_TEXT_COLUMNS};
        let mut sets: Vec<String> = Vec::new();
        let mut vals: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

        if let Some(name) = payload_str(payload, "name") {
            sets.push("name = ?".into());
            vals.push(Box::new(name.to_string()));
        }
        if let Some(role) = payload.get("role").and_then(|v| v.as_str()) {
            // role 允许显式清空为 ""
            sets.push("role = ?".into());
            vals.push(Box::new(role.to_string()));
        }
        if let Some(description) = payload.get("description").and_then(|v| v.as_str()) {
            sets.push("description = ?".into());
            vals.push(Box::new(description.to_string()));
        }
        for col in CARD_TEXT_COLUMNS {
            if *col == "card_json" {
                if let Some(v) = payload.get("card_json") {
                    let s = if v.is_string() {
                        v.as_str().unwrap_or("{}").to_string()
                    } else {
                        v.to_string()
                    };
                    sets.push(format!("{col} = ?"));
                    vals.push(Box::new(s));
                }
                continue;
            }
            if let Some(s) = payload_str(payload, col) {
                sets.push(format!("{col} = ?"));
                vals.push(Box::new(s.to_string()));
            }
        }
        if let Some(r) = payload_reusable(payload) {
            sets.push("reusable = ?".into());
            vals.push(Box::new(if r { 1i64 } else { 0i64 }));
        }
        if sets.is_empty() {
            return Ok(());
        }
        sets.push("is_placeholder = 0".into());
        sets.push("updated_at = datetime('now')".into());
        let sql = format!(
            "UPDATE characters SET {} WHERE id = ?",
            sets.join(", ")
        );
        vals.push(Box::new(character_id.to_string()));
        let params: Vec<&dyn rusqlite::types::ToSql> = vals.iter().map(|v| v.as_ref()).collect();
        self.conn.execute(&sql, params.as_slice())?;
        Ok(())
    }


    pub fn list_characters(&self, project_id: &str) -> Result<Vec<Character>, DbError> {
        let sql = format!(
            "SELECT {CHARACTER_SELECT_COLS} FROM characters WHERE project_id = ?1 ORDER BY COALESCE(sort_order,0), created_at"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([project_id], map_character_row)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    pub fn list_characters_with_state(
        &self,
        project_id: &str,
    ) -> Result<Vec<CharacterWithState>, DbError> {
        self.list_characters_with_state_before(project_id, None)
    }


    /// 人物 + 状态快照。`before_chapter_no=Some(N)` 时只取 `source_chapter_no < N`
    ///（NULL/0 视为开书前状态，可保留）；用于重写前章时避免把后续章更新泄漏进上下文。
    pub fn list_characters_with_state_before(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
    ) -> Result<Vec<CharacterWithState>, DbError> {
        let chars = self.list_characters(project_id)?;
        if chars.is_empty() {
            return Ok(Vec::new());
        }

        // 一次拉出每个角色最新状态，避免 N+1。
        let mut state_by_char: HashMap<String, (String, Option<String>, String, Option<i64>)> =
            HashMap::new();
        let sql = if before_chapter_no.is_some() {
            "SELECT cs.character_id, cs.current_state, cs.scene_id, COALESCE(cs.label,''), cs.source_chapter_no
             FROM character_states cs
             INNER JOIN (
               SELECT character_id, MAX(seq_no) AS mx
               FROM character_states
               WHERE character_id IN (
                 SELECT id FROM characters WHERE project_id = ?1
               )
                 AND (source_chapter_no IS NULL OR source_chapter_no = 0
                      OR source_chapter_no < ?2)
               GROUP BY character_id
             ) t ON cs.character_id = t.character_id AND cs.seq_no = t.mx"
        } else {
            "SELECT cs.character_id, cs.current_state, cs.scene_id, COALESCE(cs.label,''), cs.source_chapter_no
             FROM character_states cs
             INNER JOIN (
               SELECT character_id, MAX(seq_no) AS mx
               FROM character_states
               WHERE character_id IN (
                 SELECT id FROM characters WHERE project_id = ?1
               )
               GROUP BY character_id
             ) t ON cs.character_id = t.character_id AND cs.seq_no = t.mx"
        };
        {
            let mut stmt = self.conn.prepare(sql)?;
            if let Some(before) = before_chapter_no {
                let mapped = stmt.query_map(rusqlite::params![project_id, before], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })?;
                for row in mapped {
                    let (cid, state, scene_id, label, src) = row?;
                    state_by_char.insert(cid, (state, scene_id, label, src));
                }
            } else {
                let mapped = stmt.query_map([project_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })?;
                for row in mapped {
                    let (cid, state, scene_id, label, src) = row?;
                    state_by_char.insert(cid, (state, scene_id, label, src));
                }
            }
        }

        let mut out = Vec::with_capacity(chars.len());
        for c in chars {
            let (state, scene_id, label, source_chapter_no) = state_by_char
                .remove(&c.id)
                .unwrap_or_else(|| (String::new(), None, String::new(), None));
            out.push(CharacterWithState {
                character: c,
                current_state: state,
                scene_id,
                label,
                source_chapter_no,
            });
        }
        Ok(out)
    }


    pub fn find_character_by_name(
        &self,
        project_id: &str,
        name: &str,
    ) -> Result<Option<Character>, DbError> {
        let sql = format!(
            "SELECT {CHARACTER_SELECT_COLS} FROM characters WHERE project_id = ?1 AND name = ?2 LIMIT 1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map(rusqlite::params![project_id, name], map_character_row)?;
        Ok(rows.next().transpose()?)
    }


    pub fn upsert_character(
        &self,
        project_id: &str,
        name: &str,
        role: Option<&str>,
        description: Option<&str>,
        id: Option<&str>,
    ) -> Result<Character, DbError> {
        let mut payload = serde_json::json!({ "name": name });
        if let Some(r) = role {
            payload["role"] = serde_json::Value::String(r.to_string());
        }
        if let Some(d) = description {
            payload["description"] = serde_json::Value::String(d.to_string());
        }
        if let Some(id) = id {
            payload["id"] = serde_json::Value::String(id.to_string());
        }
        self.upsert_character_from_payload(project_id, &payload)
    }


    /// 完整人物卡 upsert：payload 含 name（或 character）及任意加列；未传字段保持原值。
    /// 仅有 `id` 时也可部分更新（不必带 name）。
    pub fn upsert_character_from_payload(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<Character, DbError> {
        use crate::character_card::{normalize_character_payload, payload_str};
        let (payload, _alias_warnings) = normalize_character_payload(payload);
        let payload = &payload;
        let name_opt = payload_str(payload, "name").or_else(|| payload_str(payload, "character"));
        let role = payload
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let description = payload
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if let Some(id) = payload_str(payload, "id").or_else(|| payload_str(payload, "character_id")) {
            let mut patch = payload.clone();
            if let Some(obj) = patch.as_object_mut() {
                if let Some(name) = name_opt {
                    obj.insert("name".into(), serde_json::Value::String(name.to_string()));
                }
            }
            self.apply_character_card_patch(id, &patch)?;
            return self
                .get_character_by_id(id)?
                .ok_or_else(|| DbError::NotFound(format!("character {id}")));
        }

        let name = name_opt.ok_or_else(|| DbError::NotFound("character name".into()))?;

        if let Some(existing) = self.find_character_by_name(project_id, name)? {
            let mut patch = payload.clone();
            if let Some(obj) = patch.as_object_mut() {
                if payload.get("role").is_none() {
                    obj.remove("role");
                }
                if payload.get("description").is_none() {
                    obj.remove("description");
                }
            }
            self.apply_character_card_patch(&existing.id, &patch)?;
            return self
                .get_character_by_id(&existing.id)?
                .ok_or_else(|| DbError::NotFound(format!("character {}", existing.id)));
        }

        if let Some(ph) = self
            .list_characters(project_id)?
            .into_iter()
            .find(|c| c.is_placeholder)
        {
            let mut patch = payload.clone();
            if let Some(obj) = patch.as_object_mut() {
                obj.insert("name".into(), serde_json::Value::String(name.to_string()));
                if payload.get("role").is_none() {
                    obj.insert("role".into(), serde_json::Value::String(role.to_string()));
                }
                if payload.get("description").is_none() {
                    obj.insert(
                        "description".into(),
                        serde_json::Value::String(description.to_string()),
                    );
                }
            }
            self.apply_character_card_patch(&ph.id, &patch)?;
            return self
                .get_character_by_id(&ph.id)?
                .ok_or_else(|| DbError::NotFound(format!("character {}", ph.id)));
        }

        self.insert_character_full(project_id, name, role, description, false, payload)
    }


    /// 追加角色状态历史（不再覆盖最新行）。若与当前快照正文相同则跳过（返回 Ok(false)）。
    pub fn append_character_state(
        &self,
        character_id: &str,
        scene_id: Option<&str>,
        current_state: &str,
        label: &str,
        source_chapter_no: Option<i64>,
        source_chapter_id: Option<&str>,
        appeared_at: Option<&str>,
    ) -> Result<bool, DbError> {
        let latest: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT current_state, COALESCE(label,'') FROM character_states
                 WHERE character_id=?1 ORDER BY seq_no DESC, updated_at DESC LIMIT 1",
                [character_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        if let Some((prev_state, _)) = &latest {
            if prev_state.trim() == current_state.trim() {
                return Ok(false);
            }
        }
        let next_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq_no), 0) + 1 FROM character_states WHERE character_id=?1",
                [character_id],
                |row| row.get(0),
            )
            .unwrap_or(1);
        let id = Uuid::new_v4().to_string();
        let appeared = if let Some(s) = appeared_at.filter(|s| !s.is_empty()) {
            s.to_string()
        } else {
            self.conn
                .query_row("SELECT datetime('now')", [], |row| row.get::<_, String>(0))
                .unwrap_or_default()
        };
        self.conn.execute(
            "INSERT INTO character_states (
                id, character_id, scene_id, current_state, seq_no, label,
                source_chapter_no, source_chapter_id, appeared_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,datetime('now'))",
            rusqlite::params![
                id,
                character_id,
                scene_id,
                current_state,
                next_seq,
                label,
                source_chapter_no,
                source_chapter_id,
                appeared,
            ],
        )?;
        Ok(true)
    }


    pub fn upsert_character_state(
        &self,
        character_id: &str,
        scene_id: Option<&str>,
        current_state: &str,
    ) -> Result<(), DbError> {
        let _ = self.append_character_state(
            character_id,
            scene_id,
            current_state,
            "",
            None,
            None,
            None,
        )?;
        Ok(())
    }

}
