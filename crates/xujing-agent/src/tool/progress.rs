//! progress
use super::*;


/// 建设定进度：读清单完成度；可选触发 reevaluate。
pub struct WorldbuildProgressTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: std::path::PathBuf,
}

impl WorldbuildProgressTool {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        project_id: impl Into<String>,
        project_root: impl Into<std::path::PathBuf>,
    ) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
            project_root: project_root.into(),
        }
    }
}

#[async_trait]
impl Tool for WorldbuildProgressTool {
    fn name(&self) -> &str {
        "worldbuild_progress"
    }

    fn description(&self) -> &str {
        "查询或重算建设定清单进度"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "reevaluate": { "type": "boolean", "description": "是否重算并持久化，默认 true" }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let reevaluate = args
            .get("reevaluate")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let (checklist, load_warns) = xujing_db::load_checklist(&self.project_root);
        let progress = if reevaluate {
            xujing_db::reevaluate_and_persist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        } else {
            xujing_db::evaluate_checklist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        };
        let (done, total) = progress.done_required_count(&checklist);
        let status = repo
            .get_worldbuild_state(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?
            .map(|s| s.status)
            .unwrap_or_else(|| "in_progress".into());
        let mut parts: Vec<String> = checklist
            .dimensions
            .iter()
            .map(|d| {
                let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
                    "✓"
                } else {
                    "·"
                };
                format!("{mark}{}", d.title)
            })
            .collect();
        if !load_warns.is_empty() {
            parts.push(format!("(warn:{})", load_warns.len()));
        }
        Ok(ToolResult {
            summary: format!(
                "调用了 worldbuild_progress · {status} {done}/{total}：{}",
                parts.join(" ")
            ),
            data: serde_json::json!({
                "status": status,
                "done": done,
                "total": total,
                "dims": progress.dims,
            }),
        })
    }
}

/// 大纲进度：读清单完成度；可选触发 reevaluate。
pub struct OutlineProgressTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: std::path::PathBuf,
}

impl OutlineProgressTool {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        project_id: impl Into<String>,
        project_root: impl Into<std::path::PathBuf>,
    ) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
            project_root: project_root.into(),
        }
    }
}

#[async_trait]
impl Tool for OutlineProgressTool {
    fn name(&self) -> &str {
        "outline_progress"
    }

    fn description(&self) -> &str {
        "查询或重算大纲清单进度"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "reevaluate": { "type": "boolean", "description": "是否重算并持久化，默认 true" }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let reevaluate = args
            .get("reevaluate")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let (checklist, load_warns) = xujing_db::load_outline_checklist(&self.project_root);
        let progress = if reevaluate {
            xujing_db::reevaluate_outline_and_persist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        } else {
            xujing_db::evaluate_outline_checklist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        };
        let (done, total) = progress.done_required_count(&checklist);
        let status = repo
            .get_outline_state(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?
            .map(|s| s.status)
            .unwrap_or_else(|| "in_progress".into());
        let mut parts: Vec<String> = checklist
            .dimensions
            .iter()
            .map(|d| {
                let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
                    "✓"
                } else {
                    "·"
                };
                format!("{mark}{}", d.title)
            })
            .collect();
        if !load_warns.is_empty() {
            parts.push(format!("(warn:{})", load_warns.len()));
        }
        Ok(ToolResult {
            summary: format!(
                "调用了 outline_progress · {status} {done}/{total}：{}",
                parts.join(" ")
            ),
            data: serde_json::json!({
                "status": status,
                "done": done,
                "total": total,
                "dims": progress.dims,
            }),
        })
    }
}

/// 正文写作进度：读清单完成度；可选触发 reevaluate。
pub struct WritingProgressTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: std::path::PathBuf,
}

impl WritingProgressTool {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        project_id: impl Into<String>,
        project_root: impl Into<std::path::PathBuf>,
    ) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
            project_root: project_root.into(),
        }
    }
}

#[async_trait]
impl Tool for WritingProgressTool {
    fn name(&self) -> &str {
        "writing_progress"
    }

    fn description(&self) -> &str {
        "查询或重算正文写作进度（当前章、章纲、前文与世界实体计数）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "reevaluate": { "type": "boolean", "description": "是否重算并持久化，默认 true" }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let reevaluate = args
            .get("reevaluate")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let (checklist, load_warns) = xujing_db::load_body_checklist(&self.project_root);
        let progress = if reevaluate {
            xujing_db::reevaluate_body_and_persist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        } else {
            xujing_db::evaluate_body_checklist(&repo, &self.project_id, &checklist)
                .map_err(|e| ToolError::Message(e.to_string()))?
        };
        let (done, total) = progress.done_required_count(&checklist);
        let st = repo
            .ensure_writing_state(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let ch_count = repo
            .count_chapters(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let items = repo
            .list_items_with_state(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?
            .len();
        let factions = repo
            .list_faction_states(&self.project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?
            .len();
        let mut parts: Vec<String> = checklist
            .dimensions
            .iter()
            .map(|d| {
                let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
                    "✓"
                } else {
                    "·"
                };
                format!("{mark}{}", d.title)
            })
            .collect();
        if !load_warns.is_empty() {
            parts.push(format!("(warn:{})", load_warns.len()));
        }
        Ok(ToolResult {
            summary: format!(
                "调用了 writing_progress · ch{} · 已写{}章 · {done}/{total}：{}",
                st.current_chapter_no,
                ch_count,
                parts.join(" ")
            ),
            data: serde_json::json!({
                "status": st.status,
                "current_chapter_no": st.current_chapter_no,
                "chapters_written": ch_count,
                "items": items,
                "factions": factions,
                "done": done,
                "total": total,
                "dims": progress.dims,
            }),
        })
    }
}
