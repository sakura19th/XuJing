//! Maintain 写回：update / delete / merge + 可选删前快照。

use crate::maintain_write_block::maintain_changes_need_snapshot;
use crate::{DbError, ProjectRepo};
use std::path::Path;
use uuid::Uuid;
use xujing_core::{
    PendingWriteback, StateChange, WorldSnapshotStore, WritebackError, WritebackResult,
};

fn payload_str<'a>(payload: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = payload.get(*k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

impl ProjectRepo<'_> {
    /// 维护写回。若含 delete/merge 且提供 xujing_dir + world_db，先打快照。
    pub fn commit_maintain_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
        default_scene_id: Option<&str>,
        xujing_dir: Option<&Path>,
        world_db: Option<&Path>,
    ) -> Result<WritebackResult, WritebackError> {
        let mut warnings = Vec::new();
        if maintain_changes_need_snapshot(&pending.state_changes) {
            if let (Some(xj), Some(db)) = (xujing_dir, world_db) {
                match WorldSnapshotStore::new(xj) {
                    Ok(store) => match store.save_from_db(db) {
                        Ok(info) => {
                            warnings.push(format!("已快照 {}", info.id));
                        }
                        Err(e) => {
                            return Err(WritebackError::Commit(format!("删前快照失败: {e}")));
                        }
                    },
                    Err(e) => {
                        return Err(WritebackError::Commit(format!("快照目录失败: {e}")));
                    }
                }
            } else {
                warnings.push("含 delete/merge 但未提供库路径，跳过快照".into());
            }
        }

        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;

        let (applied, skipped, mut more_warnings) = {
            let repo = ProjectRepo::new(&tx);
            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut w = Vec::new();
            for change in &pending.state_changes.changes {
                match repo.apply_maintain_change(project_id, change, default_scene_id) {
                    Ok(true) => applied += 1,
                    Ok(false) => {
                        skipped += 1;
                        w.push(format!(
                            "跳过未知动作 {}/{}: {}",
                            change.entity, change.action, change.summary
                        ));
                    }
                    Err(e) => {
                        skipped += 1;
                        w.push(format!(
                            "跳过失败 {}/{}: {e}",
                            change.entity, change.action
                        ));
                    }
                }
            }
            (applied, skipped, w)
        };

        tx.commit()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;
        pending.committed = true;
        warnings.append(&mut more_warnings);

        Ok(WritebackResult {
            output_id: String::new(),
            applied,
            skipped,
            warnings,
        })
    }

    pub fn apply_maintain_change(
        &self,
        project_id: &str,
        change: &StateChange,
        _default_scene_id: Option<&str>,
    ) -> Result<bool, DbError> {
        let entity = change.entity.to_ascii_lowercase();
        let action = change.action.to_ascii_lowercase();
        match action.as_str() {
            "update" | "upsert" => self.maintain_update(project_id, &entity, &change.payload),
            "delete" => self.maintain_delete(project_id, &entity, &change.payload),
            "merge" => self.maintain_merge(project_id, &entity, &change.payload),
            _ => Ok(false),
        }
    }

    fn maintain_update(
        &self,
        project_id: &str,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<bool, DbError> {
        match entity {
            "lore_entry" => {
                let id = payload_str(payload, &["id"]);
                let title = payload_str(payload, &["title"]);
                let entry_type = payload_str(payload, &["entry_type", "type"]);
                let content = payload_str(payload, &["content"]);
                let meta = payload_str(payload, &["meta_json"]).unwrap_or("{}");

                if let Some(id) = id {
                    let mut sets = Vec::new();
                    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
                    if let Some(t) = entry_type {
                        sets.push("entry_type=?");
                        params.push(Box::new(t.to_string()));
                    }
                    if let Some(t) = title {
                        sets.push("title=?");
                        params.push(Box::new(t.to_string()));
                    }
                    if let Some(c) = content {
                        sets.push("content=?");
                        params.push(Box::new(c.to_string()));
                    }
                    if payload.get("meta_json").is_some() {
                        sets.push("meta_json=?");
                        params.push(Box::new(meta.to_string()));
                    }
                    if sets.is_empty() {
                        return Err(DbError::Message("lore_entry update 无字段".into()));
                    }
                    sets.push("updated_at=datetime('now')");
                    let sql = format!(
                        "UPDATE lore_entries SET {} WHERE id=? AND project_id=?",
                        sets.join(", ")
                    );
                    params.push(Box::new(id.to_string()));
                    params.push(Box::new(project_id.to_string()));
                    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
                    let n = self.conn.execute(&sql, refs.as_slice())?;
                    if n == 0 {
                        return Err(DbError::NotFound(format!("lore_entry {id}")));
                    }
                    return Ok(true);
                }

                let entry_type = entry_type.unwrap_or("background");
                let title = title.ok_or_else(|| DbError::Message("lore_entry 缺 title".into()))?;
                let content = content.unwrap_or("");
                self.upsert_lore_entry(project_id, entry_type, title, content, meta)?;
                Ok(true)
            }
            "character" => {
                self.upsert_character_from_payload(project_id, payload)?;
                Ok(true)
            }
            "scene" => {
                let name = payload_str(payload, &["name"]);
                let id = payload_str(payload, &["id"]);
                let description = payload_str(payload, &["description"]).unwrap_or("");
                if let Some(id) = id {
                    if let Some(n) = name {
                        self.conn.execute(
                            "UPDATE scenes SET name=?1, description=?2 WHERE id=?3 AND project_id=?4",
                            rusqlite::params![n, description, id, project_id],
                        )?;
                    } else {
                        self.update_scene_description(id, description)?;
                    }
                    return Ok(true);
                }
                let name = name.ok_or_else(|| DbError::Message("scene 缺 name".into()))?;
                self.upsert_scene(project_id, name, description, None)?;
                Ok(true)
            }
            "event" => {
                let id = payload_str(payload, &["id"])
                    .ok_or_else(|| DbError::Message("event update 需要 id".into()))?;
                let desc = payload_str(payload, &["description"]);
                let title = payload_str(payload, &["title"]);
                let mut sets = Vec::new();
                let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
                if let Some(d) = desc {
                    sets.push("description=?");
                    params.push(Box::new(d.to_string()));
                }
                if let Some(t) = title {
                    sets.push("title=?");
                    params.push(Box::new(t.to_string()));
                }
                if sets.is_empty() {
                    return Err(DbError::Message("event update 无字段".into()));
                }
                let sql = format!(
                    "UPDATE events SET {} WHERE id=? AND project_id=?",
                    sets.join(", ")
                );
                params.push(Box::new(id.to_string()));
                params.push(Box::new(project_id.to_string()));
                let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
                let n = self.conn.execute(&sql, refs.as_slice())?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("event {id}")));
                }
                Ok(true)
            }
            "item" => {
                let name = payload_str(payload, &["name"]);
                let id = payload_str(payload, &["id"]);
                let item_type = payload_str(payload, &["item_type", "type"]).unwrap_or("");
                let description = payload_str(payload, &["description"]).unwrap_or("");
                let owner = payload_str(payload, &["owner", "owner_character_id"]);
                if let Some(id) = id {
                    self.conn.execute(
                        "UPDATE items SET name=COALESCE(NULLIF(?1,''), name),
                           item_type=COALESCE(NULLIF(?2,''), item_type),
                           description=COALESCE(NULLIF(?3,''), description),
                           owner_character_id=COALESCE(?4, owner_character_id)
                         WHERE id=?5 AND project_id=?6",
                        rusqlite::params![
                            name.unwrap_or(""),
                            item_type,
                            description,
                            owner,
                            id,
                            project_id
                        ],
                    )?;
                    return Ok(true);
                }
                let name = name.ok_or_else(|| DbError::Message("item 缺 name".into()))?;
                let new_id = Uuid::new_v4().to_string();
                self.conn.execute(
                    "INSERT INTO items (id, project_id, name, item_type, description, owner_character_id)
                     VALUES (?1,?2,?3,?4,?5,?6)",
                    rusqlite::params![new_id, project_id, name, item_type, description, owner],
                )?;
                Ok(true)
            }
            "item_state" => {
                let item_id = if let Some(id) = payload_str(payload, &["item_id", "id"]) {
                    id.to_string()
                } else if let Some(name) = payload_str(payload, &["name", "item_name"]) {
                    self.find_item_id_by_name(project_id, name)?
                } else {
                    return Err(DbError::Message("item_state 缺 item_id/name".into()));
                };
                let state = payload_str(payload, &["current_state", "state"]).unwrap_or("");
                let loc = payload_str(payload, &["location_note"]).unwrap_or("");
                let id = Uuid::new_v4().to_string();
                self.conn.execute(
                    "INSERT INTO item_states (id, item_id, current_state, location_note, seq_no, label, appeared_at)
                     VALUES (?1,?2,?3,?4,1,'',datetime('now'))",
                    rusqlite::params![id, item_id, state, loc],
                )?;
                Ok(true)
            }
            "faction_state" => {
                let id = payload_str(payload, &["id"]);
                let name = payload_str(payload, &["faction_name", "name"]).unwrap_or("");
                let state = payload_str(payload, &["current_state", "state"]).unwrap_or("");
                let stance = payload_str(payload, &["stance"]).unwrap_or("");
                let lore_id = payload_str(payload, &["lore_entry_id"]);
                if let Some(id) = id {
                    self.conn.execute(
                        "UPDATE faction_states SET
                           faction_name=COALESCE(NULLIF(?1,''), faction_name),
                           current_state=COALESCE(NULLIF(?2,''), current_state),
                           stance=COALESCE(NULLIF(?3,''), stance),
                           lore_entry_id=COALESCE(?4, lore_entry_id),
                           updated_at=datetime('now')
                         WHERE id=?5 AND project_id=?6",
                        rusqlite::params![name, state, stance, lore_id, id, project_id],
                    )?;
                    return Ok(true);
                }
                let new_id = Uuid::new_v4().to_string();
                self.conn.execute(
                    "INSERT INTO faction_states (
                        id, project_id, lore_entry_id, faction_name, current_state, stance, seq_no, label, appeared_at
                     ) VALUES (?1,?2,?3,?4,?5,?6,1,'',datetime('now'))",
                    rusqlite::params![new_id, project_id, lore_id, name, state, stance],
                )?;
                Ok(true)
            }
            "relationship" => {
                let id = payload_str(payload, &["id"])
                    .ok_or_else(|| DbError::Message("relationship update 需要 id".into()))?;
                let desc = payload_str(payload, &["description"]);
                let rel = payload_str(payload, &["relation_type", "rel_type"]);
                let status = payload_str(payload, &["status"]);
                let mut sets = Vec::new();
                let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
                if let Some(d) = desc {
                    sets.push("description=?");
                    params.push(Box::new(d.to_string()));
                }
                if let Some(r) = rel {
                    sets.push("relation_type=?");
                    params.push(Box::new(r.to_string()));
                }
                if let Some(s) = status {
                    sets.push("status=?");
                    params.push(Box::new(s.to_string()));
                }
                if sets.is_empty() {
                    return Err(DbError::Message("relationship update 无字段".into()));
                }
                sets.push("updated_at=datetime('now')");
                let sql = format!(
                    "UPDATE relationships SET {} WHERE id=? AND project_id=?",
                    sets.join(", ")
                );
                params.push(Box::new(id.to_string()));
                params.push(Box::new(project_id.to_string()));
                let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
                self.conn.execute(&sql, refs.as_slice())?;
                Ok(true)
            }
            "outline_ref" => {
                let id = payload_str(payload, &["id"])
                    .ok_or_else(|| DbError::Message("outline_ref update 需要 id".into()))?;
                let note = payload_str(payload, &["note"]);
                let status = payload_str(payload, &["conflict_status"]);
                let mut sets = Vec::new();
                let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
                if let Some(n) = note {
                    sets.push("note=?");
                    params.push(Box::new(n.to_string()));
                }
                if let Some(s) = status {
                    sets.push("conflict_status=?");
                    params.push(Box::new(s.to_string()));
                }
                if sets.is_empty() {
                    return Err(DbError::Message("outline_ref update 无字段".into()));
                }
                sets.push("updated_at=datetime('now')");
                let sql = format!("UPDATE outline_refs SET {} WHERE id=?", sets.join(", "));
                params.push(Box::new(id.to_string()));
                let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
                self.conn.execute(&sql, refs.as_slice())?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn maintain_delete(
        &self,
        project_id: &str,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<bool, DbError> {
        let id = self.resolve_entity_id(project_id, entity, payload)?;
        match entity {
            "character" => {
                self.conn.execute(
                    "DELETE FROM relationships WHERE project_id=?1
                     AND (from_character_id=?2 OR to_character_id=?2)",
                    rusqlite::params![project_id, id],
                )?;
                self.conn.execute(
                    "DELETE FROM character_states WHERE character_id=?1",
                    [&id],
                )?;
                self.delete_outline_refs_to(project_id, &["characters", "character"], &id)?;
                self.rewrite_cast_ids_remove(project_id, &id)?;
                let n = self.conn.execute(
                    "DELETE FROM characters WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("character {id}")));
                }
                Ok(true)
            }
            "lore_entry" => {
                self.conn.execute(
                    "UPDATE faction_states SET lore_entry_id=NULL
                     WHERE project_id=?1 AND lore_entry_id=?2",
                    rusqlite::params![project_id, id],
                )?;
                self.delete_outline_refs_to(project_id, &["lore_entries", "lore_entry"], &id)?;
                self.rewrite_lore_ref_ids_remove(project_id, &id)?;
                let n = self.conn.execute(
                    "DELETE FROM lore_entries WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("lore_entry {id}")));
                }
                Ok(true)
            }
            "scene" => {
                self.conn.execute(
                    "UPDATE events SET scene_id=NULL WHERE project_id=?1 AND scene_id=?2",
                    rusqlite::params![project_id, id],
                )?;
                self.conn.execute(
                    "UPDATE character_states SET scene_id=NULL WHERE scene_id=?1",
                    [&id],
                )?;
                self.delete_outline_refs_to(project_id, &["scenes", "scene"], &id)?;
                let n = self.conn.execute(
                    "DELETE FROM scenes WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("scene {id}")));
                }
                Ok(true)
            }
            "event" => {
                self.delete_outline_refs_to(project_id, &["events", "event"], &id)?;
                let n = self.conn.execute(
                    "DELETE FROM events WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("event {id}")));
                }
                Ok(true)
            }
            "item" => {
                self.conn
                    .execute("DELETE FROM item_states WHERE item_id=?1", [&id])?;
                self.delete_outline_refs_to(project_id, &["items", "item"], &id)?;
                let n = self.conn.execute(
                    "DELETE FROM items WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("item {id}")));
                }
                Ok(true)
            }
            "item_state" => {
                let n = self
                    .conn
                    .execute("DELETE FROM item_states WHERE id=?1", [&id])?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("item_state {id}")));
                }
                Ok(true)
            }
            "faction_state" => {
                let n = self.conn.execute(
                    "DELETE FROM faction_states WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("faction_state {id}")));
                }
                Ok(true)
            }
            "relationship" => {
                let n = self.conn.execute(
                    "DELETE FROM relationships WHERE id=?1 AND project_id=?2",
                    rusqlite::params![id, project_id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("relationship {id}")));
                }
                Ok(true)
            }
            "outline_ref" => {
                let n = self
                    .conn
                    .execute("DELETE FROM outline_refs WHERE id=?1", [&id])?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("outline_ref {id}")));
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn maintain_merge(
        &self,
        project_id: &str,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<bool, DbError> {
        let (keep_id, drop_id) = self.resolve_keep_drop(project_id, entity, payload)?;
        if keep_id == drop_id {
            return Err(DbError::Message("merge keep 与 drop 相同".into()));
        }
        match entity {
            "character" => {
                self.append_drop_unique_fields_character(project_id, &keep_id, &drop_id)?;
                self.conn.execute(
                    "UPDATE relationships SET from_character_id=?1
                     WHERE project_id=?2 AND from_character_id=?3",
                    rusqlite::params![keep_id, project_id, drop_id],
                )?;
                self.conn.execute(
                    "UPDATE relationships SET to_character_id=?1
                     WHERE project_id=?2 AND to_character_id=?3",
                    rusqlite::params![keep_id, project_id, drop_id],
                )?;
                // 自环清理
                self.conn.execute(
                    "DELETE FROM relationships WHERE project_id=?1
                     AND from_character_id=to_character_id",
                    [project_id],
                )?;
                self.conn.execute(
                    "UPDATE character_states SET character_id=?1 WHERE character_id=?2",
                    rusqlite::params![keep_id, drop_id],
                )?;
                self.retarget_outline_refs(
                    project_id,
                    &["characters", "character"],
                    &drop_id,
                    &keep_id,
                )?;
                self.rewrite_cast_ids_replace(project_id, &drop_id, &keep_id)?;
                self.conn.execute(
                    "DELETE FROM characters WHERE id=?1 AND project_id=?2",
                    rusqlite::params![drop_id, project_id],
                )?;
                Ok(true)
            }
            "lore_entry" => {
                self.append_drop_unique_fields_lore(project_id, &keep_id, &drop_id)?;
                self.conn.execute(
                    "UPDATE faction_states SET lore_entry_id=?1
                     WHERE project_id=?2 AND lore_entry_id=?3",
                    rusqlite::params![keep_id, project_id, drop_id],
                )?;
                self.retarget_outline_refs(
                    project_id,
                    &["lore_entries", "lore_entry"],
                    &drop_id,
                    &keep_id,
                )?;
                self.rewrite_lore_ref_ids_replace(project_id, &drop_id, &keep_id)?;
                self.conn.execute(
                    "DELETE FROM lore_entries WHERE id=?1 AND project_id=?2",
                    rusqlite::params![drop_id, project_id],
                )?;
                Ok(true)
            }
            "scene" => {
                self.append_drop_unique_fields_scene(project_id, &keep_id, &drop_id)?;
                self.conn.execute(
                    "UPDATE events SET scene_id=?1 WHERE project_id=?2 AND scene_id=?3",
                    rusqlite::params![keep_id, project_id, drop_id],
                )?;
                self.conn.execute(
                    "UPDATE character_states SET scene_id=?1 WHERE scene_id=?2",
                    rusqlite::params![keep_id, drop_id],
                )?;
                self.retarget_outline_refs(project_id, &["scenes", "scene"], &drop_id, &keep_id)?;
                self.conn.execute(
                    "DELETE FROM scenes WHERE id=?1 AND project_id=?2",
                    rusqlite::params![drop_id, project_id],
                )?;
                Ok(true)
            }
            "item" => {
                self.append_drop_unique_fields_item(project_id, &keep_id, &drop_id)?;
                self.conn.execute(
                    "UPDATE item_states SET item_id=?1 WHERE item_id=?2",
                    rusqlite::params![keep_id, drop_id],
                )?;
                self.retarget_outline_refs(project_id, &["items", "item"], &drop_id, &keep_id)?;
                self.conn.execute(
                    "DELETE FROM items WHERE id=?1 AND project_id=?2",
                    rusqlite::params![drop_id, project_id],
                )?;
                Ok(true)
            }
            _ => Err(DbError::Message(format!(
                "merge 不支持实体 {entity}（仅 character/lore_entry/scene/item）"
            ))),
        }
    }

    fn resolve_keep_drop(
        &self,
        project_id: &str,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<(String, String), DbError> {
        let keep = if let Some(id) = payload_str(payload, &["keep_id"]) {
            id.to_string()
        } else if let Some(name) = payload_str(payload, &["keep_name"]) {
            self.resolve_by_name(project_id, entity, name)?
        } else {
            return Err(DbError::Message("merge 需要 keep_id 或 keep_name".into()));
        };
        let drop = if let Some(id) = payload_str(payload, &["drop_id"]) {
            id.to_string()
        } else if let Some(name) = payload_str(payload, &["drop_name"]) {
            self.resolve_by_name(project_id, entity, name)?
        } else {
            return Err(DbError::Message("merge 需要 drop_id 或 drop_name".into()));
        };
        Ok((keep, drop))
    }

    fn resolve_entity_id(
        &self,
        project_id: &str,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        if let Some(id) = payload_str(payload, &["id"]) {
            return Ok(id.to_string());
        }
        let name_keys: &[&str] = match entity {
            "lore_entry" => &["title", "name"],
            "faction_state" => &["faction_name", "name"],
            "item_state" => &["item_id", "name"],
            _ => &["name", "title"],
        };
        if let Some(name) = payload_str(payload, name_keys) {
            return self.resolve_by_name(project_id, entity, name);
        }
        Err(DbError::Message(format!("{entity} delete 需要 id 或名称")))
    }

    fn resolve_by_name(
        &self,
        project_id: &str,
        entity: &str,
        name: &str,
    ) -> Result<String, DbError> {
        match entity {
            "character" => self
                .find_character_by_name(project_id, name)?
                .map(|c| c.id)
                .ok_or_else(|| DbError::NotFound(format!("character {name}"))),
            "scene" => self
                .find_scene_by_name(project_id, name)?
                .map(|s| s.id)
                .ok_or_else(|| DbError::NotFound(format!("scene {name}"))),
            "lore_entry" => {
                let id: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT id FROM lore_entries WHERE project_id=?1 AND title=?2 LIMIT 1",
                        rusqlite::params![project_id, name],
                        |row| row.get(0),
                    )
                    .ok();
                id.ok_or_else(|| DbError::NotFound(format!("lore_entry {name}")))
            }
            "item" => Ok(self.find_item_id_by_name(project_id, name)?),
            "event" => {
                let id: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT id FROM events WHERE project_id=?1 AND (title=?2 OR description=?2) LIMIT 1",
                        rusqlite::params![project_id, name],
                        |row| row.get(0),
                    )
                    .ok();
                id.ok_or_else(|| DbError::NotFound(format!("event {name}")))
            }
            "relationship" | "outline_ref" | "faction_state" | "item_state" => {
                Err(DbError::Message(format!(
                    "{entity} 请用 id，不支持按名解析"
                )))
            }
            _ => Err(DbError::Message(format!("无法按名解析 {entity}"))),
        }
    }

    fn find_item_id_by_name(&self, project_id: &str, name: &str) -> Result<String, DbError> {
        self.conn
            .query_row(
                "SELECT id FROM items WHERE project_id=?1 AND name=?2 LIMIT 1",
                rusqlite::params![project_id, name],
                |row| row.get(0),
            )
            .map_err(|_| DbError::NotFound(format!("item {name}")))
    }

    fn delete_outline_refs_to(
        &self,
        project_id: &str,
        source_tables: &[&str],
        source_id: &str,
    ) -> Result<(), DbError> {
        for table in source_tables {
            self.conn.execute(
                "DELETE FROM outline_refs WHERE source_table=?1 AND source_id=?2
                 AND doc_id IN (SELECT id FROM outline_docs WHERE project_id=?3)",
                rusqlite::params![table, source_id, project_id],
            )?;
        }
        Ok(())
    }

    fn retarget_outline_refs(
        &self,
        project_id: &str,
        source_tables: &[&str],
        from_id: &str,
        to_id: &str,
    ) -> Result<(), DbError> {
        for table in source_tables {
            self.conn.execute(
                "UPDATE outline_refs SET source_id=?1, updated_at=datetime('now')
                 WHERE source_table=?2 AND source_id=?3
                   AND doc_id IN (SELECT id FROM outline_docs WHERE project_id=?4)",
                rusqlite::params![to_id, table, from_id, project_id],
            )?;
        }
        Ok(())
    }

    fn rewrite_cast_ids_remove(&self, project_id: &str, drop_id: &str) -> Result<(), DbError> {
        self.rewrite_json_id_list(
            project_id,
            "SELECT c.id, c.cast_ids_json FROM outline_chapters c
             JOIN outline_docs d ON d.id=c.doc_id WHERE d.project_id=?1",
            "UPDATE outline_chapters SET cast_ids_json=?1 WHERE id=?2",
            drop_id,
            None,
        )
    }

    fn rewrite_cast_ids_replace(
        &self,
        project_id: &str,
        from_id: &str,
        to_id: &str,
    ) -> Result<(), DbError> {
        self.rewrite_json_id_list(
            project_id,
            "SELECT c.id, c.cast_ids_json FROM outline_chapters c
             JOIN outline_docs d ON d.id=c.doc_id WHERE d.project_id=?1",
            "UPDATE outline_chapters SET cast_ids_json=?1 WHERE id=?2",
            from_id,
            Some(to_id),
        )
    }

    fn rewrite_lore_ref_ids_remove(&self, project_id: &str, drop_id: &str) -> Result<(), DbError> {
        self.rewrite_json_id_list(
            project_id,
            "SELECT c.id, c.lore_ref_ids_json FROM outline_chapters c
             JOIN outline_docs d ON d.id=c.doc_id WHERE d.project_id=?1",
            "UPDATE outline_chapters SET lore_ref_ids_json=?1 WHERE id=?2",
            drop_id,
            None,
        )
    }

    fn rewrite_lore_ref_ids_replace(
        &self,
        project_id: &str,
        from_id: &str,
        to_id: &str,
    ) -> Result<(), DbError> {
        self.rewrite_json_id_list(
            project_id,
            "SELECT c.id, c.lore_ref_ids_json FROM outline_chapters c
             JOIN outline_docs d ON d.id=c.doc_id WHERE d.project_id=?1",
            "UPDATE outline_chapters SET lore_ref_ids_json=?1 WHERE id=?2",
            from_id,
            Some(to_id),
        )
    }

    fn rewrite_json_id_list(
        &self,
        project_id: &str,
        select_sql: &str,
        update_sql: &str,
        from_id: &str,
        to_id: Option<&str>,
    ) -> Result<(), DbError> {
        let mut stmt = self.conn.prepare(select_sql)?;
        let rows: Vec<(String, String)> = stmt
            .query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .filter_map(|r| r.ok())
            .collect();
        for (row_id, json) in rows {
            let mut ids = parse_json_ids(&json);
            let before = ids.clone();
            if let Some(to) = to_id {
                for id in ids.iter_mut() {
                    if id == from_id {
                        *id = to.to_string();
                    }
                }
                // 去重保序
                let mut seen = std::collections::HashSet::new();
                ids.retain(|x| seen.insert(x.clone()));
            } else {
                ids.retain(|x| x != from_id);
            }
            if ids != before {
                let new_json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
                self.conn
                    .execute(update_sql, rusqlite::params![new_json, row_id])?;
            }
        }
        Ok(())
    }

    fn append_drop_unique_fields_character(
        &self,
        project_id: &str,
        keep_id: &str,
        drop_id: &str,
    ) -> Result<(), DbError> {
        let (keep_desc, drop_role, drop_desc): (String, String, String) = self.conn.query_row(
            "SELECT
               (SELECT description FROM characters WHERE id=?1),
               (SELECT role FROM characters WHERE id=?2),
               (SELECT description FROM characters WHERE id=?2)",
            rusqlite::params![keep_id, drop_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let mut note = String::new();
        if !drop_role.trim().is_empty() {
            note.push_str(&format!("\n[合并自副本 role] {drop_role}"));
        }
        if !drop_desc.trim().is_empty() && drop_desc.trim() != keep_desc.trim() {
            note.push_str(&format!("\n[合并自副本描述] {drop_desc}"));
        }
        if !note.is_empty() {
            let new_desc = format!("{keep_desc}{note}");
            self.conn.execute(
                "UPDATE characters SET description=?1 WHERE id=?2 AND project_id=?3",
                rusqlite::params![new_desc, keep_id, project_id],
            )?;
        }
        Ok(())
    }

    fn append_drop_unique_fields_lore(
        &self,
        project_id: &str,
        keep_id: &str,
        drop_id: &str,
    ) -> Result<(), DbError> {
        let (keep_content, drop_content): (String, String) = self.conn.query_row(
            "SELECT
               (SELECT content FROM lore_entries WHERE id=?1),
               (SELECT content FROM lore_entries WHERE id=?2)",
            rusqlite::params![keep_id, drop_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !drop_content.trim().is_empty() && drop_content.trim() != keep_content.trim() {
            let new_c = format!("{keep_content}\n\n[合并自副本]\n{drop_content}");
            self.conn.execute(
                "UPDATE lore_entries SET content=?1, updated_at=datetime('now')
                 WHERE id=?2 AND project_id=?3",
                rusqlite::params![new_c, keep_id, project_id],
            )?;
        }
        Ok(())
    }

    fn append_drop_unique_fields_scene(
        &self,
        project_id: &str,
        keep_id: &str,
        drop_id: &str,
    ) -> Result<(), DbError> {
        let (keep_desc, drop_desc): (String, String) = self.conn.query_row(
            "SELECT
               (SELECT description FROM scenes WHERE id=?1),
               (SELECT description FROM scenes WHERE id=?2)",
            rusqlite::params![keep_id, drop_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !drop_desc.trim().is_empty() && drop_desc.trim() != keep_desc.trim() {
            let new_d = format!("{keep_desc}\n\n[合并自副本]\n{drop_desc}");
            self.conn.execute(
                "UPDATE scenes SET description=?1 WHERE id=?2 AND project_id=?3",
                rusqlite::params![new_d, keep_id, project_id],
            )?;
        }
        Ok(())
    }

    fn append_drop_unique_fields_item(
        &self,
        project_id: &str,
        keep_id: &str,
        drop_id: &str,
    ) -> Result<(), DbError> {
        let (keep_desc, drop_desc): (String, String) = self.conn.query_row(
            "SELECT
               (SELECT description FROM items WHERE id=?1),
               (SELECT description FROM items WHERE id=?2)",
            rusqlite::params![keep_id, drop_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !drop_desc.trim().is_empty() && drop_desc.trim() != keep_desc.trim() {
            let new_d = format!("{keep_desc}\n\n[合并自副本]\n{drop_desc}");
            self.conn.execute(
                "UPDATE items SET description=?1 WHERE id=?2 AND project_id=?3",
                rusqlite::params![new_d, keep_id, project_id],
            )?;
        }
        Ok(())
    }
}

fn parse_json_ids(raw: &str) -> Vec<String> {
    let t = raw.trim();
    if t.is_empty() || t == "[]" {
        return Vec::new();
    }
    match serde_json::from_str::<Vec<serde_json::Value>>(t) {
        Ok(arr) => arr
            .into_iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use crate::parse_maintain_write_block;
    use tempfile::tempdir;
    use xujing_core::PendingWriteback;

    #[test]
    fn commit_merge_and_delete() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        std::fs::create_dir_all(&xujing).unwrap();
        let path = xujing.join("world.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();

        let keep = repo
            .insert_character(&p.id, "林远", "主角", "正牌")
            .unwrap();
        let drop = repo
            .insert_character(&p.id, "林渊", "配角", "笔误副本")
            .unwrap();

        let block = format!(
            "【本轮拟写入】\nentity: character\naction: merge\nkeep_id: {}\ndrop_id: {}\n【拟写入结束】",
            keep.id, drop.id
        );
        let changes = parse_maintain_write_block(&block);
        let mut pending = PendingWriteback::new("merge", changes);
        let r = repo
            .commit_maintain_pending(&p.id, &mut pending, None, Some(&xujing), Some(&path))
            .unwrap();
        assert_eq!(r.applied, 1);
        assert!(pending.committed);
        assert!(repo.find_character_by_name(&p.id, "林渊").unwrap().is_none());
        let kept = repo.find_character_by_name(&p.id, "林远").unwrap().unwrap();
        assert!(kept.description.contains("合并自副本"));

        // delete leftover via orphan relationship cleanup path
        let rel_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO relationships (
                id, project_id, from_character_id, to_character_id, relation_type, description,
                seq_no, label, appeared_at
             ) VALUES (?1,?2,?3,?4,'友','',1,'','')",
            rusqlite::params![rel_id, p.id, keep.id, "ghost"],
        )
        .unwrap();
        let del = format!(
            "【本轮拟写入】\nentity: relationship\naction: delete\nid: {rel_id}\n【拟写入结束】"
        );
        let mut pending2 = PendingWriteback::new("del", parse_maintain_write_block(&del));
        let r2 = repo
            .commit_maintain_pending(&p.id, &mut pending2, None, Some(&xujing), Some(&path))
            .unwrap();
        assert_eq!(r2.applied, 1);
    }
}
