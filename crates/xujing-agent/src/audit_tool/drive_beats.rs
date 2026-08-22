//! drive_beats
use super::*;

pub struct DriveBeatsAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl DriveBeatsAuditTool {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        project_id: impl Into<String>,
        project_root: impl Into<PathBuf>,
        llm: SharedLlmHandle,
    ) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
            project_root: project_root.into(),
            llm,
        }
    }
}

#[async_trait]
impl Tool for DriveBeatsAuditTool {
    fn name(&self) -> &str {
        "drive_beats_audit"
    }

    fn description(&self) -> &str {
        "对本章细纲稿做窄审计：对照既有库一致性与可写性，返回【审计】红/黄/绿（只读不写库；禁止因后续章洞红灯）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "beats_text": {
                    "type": "string",
                    "description": "待审细纲稿（可含【细纲】标记）"
                },
                "chapter_no": {
                    "type": "integer",
                    "description": "章号"
                }
            },
            "required": ["beats_text"]
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist =
            load_audit_checklist(&self.project_root, "drive_beats_audit_checklist.json")?;
        let mut beats_text = args
            .get("beats_text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if beats_text.is_empty() {
            return Err(ToolError::Message(
                "drive_beats_audit 缺少 beats_text（请传本章细纲稿）".into(),
            ));
        }
        if let Some(inner) = extract_between_markers(&beats_text, "【细纲】", "【细纲结束】")
        {
            beats_text = inner;
        }
        let chapter_no = args
            .get("chapter_no")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(0)
            .max(1);

        let (chapter_context, world_context, prev_context) = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            let chapter_context = repo
                .render_chapter_block_by_no(&self.project_id, chapter_no)
                .unwrap_or_else(|_| {
                    format!("（第{chapter_no}章无章纲；允许无章纲开写，仅审细纲稿本身与库一致）")
                });
            let world_context = trunc(
                &repo
                    .render_world_delta_block_before(&self.project_id, chapter_no)
                    .unwrap_or_else(|_| "（无世界状态）".into()),
                6000,
            );
            let prev_context = trunc(
                &repo
                    .render_prev_chapter_for_audit(&self.project_id, chapter_no)
                    .unwrap_or_default(),
                4000,
            );
            (chapter_context, world_context, prev_context)
        };

        let ctx = serde_json::json!({
            "checklist": checklist,
            "beats_text": trunc(&beats_text, 8000),
            "chapter_context": chapter_context,
            "world_context": world_context,
            "prev_context": prev_context,
        });
        let system = render_audit_template("drive_beats_audit.jinja", &ctx)?;
        let user = format!(
            "请只审第{chapter_no}章细纲稿；禁止因缺后续章/总纲洞给红灯。出具完整【审计】报告并写总评灯色。"
        );
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · drive_beats_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({
                "report": report,
                "chapter_no": chapter_no,
            }),
        })
    }
}

pub(super) fn extract_between_markers(text: &str, start: &str, end: &str) -> Option<String> {
    let i = text.find(start)?;
    let after = &text[i + start.len()..];
    let j = after.find(end)?;
    Some(after[..j].trim().to_string())
}

// ─── outline_audit ────────────────────────────────────────
