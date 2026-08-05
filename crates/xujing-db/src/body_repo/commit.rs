//! commit
use super::*;

impl ProjectRepo<'_> {

    /// 正文写回：写 chapters + outputs 快照 + 世界增量 + writing_state。
    pub fn commit_body_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
        default_scene_id: Option<&str>,
    ) -> Result<WritebackResult, WritebackError> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;

        let (output_id, applied, skipped, warnings) = {
            let repo = ProjectRepo::new(&tx);
            // 优先用 chapter_body 的 body 作 outputs 快照，否则用整段 narrative
            let snapshot = pending
                .state_changes
                .changes
                .iter()
                .find(|c| c.entity == "chapter_body")
                .and_then(|c| c.payload.get("body").and_then(|v| v.as_str()))
                .unwrap_or(pending.narrative.as_str());
            let output_id = repo
                .insert_output(project_id, default_scene_id, snapshot)
                .map_err(|e| WritebackError::Commit(e.to_string()))?;

            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut warnings = Vec::new();
            let mut ordered: Vec<&StateChange> = pending.state_changes.changes.iter().collect();
            ordered.sort_by_key(|c| body_entity_order(&c.entity));
            for change in ordered {
                match repo.apply_body_change(project_id, change, default_scene_id) {
                    Ok(true) => applied += 1,
                    Ok(false) => {
                        skipped += 1;
                        warnings.push(format!(
                            "跳过未知动作 {}/{}: {}",
                            change.entity, change.action, change.summary
                        ));
                    }
                    Err(e) => {
                        skipped += 1;
                        let msg = e.to_string();
                        if msg.contains("与已入库一致") {
                            warnings.push(format!(
                                "与已入库一致，跳过 {}/{}: {}",
                                change.entity, change.action, change.summary
                            ));
                        } else {
                            warnings.push(format!(
                                "跳过失败 {}/{}: {e}",
                                change.entity, change.action
                            ));
                        }
                    }
                }
            }
            (output_id, applied, skipped, warnings)
        };

        tx.commit()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;
        pending.committed = true;
        Ok(WritebackResult {
            output_id,
            applied,
            skipped,
            warnings,
        })
    }

    pub fn apply_body_change(
        &self,
        project_id: &str,
        change: &StateChange,
        default_scene_id: Option<&str>,
    ) -> Result<bool, DbError> {
        let entity = change.entity.to_ascii_lowercase();
        let action = change.action.to_ascii_lowercase();
        let payload = &change.payload;

        match (entity.as_str(), action.as_str()) {
            ("chapter_body", "upsert") => {
                self.upsert_chapter(project_id, payload)?;
                // 推进写作指针到下一章
                let chapter_no = payload_i64(payload, &["chapter_no"]).unwrap_or(0);
                if chapter_no > 0 {
                    let mut st = self.ensure_writing_state(project_id)?;
                    if let Some(doc) = payload_str(payload, &["doc_id"]) {
                        st.active_doc_id = Some(doc.to_string());
                    }
                    st.current_chapter_no = chapter_no + 1;
                    st.current_outline_chapter_id = None;
                    st.status = "in_progress".into();
                    self.upsert_writing_state(&st)?;
                }
                Ok(true)
            }
            ("writing_state", "upsert") | ("writing_state", "update_state") => {
                let mut st = self.ensure_writing_state(project_id)?;
                if let Some(s) = payload_str(payload, &["status"]) {
                    st.status = s.to_string();
                }
                if let Some(id) = payload_str(payload, &["active_doc_id"]) {
                    st.active_doc_id = Some(id.to_string());
                }
                if let Some(n) = payload_i64(payload, &["current_chapter_no"]) {
                    st.current_chapter_no = n;
                }
                if let Some(id) = payload_str(payload, &["current_outline_chapter_id"]) {
                    st.current_outline_chapter_id = Some(id.to_string());
                }
                if let Some(pj) = payload.get("progress_json") {
                    st.progress_json = if pj.is_string() {
                        pj.as_str().unwrap_or("{}").to_string()
                    } else {
                        pj.to_string()
                    };
                }
                self.upsert_writing_state(&st)?;
                Ok(true)
            }
            ("item", "upsert") => {
                self.upsert_item(project_id, payload)?;
                Ok(true)
            }
            ("item_state", "upsert") => {
                self.upsert_item_state(project_id, payload)?;
                Ok(true)
            }
            ("faction_state", "upsert") => {
                self.upsert_faction_state(project_id, payload)?;
                Ok(true)
            }
            ("relationship", "upsert") => {
                self.upsert_relationship(project_id, payload)?;
                Ok(true)
            }
            ("character", "upsert") => {
                if payload_str(payload, &["name"]).is_some()
                    || payload.get("id").and_then(|v| v.as_str()).is_some()
                    || payload.get("character_id").and_then(|v| v.as_str()).is_some()
                {
                    let ch = self.upsert_character_from_payload(project_id, payload)?;
                    if let Some(state) = payload_str(payload, &["current_state", "state"]) {
                        self.upsert_character_state(&ch.id, default_scene_id, state)?;
                    }
                    Ok(true)
                } else {
                    // 仅状态更新
                    self.apply_one_change(
                        project_id,
                        &StateChange {
                            entity: "character".into(),
                            action: "update_state".into(),
                            summary: change.summary.clone(),
                            payload: payload.clone(),
                        },
                        default_scene_id,
                    )
                }
            }
            ("character_state", "upsert") | ("character", "update_state") => self.apply_one_change(
                project_id,
                &StateChange {
                    entity: "character".into(),
                    action: "update_state".into(),
                    summary: change.summary.clone(),
                    payload: payload.clone(),
                },
                default_scene_id,
            ),
            ("event", "append") | ("event", "upsert") => self.apply_one_change(
                project_id,
                &StateChange {
                    entity: "event".into(),
                    action: "append".into(),
                    summary: change.summary.clone(),
                    payload: payload.clone(),
                },
                default_scene_id,
            ),
            ("scene", "update_description") | ("scene", "upsert") => self.apply_one_change(
                project_id,
                &StateChange {
                    entity: "scene".into(),
                    action: "update_description".into(),
                    summary: change.summary.clone(),
                    payload: payload.clone(),
                },
                default_scene_id,
            ),
            _ => Ok(false),
        }
    }
}
