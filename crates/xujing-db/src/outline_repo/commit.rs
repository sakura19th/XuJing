//! commit
use super::*;

impl<'a> ProjectRepo<'a> {

    /// 大纲写回：只应用 state_changes，不写 outputs。
    pub fn commit_outline_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
        default_scene_id: Option<&str>,
    ) -> Result<WritebackResult, WritebackError> {
        let _ = default_scene_id;
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;

        let (applied, skipped, warnings) = {
            let repo = ProjectRepo::new(&tx);
            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut warnings = Vec::new();
            let mut ordered: Vec<&StateChange> = pending.state_changes.changes.iter().collect();
            ordered.sort_by_key(|c| outline_entity_apply_order(&c.entity));
            for change in ordered {
                if let Err(msg) = outline_body_guard(change) {
                    skipped += 1;
                    warnings.push(format!(
                        "跳过过短 {}/{}: {msg}",
                        change.entity, change.action
                    ));
                    continue;
                }
                match repo.apply_outline_change(project_id, change) {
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
                        warnings.push(format_outline_apply_err(
                            &change.entity,
                            &change.action,
                            &e,
                        ));
                    }
                }
            }
            (applied, skipped, warnings)
        };

        tx.commit()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;
        pending.committed = true;

        Ok(WritebackResult {
            output_id: String::new(),
            applied,
            skipped,
            warnings,
        })
    }

    pub fn apply_outline_change(
        &self,
        project_id: &str,
        change: &StateChange,
    ) -> Result<bool, DbError> {
        let entity_raw = change.entity.to_ascii_lowercase();
        let entity = match entity_raw.as_str() {
            "outline_docs" => "outline_doc".to_string(),
            "outline_masters" => "outline_master".to_string(),
            "outline_volumes" => "outline_volume".to_string(),
            "outline_chapters" => "outline_chapter".to_string(),
            "outline_beats" => "outline_beat".to_string(),
            "outline_refs" => "outline_ref".to_string(),
            "outline_states" => "outline_state".to_string(),
            other => other.to_string(),
        };
        let action = change.action.to_ascii_lowercase();
        let payload = &change.payload;

        let apply_outline_state = |repo: &ProjectRepo<'_>| -> Result<bool, DbError> {
            let mut st = repo.get_outline_state(project_id)?.unwrap_or(OutlineState {
                project_id: project_id.to_string(),
                status: "in_progress".into(),
                active_doc_id: None,
                progress_json: "{}".into(),
            });
            if let Some(s) = payload_str(payload, &["status"]) {
                st.status = s.to_string();
            }
            if let Some(id) = payload_str(payload, &["active_doc_id"]) {
                // 仅接受属于本项目的真实 doc，避免污染后续 resolve
                if let Some(doc) = repo.get_outline_doc(id)? {
                    if doc.project_id == project_id {
                        st.active_doc_id = Some(doc.id);
                    }
                }
            }
            if let Some(pj) = payload.get("progress_json") {
                st.progress_json = if pj.is_string() {
                    pj.as_str().unwrap_or("{}").to_string()
                } else {
                    pj.to_string()
                };
            }
            repo.upsert_outline_state(&st)?;
            Ok(true)
        };

        match (entity.as_str(), action.as_str()) {
            ("outline_doc", "upsert") => {
                let id = self.upsert_outline_doc(project_id, payload)?;
                let mut st = self.get_outline_state(project_id)?.unwrap_or(OutlineState {
                    project_id: project_id.to_string(),
                    status: "in_progress".into(),
                    active_doc_id: None,
                    progress_json: "{}".into(),
                });
                st.active_doc_id = Some(id);
                if st.status.is_empty() {
                    st.status = "in_progress".into();
                }
                self.upsert_outline_state(&st)?;
                Ok(true)
            }
            ("outline_master", "upsert") => {
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                self.upsert_outline_master(&doc_id, payload)?;
                Ok(true)
            }
            ("outline_volume", "upsert") => {
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                self.upsert_outline_volume(&doc_id, payload)?;
                Ok(true)
            }
            ("outline_chapter", "upsert") => {
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                self.upsert_outline_chapter(&doc_id, payload)?;
                Ok(true)
            }
            ("outline_beat", "upsert") => {
                let mut p = payload.clone();
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                if let Some(obj) = p.as_object_mut() {
                    obj.insert("doc_id".into(), serde_json::json!(doc_id));
                }
                self.upsert_outline_beat(&p)?;
                Ok(true)
            }
            ("outline_ref", "upsert") | ("outline_ref", "update") => {
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                self.upsert_outline_ref(&doc_id, payload)?;
                Ok(true)
            }
            ("outline_ref", "sync") => {
                let doc_id = self.resolve_or_ensure_outline_doc_id(project_id, payload)?;
                if let Some(refs) = payload.get("refs").and_then(|v| v.as_array()) {
                    for r in refs {
                        self.upsert_outline_ref(&doc_id, r)?;
                    }
                    Ok(true)
                } else {
                    self.upsert_outline_ref(&doc_id, payload)?;
                    Ok(true)
                }
            }
            ("outline_state", "upsert") | ("outline_state", "update_state") => {
                apply_outline_state(self)
            }
            ("character", "upsert") | ("character", "update") => {
                self.upsert_character_from_payload(project_id, payload)?;
                Ok(true)
            }
            ("relationship", "upsert") | ("relationship", "append") => {
                self.upsert_relationship(project_id, payload)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
