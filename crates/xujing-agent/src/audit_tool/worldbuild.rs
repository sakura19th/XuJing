//! worldbuild
use super::*;


pub struct WorldbuildAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl WorldbuildAuditTool {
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
impl Tool for WorldbuildAuditTool {
    fn name(&self) -> &str {
        "worldbuild_audit"
    }

    fn description(&self) -> &str {
        "对建设定做 P3 一致性审计：对照审计清单返回【审计】红/黄/绿报告（只读，不写库）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "focus": {
                    "type": "string",
                    "description": "可选聚焦维度（如力量体系/势力）"
                },
                "mode": {
                    "type": "string",
                    "enum": ["strict", "minimal"],
                    "description": "审计严格度：strict=零通融着重审计（默认）；minimal=只查致命项，够开写即放行"
                }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist =
            load_audit_checklist(&self.project_root, "worldbuild_audit_checklist.json")?;
        let focus = args
            .get("focus")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let world_context = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            build_worldbuild_audit_context(
                &repo,
                &self.project_id,
                WORLDBUILD_AUDIT_LORE_MAX_BYTES,
                WORLDBUILD_AUDIT_TOTAL_MAX_CHARS,
            )
        };
        let ctx = serde_json::json!({
            "checklist": checklist,
            "world_context": world_context,
            "mode": audit_mode_from_args(&args),
        });
        let system = render_audit_template("worldbuild_audit.jinja", &ctx)?;
        let user = if focus.is_empty() {
            "请按系统提示对建设定出具完整一致性审计报告。".to_string()
        } else {
            format!("请按系统提示审计建设定。聚焦：{focus}")
        };
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · worldbuild_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({ "report": report }),
        })
    }
}

// ─── maintain_audit ───────────────────────────────────────
