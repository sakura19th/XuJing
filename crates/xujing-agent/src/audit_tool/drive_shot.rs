//! drive_shot_audit：单拍镜级窄审计。
use super::*;

pub struct DriveShotAuditTool {
    project_root: PathBuf,
    conn: Arc<Mutex<rusqlite::Connection>>,
    project_id: String,
    llm: SharedLlmHandle,
}

impl DriveShotAuditTool {
    pub fn new(
        project_root: impl Into<PathBuf>,
        conn: Arc<Mutex<rusqlite::Connection>>,
        project_id: impl Into<String>,
        llm: SharedLlmHandle,
    ) -> Self {
        Self {
            project_root: project_root.into(),
            conn,
            project_id: project_id.into(),
            llm,
        }
    }
}

#[async_trait]
impl Tool for DriveShotAuditTool {
    fn name(&self) -> &str {
        "drive_shot_audit"
    }

    fn description(&self) -> &str {
        "对 Drive 当前一拍正文做镜级窄审计（文风/本拍细纲/接缝/锁字）；只读不写库；不审整章跨章项"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "shot_text": {
                    "type": "string",
                    "description": "待审本拍正文（可含【正文】标记）"
                },
                "chapter_no": { "type": "integer", "description": "章号" },
                "shot_index": { "type": "integer", "description": "拍序号（1-based）" },
                "shot_total": { "type": "integer", "description": "本章拍总数" },
                "beat_summary": { "type": "string", "description": "本拍细纲摘要行" },
                "ending_hook": { "type": "string", "description": "章末 hook（末拍对照）" },
                "lock_terms": { "type": "string", "description": "锁字清单文本" },
                "prev_handoff": { "type": "string", "description": "上拍末句续写锚" },
                "mode": {
                    "type": "string",
                    "enum": ["strict", "minimal"],
                    "description": "审计严格度（默认 strict）"
                }
            },
            "required": ["shot_text", "chapter_no", "shot_index", "shot_total", "beat_summary"]
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist =
            load_audit_checklist(&self.project_root, "drive_shot_audit_checklist.json")?;
        let mut shot_text = args
            .get("shot_text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if let Some(extracted) = extract_body_from_markers(&shot_text) {
            shot_text = extracted;
        }
        if shot_text.trim().is_empty() {
            return Err(ToolError::Message(
                "drive_shot_audit 缺少 shot_text（请传本拍正文）".into(),
            ));
        }
        let chapter_no = args
            .get("chapter_no")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(1)
            .max(1);
        let shot_index = args
            .get("shot_index")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_i64().map(|n| n.max(0) as u64))
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(1)
            .max(1) as u32;
        let shot_total = args
            .get("shot_total")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_i64().map(|n| n.max(0) as u64))
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(shot_index as u64)
            .max(1) as u32;
        let beat_summary = args
            .get("beat_summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let ending_hook = args
            .get("ending_hook")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let lock_terms_block = args
            .get("lock_terms")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let prev_handoff = args
            .get("prev_handoff")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let is_last = shot_index >= shot_total;
        let mode = audit_mode_from_args(&args);
        let style_seed = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            xujing_context::premise_style_seed(&repo, &self.project_id, Some(&self.project_root))
        };

        let ctx = serde_json::json!({
            "checklist": checklist,
            "chapter_no": chapter_no,
            "shot_index": shot_index,
            "shot_total": shot_total,
            "beat_summary": beat_summary,
            "ending_hook": ending_hook,
            "lock_terms_block": lock_terms_block,
            "prev_handoff": prev_handoff,
            "shot_text": trunc(&shot_text, 6000),
            "is_last": is_last,
            "mode": mode,
            "style_reference_block": xujing_templates::render_style_guidance_block(
                Some(&self.project_root),
                false,
                false,
                style_seed.as_deref(),
            ),
            "deai_block": xujing_templates::render_deai_block(Some(&self.project_root)),
            "iron_scan_block": xujing_templates::render_iron_scan_block(&shot_text, mode),
        });
        let system = render_audit_template("drive_shot_audit.jinja", &ctx)?;
        let user = format!(
            "请只审第{chapter_no}章第{shot_index}/{shot_total}拍正文；禁止因缺其它拍给红灯。出具完整【审计】并写总评灯色。"
        );
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · drive_shot_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({
                "report": report,
                "chapter_no": chapter_no,
                "shot_index": shot_index,
                "shot_total": shot_total,
            }),
        })
    }
}
