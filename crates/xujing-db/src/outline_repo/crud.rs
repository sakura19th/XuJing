//! crud
use super::*;

impl<'a> ProjectRepo<'a> {
    pub fn get_outline_state(&self, project_id: &str) -> Result<Option<OutlineState>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT project_id, status, active_doc_id, progress_json FROM outline_state WHERE project_id = ?1",
        )?;
        let mut rows = stmt.query_map([project_id], |row| {
            Ok(OutlineState {
                project_id: row.get(0)?,
                status: row.get(1)?,
                active_doc_id: row.get(2)?,
                progress_json: row.get(3)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    pub fn upsert_outline_state(&self, state: &OutlineState) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO outline_state (project_id, status, active_doc_id, progress_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, datetime('now'))
             ON CONFLICT(project_id) DO UPDATE SET
               status = excluded.status,
               active_doc_id = excluded.active_doc_id,
               progress_json = excluded.progress_json,
               updated_at = datetime('now')",
            rusqlite::params![
                state.project_id,
                state.status,
                state.active_doc_id,
                state.progress_json
            ],
        )?;
        Ok(())
    }

    pub fn get_outline_doc(&self, doc_id: &str) -> Result<Option<OutlineDoc>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, kind, title, status, scope_json, route, platform, word_target,
                    user_notes, premise_snapshot, summary, version, parent_doc_id
             FROM outline_docs WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([doc_id], map_outline_doc)?;
        Ok(rows.next().transpose()?)
    }

    pub fn list_outline_docs(&self, project_id: &str) -> Result<Vec<OutlineDoc>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, kind, title, status, scope_json, route, platform, word_target,
                    user_notes, premise_snapshot, summary, version, parent_doc_id
             FROM outline_docs WHERE project_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([project_id], map_outline_doc)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn upsert_outline_doc(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let title = payload_str(payload, &["title"]).unwrap_or("");
        let id = match payload_str(payload, &["id"]) {
            Some(raw) if looks_like_uuid(raw) => {
                match self.get_outline_doc(raw)? {
                    Some(doc) if doc.project_id == project_id => raw.to_string(),
                    Some(_) => self.resolve_outline_doc_id_for_upsert(project_id, title)?,
                    None => raw.to_string(),
                }
            }
            _ => self.resolve_outline_doc_id_for_upsert(project_id, title)?,
        };
        let kind = payload_str(payload, &["kind"]).unwrap_or("full");
        let status = payload_str(payload, &["status"]).unwrap_or("drafting");
        let scope_json = payload
            .get("scope_json")
            .map(|v| {
                if v.is_string() {
                    strip_outer_quotes(v.as_str().unwrap_or("{}")).to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "{}".into());
        let route = payload_str(payload, &["route"]).unwrap_or("");
        let platform = payload_str(payload, &["platform"]).unwrap_or("");
        let word_target = payload_str(payload, &["word_target"]).unwrap_or("");
        let user_notes = payload_str(payload, &["user_notes"]).unwrap_or("");
        let premise_snapshot = payload_str(payload, &["premise_snapshot"]).unwrap_or("");
        let summary = payload_str(payload, &["summary"]).unwrap_or("");
        let version = payload_i64(payload, &["version"], 1);
        let parent_doc_id = payload_str(payload, &["parent_doc_id"]).map(|s| s.to_string());

        self.conn.execute(
            "INSERT INTO outline_docs (
                id, project_id, kind, title, status, scope_json, route, platform, word_target,
                user_notes, premise_snapshot, summary, version, parent_doc_id, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14, datetime('now'))
             ON CONFLICT(id) DO UPDATE SET
               kind=excluded.kind, title=excluded.title, status=excluded.status,
               scope_json=excluded.scope_json, route=excluded.route, platform=excluded.platform,
               word_target=excluded.word_target, user_notes=excluded.user_notes,
               premise_snapshot=excluded.premise_snapshot, summary=excluded.summary,
               version=excluded.version, parent_doc_id=excluded.parent_doc_id,
               updated_at=datetime('now')",
            rusqlite::params![
                id,
                project_id,
                kind,
                title,
                status,
                scope_json,
                route,
                platform,
                word_target,
                user_notes,
                premise_snapshot,
                summary,
                version,
                parent_doc_id,
            ],
        )?;
        Ok(id)
    }

    pub fn get_outline_master(&self, doc_id: &str) -> Result<Option<OutlineMaster>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, one_liner, theme, conflict_primary, conflict_secondary_json,
                    conflict_internal, conflict_interpersonal, conflict_external,
                    ending_type, ending_detail, act1, act2, act3,
                    development_arc, structure_json, hard_rules_excerpt, meta_json
             FROM outline_master WHERE doc_id = ?1",
        )?;
        let mut rows = stmt.query_map([doc_id], |row| {
            Ok(OutlineMaster {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                one_liner: row.get(2)?,
                theme: row.get(3)?,
                conflict_primary: row.get(4)?,
                conflict_secondary_json: row.get(5)?,
                conflict_internal: row.get(6)?,
                conflict_interpersonal: row.get(7)?,
                conflict_external: row.get(8)?,
                ending_type: row.get(9)?,
                ending_detail: row.get(10)?,
                act1: row.get(11)?,
                act2: row.get(12)?,
                act3: row.get(13)?,
                development_arc: row.get(14)?,
                structure_json: row.get(15)?,
                hard_rules_excerpt: row.get(16)?,
                meta_json: row.get(17)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    pub fn upsert_outline_master(
        &self,
        doc_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let existing = self.get_outline_master(doc_id)?;
        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .or_else(|| existing.as_ref().map(|m| m.id.clone()))
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let meta_json = payload_json_text(payload, &["meta_json", "meta"], "{}");
        let conflict_secondary_json =
            payload_json_text(payload, &["conflict_secondary_json", "conflict_secondary"], "[]");
        let structure_json =
            payload_json_text(payload, &["structure_json", "structure"], "[]");
        // act1–3 停用：新写入恒空；不从 payload 再写入
        self.conn.execute(
            "INSERT INTO outline_master (
                id, doc_id, one_liner, theme, conflict_primary, conflict_secondary_json,
                conflict_internal, conflict_interpersonal, conflict_external,
                ending_type, ending_detail, act1, act2, act3,
                development_arc, structure_json, hard_rules_excerpt, meta_json, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'','','',?12,?13,?14,?15, datetime('now'))
             ON CONFLICT(doc_id) DO UPDATE SET
               one_liner=excluded.one_liner, theme=excluded.theme,
               conflict_primary=excluded.conflict_primary,
               conflict_secondary_json=excluded.conflict_secondary_json,
               conflict_internal=excluded.conflict_internal,
               conflict_interpersonal=excluded.conflict_interpersonal,
               conflict_external=excluded.conflict_external,
               ending_type=excluded.ending_type, ending_detail=excluded.ending_detail,
               act1='', act2='', act3='',
               development_arc=excluded.development_arc,
               structure_json=excluded.structure_json,
               hard_rules_excerpt=excluded.hard_rules_excerpt, meta_json=excluded.meta_json,
               updated_at=datetime('now')",
            rusqlite::params![
                id,
                doc_id,
                payload_str(payload, &["one_liner"]).unwrap_or(""),
                payload_str(payload, &["theme"]).unwrap_or(""),
                payload_str(payload, &["conflict_primary"]).unwrap_or(""),
                conflict_secondary_json,
                payload_str(payload, &["conflict_internal"]).unwrap_or(""),
                payload_str(payload, &["conflict_interpersonal"]).unwrap_or(""),
                payload_str(payload, &["conflict_external"]).unwrap_or(""),
                payload_str(payload, &["ending_type"]).unwrap_or(""),
                payload_str(payload, &["ending_detail"]).unwrap_or(""),
                payload_str(payload, &["development_arc"]).unwrap_or(""),
                structure_json,
                payload_str(payload, &["hard_rules_excerpt"]).unwrap_or(""),
                meta_json,
            ],
        )?;
        Ok(id)
    }

    pub fn list_outline_volumes(&self, doc_id: &str) -> Result<Vec<OutlineVolume>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, volume_no, title, word_target, core_conflict, stage_goal,
                    theme, theme_note, role_in_book, cast_json, development_arc, structure_json,
                    map_change, shuangdian_json, foreshadow_json,
                    faction_ref_ids_json, geo_ref_ids_json, status, meta_json
             FROM outline_volumes WHERE doc_id = ?1 ORDER BY volume_no",
        )?;
        let rows = stmt.query_map([doc_id], map_volume)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn count_outline_volumes(&self, doc_id: &str) -> Result<usize, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outline_volumes WHERE doc_id = ?1",
            [doc_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn upsert_outline_volume(
        &self,
        doc_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let volume_no = payload_i64(payload, &["volume_no"], 1);
        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM outline_volumes WHERE doc_id = ?1 AND volume_no = ?2",
                rusqlite::params![doc_id, volume_no],
                |row| row.get(0),
            )
            .ok();
        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .or(existing_id)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let json_field = |keys: &[&str]| -> String {
            for k in keys {
                if let Some(v) = payload.get(*k) {
                    return if v.is_string() {
                        v.as_str().unwrap_or("[]").to_string()
                    } else {
                        v.to_string()
                    };
                }
            }
            "[]".into()
        };
        let meta_json = payload_json_text(payload, &["meta_json", "meta"], "{}");
        self.conn.execute(
            "INSERT INTO outline_volumes (
                id, doc_id, volume_no, title, word_target, core_conflict, stage_goal,
                theme, theme_note, role_in_book, cast_json, development_arc, structure_json,
                map_change, shuangdian_json, foreshadow_json,
                faction_ref_ids_json, geo_ref_ids_json, status, meta_json, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20, datetime('now'))
             ON CONFLICT(doc_id, volume_no) DO UPDATE SET
               title=excluded.title, word_target=excluded.word_target,
               core_conflict=excluded.core_conflict, stage_goal=excluded.stage_goal,
               theme=excluded.theme, theme_note=excluded.theme_note,
               role_in_book=excluded.role_in_book, cast_json=excluded.cast_json,
               development_arc=excluded.development_arc, structure_json=excluded.structure_json,
               map_change=excluded.map_change,
               shuangdian_json=excluded.shuangdian_json, foreshadow_json=excluded.foreshadow_json,
               faction_ref_ids_json=excluded.faction_ref_ids_json,
               geo_ref_ids_json=excluded.geo_ref_ids_json, status=excluded.status,
               meta_json=excluded.meta_json,
               updated_at=datetime('now')",
            rusqlite::params![
                id,
                doc_id,
                volume_no,
                payload_str(payload, &["title"]).unwrap_or(""),
                payload_str(payload, &["word_target"]).unwrap_or(""),
                payload_str(payload, &["core_conflict"]).unwrap_or(""),
                payload_str(payload, &["stage_goal"]).unwrap_or(""),
                payload_str(payload, &["theme"]).unwrap_or(""),
                payload_str(payload, &["theme_note"]).unwrap_or(""),
                payload_str(payload, &["role_in_book"]).unwrap_or(""),
                json_field(&["cast_json", "cast"]),
                payload_str(payload, &["development_arc"]).unwrap_or(""),
                json_field(&["structure_json", "structure"]),
                payload_str(payload, &["map_change"]).unwrap_or(""),
                json_field(&["shuangdian_json", "shuangdian"]),
                json_field(&["foreshadow_json", "foreshadow"]),
                json_field(&["faction_ref_ids_json", "faction_ref_ids"]),
                json_field(&["geo_ref_ids_json", "geo_ref_ids"]),
                payload_str(payload, &["status"]).unwrap_or("draft"),
                meta_json,
            ],
        )?;
        let _ = id;
        // ON CONFLICT updates by doc_id+volume_no; re-read id
        let id: String = self.conn.query_row(
            "SELECT id FROM outline_volumes WHERE doc_id = ?1 AND volume_no = ?2",
            rusqlite::params![doc_id, volume_no],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    pub fn list_outline_chapters(&self, doc_id: &str) -> Result<Vec<OutlineChapter>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, volume_id, chapter_no, title, core_event, emotion_arc, ending_hook,
                    conflict_type, shuangdian, plot_enrichment, cast_ids_json, lore_ref_ids_json,
                    causal_from_prev, status
             FROM outline_chapters WHERE doc_id = ?1 ORDER BY chapter_no",
        )?;
        let rows = stmt.query_map([doc_id], map_chapter)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn count_outline_chapters(&self, doc_id: &str) -> Result<usize, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outline_chapters WHERE doc_id = ?1",
            [doc_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn upsert_outline_chapter(
        &self,
        doc_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let chapter_no = payload_i64(payload, &["chapter_no"], 1);
        // 假 volume_id 不写入（避免 FK）；优先合法 id，否则按 volume_no 解析，再否则 NULL。
        let volume_id = self.resolve_volume_id_for_chapter(doc_id, payload)?;
        let json_field = |keys: &[&str]| -> String {
            for k in keys {
                if let Some(v) = payload.get(*k) {
                    return if v.is_string() {
                        v.as_str().unwrap_or("[]").to_string()
                    } else {
                        v.to_string()
                    };
                }
            }
            "[]".into()
        };
        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM outline_chapters WHERE doc_id = ?1 AND chapter_no = ?2",
                rusqlite::params![doc_id, chapter_no],
                |row| row.get(0),
            )
            .ok();
        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .or(existing_id)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.conn.execute(
            "INSERT INTO outline_chapters (
                id, doc_id, volume_id, chapter_no, title, core_event, emotion_arc, ending_hook,
                conflict_type, shuangdian, plot_enrichment, cast_ids_json, lore_ref_ids_json,
                causal_from_prev, status, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15, datetime('now'))
             ON CONFLICT(doc_id, chapter_no) DO UPDATE SET
               volume_id=excluded.volume_id, title=excluded.title, core_event=excluded.core_event,
               emotion_arc=excluded.emotion_arc, ending_hook=excluded.ending_hook,
               conflict_type=excluded.conflict_type, shuangdian=excluded.shuangdian,
               plot_enrichment=excluded.plot_enrichment,
               cast_ids_json=excluded.cast_ids_json, lore_ref_ids_json=excluded.lore_ref_ids_json,
               causal_from_prev=excluded.causal_from_prev, status=excluded.status,
               updated_at=datetime('now')",
            rusqlite::params![
                id,
                doc_id,
                volume_id,
                chapter_no,
                payload_str(payload, &["title"]).unwrap_or(""),
                payload_str(payload, &["core_event"]).unwrap_or(""),
                payload_str(payload, &["emotion_arc"]).unwrap_or(""),
                payload_str(payload, &["ending_hook"]).unwrap_or(""),
                payload_str(payload, &["conflict_type"]).unwrap_or(""),
                payload_str(payload, &["shuangdian"]).unwrap_or(""),
                payload_str(payload, &["plot_enrichment"]).unwrap_or(""),
                json_field(&["cast_ids_json", "cast_ids"]),
                json_field(&["lore_ref_ids_json", "lore_ref_ids"]),
                payload_str(payload, &["causal_from_prev"]).unwrap_or(""),
                payload_str(payload, &["status"]).unwrap_or("planned"),
            ],
        )?;
        let id: String = self.conn.query_row(
            "SELECT id FROM outline_chapters WHERE doc_id = ?1 AND chapter_no = ?2",
            rusqlite::params![doc_id, chapter_no],
            |row| row.get(0),
        )?;
        Ok(id)
    }
}
