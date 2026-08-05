//! outline
use super::*;


pub struct OutlineAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl OutlineAuditTool {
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
impl Tool for OutlineAuditTool {
    fn name(&self) -> &str {
        "outline_audit"
    }

    fn description(&self) -> &str {
        "对当前大纲做一致性审计：对照清单返回【审计】红/黄/绿（只读）；仅用户主动要求时用；非致命洞与未开写后续章不挡冻结"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "scope_note": {
                    "type": "string",
                    "description": "可选审计范围说明（如仅卷1）"
                },
                "mode": {
                    "type": "string",
                    "enum": ["strict", "minimal"],
                    "description": "审计严格度：strict=零通融着重审计（默认）；minimal=只查致命项，够推进即放行"
                }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist = load_audit_checklist(&self.project_root, "outline_audit_checklist.json")?;
        let scope = args
            .get("scope_note")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let (outline_context, lore_context, shuangdian) = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            // scope_note 含章号（如“审计15-18章”）时按目标章优先渲染，避免目标章被整体截断
            let focus_nos = parse_chapter_nos_from_text(scope);
            let outline = trunc(
                &(if focus_nos.is_empty() {
                    repo.render_outline_full_block(&self.project_id)
                } else {
                    repo.render_outline_full_block_scoped(&self.project_id, &focus_nos)
                })
                .unwrap_or_else(|_| "（无大纲）".into()),
                16000,
            );
            let lore = trunc(
                &repo
                    .render_world_md_summary(&self.project_id, 40)
                    .unwrap_or_else(|_| "（无设定）".into()),
                8000,
            );
            let shuang = match repo.latest_shuangdian_craft_prompt(&self.project_id) {
                Ok(Some((title, block))) => trunc(&format!("【{title}】\n{block}"), 4000),
                _ => "（未注入）".into(),
            };
            (outline, lore, shuang)
        };
        let ctx = serde_json::json!({
            "checklist": checklist,
            "outline_context": outline_context,
            "lore_context": lore_context,
            "shuangdian": shuangdian,
            "mode": audit_mode_from_args(&args),
        });
        let system = render_audit_template("outline_audit.jinja", &ctx)?;
        let user = if scope.is_empty() {
            "请按系统提示对当前大纲出具完整审计报告。".to_string()
        } else {
            format!(
                "请按系统提示审计大纲。范围说明（须作为本轮验收口径，总评须明确反映该范围是否达标；\
禁止只做无关全局巡检后敷衍交差）：{scope}"
            )
        };
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · outline_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({ "report": report }),
        })
    }
}

// ─── worldbuild_audit ─────────────────────────────────────
