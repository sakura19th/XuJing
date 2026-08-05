//! world_upsert
use super::*;

impl ProjectRepo<'_> {

    pub(super) fn upsert_item(&self, project_id: &str, payload: &serde_json::Value) -> Result<String, DbError> {
        let name = payload_str(payload, &["name"])
            .ok_or_else(|| DbError::Message("item 缺少 name".into()))?
            .to_string();
        let item_type = payload_str(payload, &["item_type"]).unwrap_or("").to_string();
        let description = payload_str(payload, &["description"]).unwrap_or("").to_string();
        let owner = payload_str(payload, &["owner_character_id"]).map(|s| s.to_string());
        let meta = payload
            .get("meta_json")
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("{}").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "{}".into());

        if let Some(existing) = self.find_item_by_name(project_id, &name)? {
            self.conn.execute(
                "UPDATE items SET item_type=?1, description=?2, owner_character_id=?3, meta_json=?4
                 WHERE id=?5",
                rusqlite::params![item_type, description, owner, meta, existing.id],
            )?;
            Ok(existing.id)
        } else {
            let id = payload_str(payload, &["id"])
                .map(|s| s.to_string())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            self.conn.execute(
                "INSERT INTO items (id, project_id, name, item_type, description, owner_character_id, meta_json)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)",
                rusqlite::params![id, project_id, name, item_type, description, owner, meta],
            )?;
            Ok(id)
        }
    }

    pub(super) fn upsert_item_state(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let item_id = if let Some(id) = payload_str(payload, &["item_id"]) {
            id.to_string()
        } else if let Some(name) = payload_str(payload, &["name", "item_name"]) {
            self.find_item_by_name(project_id, name)?
                .map(|i| i.id)
                .ok_or_else(|| DbError::NotFound(format!("item {name}")))?
        } else {
            return Err(DbError::Message("item_state 缺少 item_id/name".into()));
        };
        let state = payload_str(payload, &["current_state", "state"]).unwrap_or("");
        let loc = payload_str(payload, &["location_note"]).unwrap_or("");
        let fingerprint = format!("{state}\n{loc}");
        let latest: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT current_state || char(10) || COALESCE(location_note,''), COALESCE(label,'')
                 FROM item_states WHERE item_id=?1
                 ORDER BY seq_no DESC, updated_at DESC LIMIT 1",
                [&item_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        if let Some((prev, _)) = &latest {
            if prev.trim() == fingerprint.trim() {
                return Err(DbError::Message("与已入库一致，跳过".into()));
            }
        }
        let item_name: String = self
            .conn
            .query_row(
                "SELECT name FROM items WHERE id=?1",
                [&item_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| item_id.clone());
        let (ch_no, ch_id) = resolve_source_chapter_meta(self, project_id, payload);
        let label = payload_str(payload, &["label"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                let summary = truncate_chars(state, 20);
                match ch_no {
                    Some(n) if n > 0 => format!("第{n}章后 · {item_name} · {summary}"),
                    _ => format!("物品 · {item_name} · {summary}"),
                }
            });
        let next_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq_no), 0) + 1 FROM item_states WHERE item_id=?1",
                [&item_id],
                |row| row.get(0),
            )
            .unwrap_or(1);
        let appeared = payload_str(payload, &["appeared_at"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                self.conn
                    .query_row("SELECT datetime('now')", [], |row| row.get::<_, String>(0))
                    .unwrap_or_default()
            });
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO item_states (
                id, item_id, current_state, location_note, seq_no, label,
                source_chapter_no, source_chapter_id, appeared_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,datetime('now'))",
            rusqlite::params![
                id,
                item_id,
                state,
                loc,
                next_seq,
                label,
                ch_no,
                ch_id,
                appeared,
            ],
        )?;
        Ok(())
    }

    pub(super) fn upsert_faction_state(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let name = payload_str(payload, &["faction_name", "name"])
            .unwrap_or("")
            .to_string();
        let lore_id = payload_str(payload, &["lore_entry_id"]).map(|s| s.to_string());
        let state = payload_str(payload, &["current_state", "state"])
            .unwrap_or("")
            .to_string();
        let stance = payload_str(payload, &["stance"]).unwrap_or("").to_string();
        if name.is_empty() && lore_id.is_none() {
            return Err(DbError::Message(
                "faction_state 需要 faction_name 或 lore_entry_id".into(),
            ));
        }
        let fingerprint = format!("{state}\n{stance}");
        let latest: Option<String> = if let Some(ref lid) = lore_id {
            self.conn
                .query_row(
                    "SELECT current_state || char(10) || COALESCE(stance,'') FROM faction_states
                     WHERE project_id=?1 AND lore_entry_id=?2
                     ORDER BY seq_no DESC, updated_at DESC LIMIT 1",
                    rusqlite::params![project_id, lid],
                    |row| row.get(0),
                )
                .ok()
        } else {
            self.conn
                .query_row(
                    "SELECT current_state || char(10) || COALESCE(stance,'') FROM faction_states
                     WHERE project_id=?1 AND faction_name=?2
                     ORDER BY seq_no DESC, updated_at DESC LIMIT 1",
                    rusqlite::params![project_id, name],
                    |row| row.get(0),
                )
                .ok()
        };
        if let Some(prev) = &latest {
            if prev.trim() == fingerprint.trim() {
                return Err(DbError::Message("与已入库一致，跳过".into()));
            }
        }
        let display = if name.is_empty() {
            lore_id.clone().unwrap_or_default()
        } else {
            name.clone()
        };
        let (ch_no, ch_id) = resolve_source_chapter_meta(self, project_id, payload);
        let label = payload_str(payload, &["label"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                let summary = truncate_chars(&state, 20);
                match ch_no {
                    Some(n) if n > 0 => format!("第{n}章后 · {display} · {summary}"),
                    _ => format!("势力 · {display} · {summary}"),
                }
            });
        let next_seq: i64 = if let Some(ref lid) = lore_id {
            self.conn
                .query_row(
                    "SELECT COALESCE(MAX(seq_no), 0) + 1 FROM faction_states
                     WHERE project_id=?1 AND lore_entry_id=?2",
                    rusqlite::params![project_id, lid],
                    |row| row.get(0),
                )
                .unwrap_or(1)
        } else {
            self.conn
                .query_row(
                    "SELECT COALESCE(MAX(seq_no), 0) + 1 FROM faction_states
                     WHERE project_id=?1 AND faction_name=?2",
                    rusqlite::params![project_id, name],
                    |row| row.get(0),
                )
                .unwrap_or(1)
        };
        let appeared = payload_str(payload, &["appeared_at"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                self.conn
                    .query_row("SELECT datetime('now')", [], |row| row.get::<_, String>(0))
                    .unwrap_or_default()
            });
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO faction_states (
                id, project_id, lore_entry_id, faction_name, current_state, stance,
                seq_no, label, source_chapter_no, source_chapter_id, appeared_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,datetime('now'))",
            rusqlite::params![
                id,
                project_id,
                lore_id,
                name,
                state,
                stance,
                next_seq,
                label,
                ch_no,
                ch_id,
                appeared,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn upsert_relationship(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let from = resolve_char_ref(
            self,
            project_id,
            payload,
            &["from_character_id", "from_name", "from_character", "from"],
        )?;
        let to = resolve_char_ref(
            self,
            project_id,
            payload,
            &["to_character_id", "to_name", "to_character", "to"],
        )?;
        let rel_type = payload_str(payload, &["relation_type"]).unwrap_or("").to_string();
        let desc = payload_str(payload, &["description"]).unwrap_or("").to_string();
        let status = payload_str(payload, &["status"]).unwrap_or("active").to_string();
        let fingerprint = format!("{desc}\n{status}");
        let latest: Option<String> = self
            .conn
            .query_row(
                "SELECT COALESCE(description,'') || char(10) || COALESCE(status,'')
                 FROM relationships WHERE project_id=?1 AND from_character_id=?2
                   AND to_character_id=?3 AND relation_type=?4
                 ORDER BY seq_no DESC, updated_at DESC LIMIT 1",
                rusqlite::params![project_id, from, to, rel_type],
                |row| row.get(0),
            )
            .ok();
        if let Some(prev) = &latest {
            if prev.trim() == fingerprint.trim() {
                return Err(DbError::Message("与已入库一致，跳过".into()));
            }
        }
        let from_name: String = self
            .conn
            .query_row(
                "SELECT name FROM characters WHERE id=?1",
                [&from],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| from.clone());
        let to_name: String = self
            .conn
            .query_row(
                "SELECT name FROM characters WHERE id=?1",
                [&to],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| to.clone());
        let (ch_no, ch_id) = resolve_source_chapter_meta(self, project_id, payload);
        let label = payload_str(payload, &["label"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| match ch_no {
                Some(n) if n > 0 => {
                    format!("第{n}章 · {from_name}→{to_name} · {rel_type}")
                }
                _ => format!("{from_name}→{to_name} · {rel_type}"),
            });
        let next_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq_no), 0) + 1 FROM relationships
                 WHERE project_id=?1 AND from_character_id=?2 AND to_character_id=?3
                   AND relation_type=?4",
                rusqlite::params![project_id, from, to, rel_type],
                |row| row.get(0),
            )
            .unwrap_or(1);
        let appeared = payload_str(payload, &["appeared_at"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                self.conn
                    .query_row("SELECT datetime('now')", [], |row| row.get::<_, String>(0))
                    .unwrap_or_default()
            });
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO relationships (
                id, project_id, from_character_id, to_character_id, relation_type,
                description, status, seq_no, label, source_chapter_no, source_chapter_id,
                appeared_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,datetime('now'))",
            rusqlite::params![
                id,
                project_id,
                from,
                to,
                rel_type,
                desc,
                status,
                next_seq,
                label,
                ch_no,
                ch_id,
                appeared,
            ],
        )?;
        Ok(())
    }
}
