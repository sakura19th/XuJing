//! drive
use super::*;

impl<'a> ProjectRepo<'a> {

    /// Drive 采纳：确保存在可挂正文的章纲（无则建最小 stub）；返回 outline_chapter_id。
    pub fn ensure_outline_chapter_for_drive(
        &self,
        project_id: &str,
        chapter_no: i64,
        title: &str,
        core_event: &str,
        ending_hook: &str,
    ) -> Result<String, DbError> {
        if chapter_no <= 0 {
            return Err(DbError::Message("章号须 ≥ 1".into()));
        }
        let mut st = self.get_outline_state(project_id)?.unwrap_or(OutlineState {
            project_id: project_id.to_string(),
            status: "in_progress".into(),
            active_doc_id: None,
            progress_json: "{}".into(),
        });
        let doc_id = if let Some(ref id) = st.active_doc_id {
            id.clone()
        } else if let Some(doc) = self.list_outline_docs(project_id)?.into_iter().next() {
            st.active_doc_id = Some(doc.id.clone());
            self.upsert_outline_state(&st)?;
            doc.id
        } else {
            let id = self.upsert_outline_doc(
                project_id,
                &serde_json::json!({
                    "title": "Drive 自动大纲",
                    "kind": "full",
                    "status": "drafting",
                    "summary": "由 drive 采纳正文时自动创建的最小大纲文档",
                }),
            )?;
            st.active_doc_id = Some(id.clone());
            st.status = "in_progress".into();
            self.upsert_outline_state(&st)?;
            // 同步 writing_state.active_doc_id
            if let Ok(mut ws) = self.ensure_writing_state(project_id) {
                ws.active_doc_id = Some(id.clone());
                let _ = self.upsert_writing_state(&ws);
            }
            id
        };

        if let Some(ch) = self.find_outline_chapter_by_no(&doc_id, chapter_no)? {
            // 补短名（空才写）
            if ch.title.trim().is_empty() && !title.trim().is_empty() {
                let _ = self.upsert_outline_chapter(
                    &doc_id,
                    &serde_json::json!({
                        "chapter_no": chapter_no,
                        "title": title,
                        "core_event": if ch.core_event.is_empty() { core_event } else { &ch.core_event },
                        "ending_hook": if ch.ending_hook.is_empty() { ending_hook } else { &ch.ending_hook },
                        "status": "planned",
                    }),
                )?;
            }
            return Ok(ch.id);
        }

        self.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": chapter_no,
                "title": title,
                "core_event": core_event,
                "ending_hook": ending_hook,
                "status": "planned",
            }),
        )
    }

    /// Drive 采纳：按 beat 列表 UPSERT outline_beats（summary 为主）。
    pub fn upsert_drive_beats(
        &self,
        chapter_id: &str,
        beats: &[(i64, String)],
    ) -> Result<usize, DbError> {
        let mut n = 0;
        for (beat_no, summary) in beats {
            if *beat_no <= 0 || summary.trim().is_empty() {
                continue;
            }
            self.upsert_outline_beat(&serde_json::json!({
                "chapter_id": chapter_id,
                "beat_no": beat_no,
                "function": "beat",
                "summary": summary,
            }))?;
            n += 1;
        }
        Ok(n)
    }

    pub fn count_outline_beats_for_doc(&self, doc_id: &str) -> Result<usize, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outline_beats b
             JOIN outline_chapters c ON c.id = b.chapter_id
             WHERE c.doc_id = ?1",
            [doc_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn list_outline_beats(&self, chapter_id: &str) -> Result<Vec<OutlineBeat>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chapter_id, beat_no, function, summary, dialogue, description_focus,
                    pace, word_estimate, emotion_beat, foreshadow_action
             FROM outline_beats WHERE chapter_id = ?1 ORDER BY beat_no",
        )?;
        let rows = stmt.query_map([chapter_id], |row| {
            Ok(OutlineBeat {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                beat_no: row.get(2)?,
                function: row.get(3)?,
                summary: row.get(4)?,
                dialogue: row.get(5)?,
                description_focus: row.get(6)?,
                pace: row.get(7)?,
                word_estimate: row.get(8)?,
                emotion_beat: row.get(9)?,
                foreshadow_action: row.get(10)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn upsert_outline_beat(
        &self,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let chapter_id = self.resolve_chapter_id_for_beat(payload)?;
        let beat_no = payload_i64(payload, &["beat_no"], 1);
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM outline_beats WHERE chapter_id = ?1 AND beat_no = ?2",
                rusqlite::params![chapter_id, beat_no],
                |row| row.get(0),
            )
            .ok();
        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .or(existing)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.conn.execute(
            "INSERT INTO outline_beats (
                id, chapter_id, beat_no, function, summary, dialogue, description_focus,
                pace, word_estimate, emotion_beat, foreshadow_action, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11, datetime('now'))
             ON CONFLICT(chapter_id, beat_no) DO UPDATE SET
               function=excluded.function, summary=excluded.summary, dialogue=excluded.dialogue,
               description_focus=excluded.description_focus, pace=excluded.pace,
               word_estimate=excluded.word_estimate, emotion_beat=excluded.emotion_beat,
               foreshadow_action=excluded.foreshadow_action, updated_at=datetime('now')",
            rusqlite::params![
                id,
                chapter_id,
                beat_no,
                payload_str(payload, &["function"]).unwrap_or(""),
                payload_str(payload, &["summary"]).unwrap_or(""),
                payload_str(payload, &["dialogue"]).unwrap_or(""),
                payload_str(payload, &["description_focus"]).unwrap_or(""),
                payload_str(payload, &["pace"]).unwrap_or(""),
                payload_str(payload, &["word_estimate"]).unwrap_or(""),
                payload_str(payload, &["emotion_beat"]).unwrap_or(""),
                payload_str(payload, &["foreshadow_action"]).unwrap_or(""),
            ],
        )?;
        let id: String = self.conn.query_row(
            "SELECT id FROM outline_beats WHERE chapter_id = ?1 AND beat_no = ?2",
            rusqlite::params![chapter_id, beat_no],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    pub fn list_outline_refs(&self, doc_id: &str) -> Result<Vec<OutlineRef>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, outline_entity, outline_row_id, source_table, source_id,
                    ref_role, source_hash, conflict_status, note
             FROM outline_refs WHERE doc_id = ?1",
        )?;
        let rows = stmt.query_map([doc_id], |row| {
            Ok(OutlineRef {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                outline_entity: row.get(2)?,
                outline_row_id: row.get(3)?,
                source_table: row.get(4)?,
                source_id: row.get(5)?,
                ref_role: row.get(6)?,
                source_hash: row.get(7)?,
                conflict_status: row.get(8)?,
                note: row.get(9)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn upsert_outline_ref(
        &self,
        doc_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.conn.execute(
            "INSERT INTO outline_refs (
                id, doc_id, outline_entity, outline_row_id, source_table, source_id,
                ref_role, source_hash, conflict_status, note, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10, datetime('now'))
             ON CONFLICT(id) DO UPDATE SET
               outline_entity=excluded.outline_entity, outline_row_id=excluded.outline_row_id,
               source_table=excluded.source_table, source_id=excluded.source_id,
               ref_role=excluded.ref_role, source_hash=excluded.source_hash,
               conflict_status=excluded.conflict_status, note=excluded.note,
               updated_at=datetime('now')",
            rusqlite::params![
                id,
                doc_id,
                payload_str(payload, &["outline_entity"]).unwrap_or(""),
                payload_str(payload, &["outline_row_id"]).unwrap_or(""),
                payload_str(payload, &["source_table"]).unwrap_or(""),
                payload_str(payload, &["source_id"]).unwrap_or(""),
                payload_str(payload, &["ref_role"]).unwrap_or("depends_on"),
                payload_str(payload, &["source_hash"]).unwrap_or(""),
                payload_str(payload, &["conflict_status"]).unwrap_or("ok"),
                payload_str(payload, &["note"]).unwrap_or(""),
            ],
        )?;
        Ok(id)
    }
}
