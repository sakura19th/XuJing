//! maintain
use super::*;


pub struct MaintainAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl MaintainAuditTool {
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
impl Tool for MaintainAuditTool {
    fn name(&self) -> &str {
        "maintain_audit"
    }

    fn description(&self) -> &str {
        "对整库做维护审计：结合确定性体检与清单返回【审计】红/黄/绿报告（只读，不写库）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "focus": {
                    "type": "string",
                    "description": "可选聚焦（如重复角色/断链引用）"
                }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist =
            load_audit_checklist(&self.project_root, "maintain_audit_checklist.json")?;
        let focus = args
            .get("focus")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let (scan_report, world_context) = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            let scan = repo
                .render_maintain_scan_block(
                    &self.project_id,
                    xujing_db::DEFAULT_SHORT_LORE_CHARS,
                )
                .unwrap_or_else(|e| format!("（体检失败：{e}）"));
            let mut parts = Vec::new();
            parts.push(
                repo.render_world_md_summary(&self.project_id, 40 * 1024)
                    .unwrap_or_else(|_| "（无 lore）".into()),
            );
            if let Ok(chars) = repo.list_characters_with_state(&self.project_id) {
                parts.push("## 角色".into());
                for c in chars.iter().take(40) {
                    parts.push(format!(
                        "- {}（{}）：{}",
                        c.character.name,
                        c.character.role,
                        trunc(&c.character.description, 160)
                    ));
                }
            }
            if let Ok(scenes) = repo.list_scenes(&self.project_id) {
                parts.push("## 场景".into());
                for s in scenes.iter().take(20) {
                    parts.push(format!("- {}：{}", s.name, trunc(&s.description, 120)));
                }
            }
            (scan, trunc(&parts.join("\n"), 14000))
        };
        let ctx = serde_json::json!({
            "checklist": checklist,
            "scan_report": scan_report.clone(),
            "world_context": world_context,
        });
        let system = render_audit_template("maintain_audit.jinja", &ctx)?;
        let user = if focus.is_empty() {
            "请按系统提示对世界库出具完整维护审计报告。".to_string()
        } else {
            format!("请按系统提示审计世界库。聚焦：{focus}")
        };
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · maintain_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({ "report": report, "scan": scan_report }),
        })
    }
}

// ─── editor_audit ─────────────────────────────────────────
