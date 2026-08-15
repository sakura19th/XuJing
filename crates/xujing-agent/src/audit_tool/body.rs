//! body
use super::*;


pub struct BodyAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl BodyAuditTool {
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
impl Tool for BodyAuditTool {
    fn name(&self) -> &str {
        "body_audit"
    }

    fn description(&self) -> &str {
        "对本章正文做 B3 审计：对照审计清单（含跨章重复）、降低AI率约束与章纲/世界状态，返回【审计】红/黄/绿报告（含【AI味定点】与【重复定点】；只读，不写库）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "chapter_text": {
                    "type": "string",
                    "description": "待审正文（可含【正文】标记）。B3 应传本轮正文；缺省时运行时从本轮/会话草稿补全。仅重审已入库章时可留空从库读取"
                },
                "chapter_no": {
                    "type": "integer",
                    "description": "待审章号（须与正文同号）；缺省：有草稿跟写作指针，无草稿则对齐最近已写章"
                },
                "focus": {
                    "type": "string",
                    "description": "可选聚焦说明（如 Goal 计划项：五要素/第一爽点是否齐备）"
                },
                "mode": {
                    "type": "string",
                    "enum": ["strict", "minimal"],
                    "description": "审计严格度：strict=零通融着重审计（默认）；minimal=只查致命项，够推进即放行"
                },
                "beats_ref": {
                    "type": "string",
                    "description": "可选：本章细纲原文（含 lock_terms / hard_rules / 数值）。传入时以其为准逐条核对锁字/数值原字兑现，禁近义改写"
                },
                "scope": {
                    "type": "string",
                    "enum": ["full", "stitch"],
                    "description": "full=完整章审（默认）；stitch=Drive 按拍拼接后的章级换题审（不重复镜级句级文风）"
                },
                "shot_audit_digest": {
                    "type": "string",
                    "description": "可选：各拍镜级审计摘要（scope=stitch 时注入）"
                }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let audit_scope = args
            .get("scope")
            .and_then(|v| v.as_str())
            .unwrap_or("full")
            .trim()
            .to_ascii_lowercase();
        let audit_scope = if audit_scope == "stitch" {
            "stitch"
        } else {
            "full"
        };
        let checklist_file = if audit_scope == "stitch" {
            "drive_prose_stitch_checklist.json"
        } else {
            "body_audit_checklist.json"
        };
        let checklist = load_audit_checklist(&self.project_root, checklist_file)?;
        let mut chapter_text = args
            .get("chapter_text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if let Some(extracted) = extract_body_from_markers(&chapter_text) {
            chapter_text = extracted;
        }
        let args_chapter_no = args.get("chapter_no").and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        });

        let (audit_chapter_no, chapter_context, world_context, db_body, prev_chapter_context, earlier_chapters_context, crafts_full_block, style_seed) = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| ToolError::Message(e.to_string()))?;
            let repo = ProjectRepo::new(&conn);
            let audit_no = resolve_body_audit_chapter_no(
                &repo,
                &self.project_id,
                args_chapter_no,
                &chapter_text,
            )?;
            let chapter_context = repo
                .render_chapter_block_by_no(&self.project_id, audit_no)
                .unwrap_or_else(|_| format!("（无法加载第{audit_no}章章纲）"));
            let world_context = trunc(
                &repo
                    .render_world_delta_block_before(&self.project_id, audit_no + 1)
                    .unwrap_or_else(|_| "（无世界状态）".into()),
                6000,
            );
            let prev_raw = repo
                .render_prev_chapter_for_audit(&self.project_id, audit_no)
                .unwrap_or_default();
            // 上章正文与本章同上限：尽量完整，超长才截断
            let prev_chapter_context = if prev_raw.trim().is_empty() {
                String::new()
            } else {
                trunc(&prev_raw, 24000)
            };
            let earlier_raw = repo
                .render_earlier_chapters_for_repetition_audit(&self.project_id, audit_no, 3)
                .unwrap_or_default();
            let earlier_chapters_context = if earlier_raw.trim().is_empty() {
                String::new()
            } else {
                trunc(&earlier_raw, 8000)
            };
            let crafts_full_block = trunc(
                &repo
                    .render_body_audit_crafts_full(&self.project_id)
                    .unwrap_or_else(|_| "（技法档案未加载）".into()),
                12000,
            );
            let mut db_body = String::new();
            if chapter_text.is_empty() {
                let st = repo.ensure_writing_state(&self.project_id).ok();
                let doc_id = st.and_then(|s| s.active_doc_id);
                if let Some(doc) = doc_id {
                    if let Ok(Some(ch)) = repo.get_chapter_by_no(&self.project_id, &doc, audit_no) {
                        db_body = ch.body;
                    }
                }
                if db_body.is_empty() {
                    let row: Option<String> = conn
                        .query_row(
                            "SELECT body FROM chapters WHERE project_id=?1 AND chapter_no=?2
                             ORDER BY updated_at DESC LIMIT 1",
                            rusqlite::params![self.project_id, audit_no],
                            |r| r.get(0),
                        )
                        .ok();
                    if let Some(b) = row {
                        db_body = b;
                    }
                }
            }
            let style_seed = xujing_context::premise_style_seed(
                &repo,
                &self.project_id,
                Some(&self.project_root),
            );
            (
                audit_no,
                chapter_context,
                world_context,
                db_body,
                prev_chapter_context,
                earlier_chapters_context,
                crafts_full_block,
                style_seed,
            )
        };
        if chapter_text.is_empty() {
            chapter_text = db_body;
        }
        if chapter_text.trim().is_empty() {
            return Err(ToolError::Message(format!(
                "body_audit 缺少第{audit_chapter_no}章待审正文：请先输出【正文】再审计，或传入 chapter_text；重审已入库章请确认该章已有正文"
            )));
        }

        let beats_ref = args
            .get("beats_ref")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let beats_ref_block = if beats_ref.is_empty() {
            String::new()
        } else {
            trunc(&beats_ref, 4000)
        };
        let shot_audit_digest = args
            .get("shot_audit_digest")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let shot_audit_digest = if shot_audit_digest.is_empty() {
            String::new()
        } else {
            trunc(&shot_audit_digest, 8000)
        };

        let mut ctx = serde_json::json!({
            "checklist": checklist,
            "chapter_no": audit_chapter_no,
            "chapter_context": chapter_context,
            "world_context": world_context,
            "chapter_text": trunc(&chapter_text, 24000),
            "prev_chapter_context": prev_chapter_context,
            "earlier_chapters_context": earlier_chapters_context,
            "crafts_full_block": crafts_full_block,
            "beats_ref_block": beats_ref_block,
            "shot_audit_digest": shot_audit_digest,
            "audit_scope": audit_scope,
            "mode": audit_mode_from_args(&args),
            "style_reference_block": xujing_templates::render_style_guidance_block(
                Some(&self.project_root),
                !crafts_full_block.contains("〔文风〕未注入"),
                false,
                style_seed.as_deref(),
            ),
            "deai_block": xujing_templates::render_deai_block(Some(&self.project_root)),
            "iron_scan_block": xujing_templates::render_iron_scan_block(
                &chapter_text,
                audit_mode_from_args(&args),
            ),
        });
        if audit_chapter_no > 1 {
            ctx.as_object_mut()
                .unwrap()
                .insert("prev_chapter_no".into(), serde_json::json!(audit_chapter_no - 1));
        }
        let system = render_audit_template("body_audit.jinja", &ctx)?;
        let focus = args
            .get("focus")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let user = if audit_scope == "stitch" {
            format!(
                "请按系统提示对第{audit_chapter_no}章做 **stitch 章级审计**（勿重复镜级句级文风）。\
文末务必单独一行固定总评（`总评：红灯`/`总评：黄灯`/`总评：绿灯`）。"
            )
        } else if focus.is_empty() {
            format!(
                "请按系统提示对第{audit_chapter_no}章正文出具完整审计报告（章纲与正文须同号；若有上一章衔接参考须审查连续性；若有去重参考须审查跨章内容重复）。\
文末务必单独一行固定总评（`总评：红灯`/`总评：黄灯`/`总评：绿灯`），缺行将被判审计无效并自动重审。\
开篇/铺垫章（如第 1 章）验收只定位「信息差建立 / 暗爽苗头 / 悬念落位」，禁止因「收益未兑现 / 爽点未达峰」判红。"
            )
        } else {
            format!(
                "请按系统提示对第{audit_chapter_no}章正文出具审计报告（章纲与正文须同号；若有上一章衔接参考须审查连续性；若有去重参考须审查跨章内容重复）。\
聚焦要求（须作为验收口径，总评须反映该范围是否达标）：{focus}\
禁止建议「无需重写/跳过重写/现稿可直接采用」；是否覆盖重写由编排写项决定。\
文末务必单独一行固定总评（`总评：红灯`/`总评：黄灯`/`总评：绿灯`），缺行将被判审计无效并自动重审。\
开篇/铺垫章（如第 1 章）验收只定位「信息差建立 / 暗爽苗头 / 悬念落位」，禁止因「收益未兑现 / 爽点未达峰」判红。"
            )
        };
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · body_audit").await?;
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({
                "report": report,
                "chapter_no": audit_chapter_no,
                "scope": audit_scope,
            }),
        })
    }
}

// ─── drive_beats_audit ─────────────────────────────────────
