//! 通用 pending 写回（narrative 线程）。
use super::*;

impl<'a> ProjectRepo<'a> {

    /// 事务提交 pending：写 outputs + 白名单 state_changes。
    pub fn commit_pending(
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
            let output_id = repo
                .insert_output(project_id, default_scene_id, &pending.narrative)
                .map_err(|e| WritebackError::Commit(e.to_string()))?;

            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut warnings = Vec::new();

            for change in &pending.state_changes.changes {
                match repo.apply_one_change(project_id, change, default_scene_id) {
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


    /// 把 payload 里的 scene 引用解析为真实 scene_id：
    /// - 显式 `scene_name` 优先按名查库；
    /// - `scene_id` 为 UUID 直接用；非 UUID（如中文名）按名查库；
    /// - 解析不到返回 `None`：宁可空场景，也**不把中文名当 FK 写库**导致整条 event/state 失败。
    fn resolve_change_scene_id(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
        fallback: Option<&str>,
    ) -> Result<Option<String>, DbError> {
        if let Some(name) = payload.get("scene_name").and_then(|v| v.as_str()) {
            let name = name.trim();
            if !name.is_empty() {
                if let Some(scene) = self.find_scene_by_name(project_id, name)? {
                    return Ok(Some(scene.id));
                }
                return Ok(None);
            }
        }
        if let Some(sid) = payload.get("scene_id").and_then(|v| v.as_str()) {
            let sid = sid.trim();
            if !sid.is_empty() {
                if uuid::Uuid::parse_str(sid).is_ok() {
                    return Ok(Some(sid.to_string()));
                }
                if let Some(scene) = self.find_scene_by_name(project_id, sid)? {
                    return Ok(Some(scene.id));
                }
                return Ok(None);
            }
        }
        Ok(fallback.map(str::to_string))
    }

    /// 白名单 state_changes 单条应用（narrative / worldbuild 共用）。
    pub(crate) fn apply_one_change(
        &self,
        project_id: &str,
        change: &StateChange,
        default_scene_id: Option<&str>,
    ) -> Result<bool, DbError> {
        let entity = change.entity.to_ascii_lowercase();
        let action = change.action.to_ascii_lowercase();
        let payload = &change.payload;

        match (entity.as_str(), action.as_str()) {
            ("event", "append") | ("event", "upsert") => {
                let description = payload
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or(change.summary.as_str());
                let timestamp = payload
                    .get("timestamp")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let title = payload
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let event_no = payload
                    .get("event_no")
                    .and_then(|v| v.as_i64())
                    .or_else(|| {
                        payload
                            .get("event_no")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as i64)
                    });
                let source_chapter_no = payload.get("source_chapter_no").and_then(|v| v.as_i64());
                let source_chapter_id = payload
                    .get("source_chapter_id")
                    .and_then(|v| v.as_str());
                let scene_id = self.resolve_change_scene_id(project_id, payload, default_scene_id)?;
                self.insert_event_ex(
                    project_id,
                    scene_id.as_deref(),
                    timestamp,
                    description,
                    title,
                    event_no,
                    source_chapter_no,
                    source_chapter_id,
                )?;
                Ok(true)
            }
            ("character", "update_state") | ("character_state", "upsert") => {
                let state = payload
                    .get("state")
                    .or_else(|| payload.get("current_state"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if state.is_empty() {
                    return Err(DbError::Message(
                        "character update_state 缺少 state".into(),
                    ));
                }
                let character_id = resolve_character_id(self, project_id, payload)?;
                let scene_id = self.resolve_change_scene_id(project_id, payload, default_scene_id)?;
                let label = payload
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let source_chapter_no = payload.get("source_chapter_no").and_then(|v| v.as_i64());
                let source_chapter_id = payload
                    .get("source_chapter_id")
                    .and_then(|v| v.as_str());
                let appeared_at = payload.get("appeared_at").and_then(|v| v.as_str());
                let inserted = self.append_character_state(
                    &character_id,
                    scene_id.as_deref(),
                    state,
                    label,
                    source_chapter_no,
                    source_chapter_id,
                    appeared_at,
                )?;
                if !inserted {
                    return Err(DbError::Message("与已入库一致".into()));
                }
                Ok(true)
            }
            ("character", "upsert") | ("character", "update") => {
                let ch = self.upsert_character_from_payload(project_id, payload)?;
                if let Some(state) = payload
                    .get("current_state")
                    .or_else(|| payload.get("state"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let scene_id = payload
                        .get("scene_id")
                        .and_then(|v| v.as_str())
                        .or(default_scene_id);
                    self.upsert_character_state(&ch.id, scene_id, state)?;
                }
                Ok(true)
            }
            ("scene", "update_description") | ("scene", "upsert") => {
                let name = payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let description = payload
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let id = payload.get("id").and_then(|v| v.as_str());
                if let Some(name) = name {
                    self.upsert_scene(project_id, name, description, id)?;
                    Ok(true)
                } else if let Some(id) = id {
                    self.update_scene_description(id, description)?;
                    Ok(true)
                } else if let Some(sid) = default_scene_id {
                    self.update_scene_description(sid, description)?;
                    Ok(true)
                } else {
                    Err(DbError::Message("scene 缺少 name 或 id".into()))
                }
            }
            ("lore_entry", "upsert") | ("lore_entry", "update") => {
                let entry_type = payload
                    .get("entry_type")
                    .or_else(|| payload.get("type"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("background");
                let title = payload
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let content = payload
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let meta_json = payload
                    .get("meta_json")
                    .map(|v| {
                        if v.is_string() {
                            v.as_str().unwrap_or("{}").to_string()
                        } else {
                            v.to_string()
                        }
                    })
                    .unwrap_or_else(|| "{}".into());
                if title.is_empty() {
                    return Err(DbError::Message("lore_entry 缺少 title".into()));
                }
                self.upsert_lore_entry(project_id, entry_type, title, content, &meta_json)?;
                Ok(true)
            }
            ("worldbuild_state", "upsert") | ("worldbuild_state", "update") => {
                let mut st = self
                    .get_worldbuild_state(project_id)?
                    .unwrap_or(WorldbuildState {
                        project_id: project_id.to_string(),
                        status: "in_progress".into(),
                        progress_json: "{}".into(),
                    });
                if let Some(s) = payload.get("status").and_then(|v| v.as_str()) {
                    st.status = s.to_string();
                }
                if let Some(pj) = payload.get("progress_json") {
                    st.progress_json = if pj.is_string() {
                        pj.as_str().unwrap_or("{}").to_string()
                    } else {
                        pj.to_string()
                    };
                }
                self.upsert_worldbuild_state(&st)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
