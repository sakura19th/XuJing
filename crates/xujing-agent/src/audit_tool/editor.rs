//! editor
use super::*;


pub struct EditorAuditTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    project_root: PathBuf,
    llm: SharedLlmHandle,
}

impl EditorAuditTool {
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
impl Tool for EditorAuditTool {
    fn name(&self) -> &str {
        "editor_audit"
    }

    fn description(&self) -> &str {
        "以专业网文编辑视角做跨域审定：十维+跨章重复+三大逻辑窟窿+修复路由；返回【审计】报告（只读，不写库）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "focus": {
                    "type": "string",
                    "description": "用户审计要求/聚焦（卷/章/人物/设定等）"
                },
                "chapter_from": {
                    "type": "integer",
                    "description": "正文抽样起始章号（含），缺省开篇"
                },
                "chapter_to": {
                    "type": "integer",
                    "description": "正文抽样结束章号（含），缺省开篇1–3"
                }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let checklist =
            load_audit_checklist(&self.project_root, "editor_audit_checklist.json")?;
        let focus = args
            .get("focus")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let chapter_from = args.get("chapter_from").and_then(|v| v.as_i64());
        let chapter_to = args.get("chapter_to").and_then(|v| v.as_i64());

        let (
            scan_report,
            world_context,
            outline_context,
            character_context,
            shuangdian_context,
            chapter_context,
            world_delta_context,
        ) = {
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
            let world = trunc(
                &repo
                    .render_world_md_summary(&self.project_id, 40 * 1024)
                    .unwrap_or_else(|_| "（无 lore）".into()),
                10000,
            );
            let outline = trunc(
                &repo
                    .render_outline_full_block(&self.project_id)
                    .unwrap_or_else(|_| "（无大纲）".into()),
                14000,
            );
            let mut char_parts = Vec::new();
            if let Ok(chars) = repo.list_characters_with_state(&self.project_id) {
                char_parts.push("## 角色".into());
                for c in chars.iter().take(40) {
                    char_parts.push(format!(
                        "- {}（{} / {}）：驱动力={}；底线={}；弧={}\n  {}",
                        c.character.name,
                        c.character.role,
                        c.character.role_type,
                        trunc(&c.character.primary_drive, 80),
                        trunc(&c.character.bottom_line, 80),
                        trunc(&c.character.growth_arc, 80),
                        trunc(&c.character.description, 200)
                    ));
                }
            }
            if let Ok(rels) = repo.list_relationships(&self.project_id) {
                char_parts.push("## 关系".into());
                for r in rels.iter().take(40) {
                    let from_n = repo
                        .get_character_by_id(&r.from_character_id)
                        .ok()
                        .flatten()
                        .map(|c| c.name)
                        .unwrap_or_else(|| r.from_character_id.clone());
                    let to_n = repo
                        .get_character_by_id(&r.to_character_id)
                        .ok()
                        .flatten()
                        .map(|c| c.name)
                        .unwrap_or_else(|| r.to_character_id.clone());
                    char_parts.push(format!(
                        "- {from_n} → {to_n}（{}）：{}",
                        r.relation_type,
                        trunc(&r.description, 120)
                    ));
                }
            }
            let character_ctx = trunc(&char_parts.join("\n"), 10000);

            let mut shuang_parts = Vec::new();
            if let Ok(Some((title, block))) = repo.latest_shuangdian_craft_prompt(&self.project_id)
            {
                shuang_parts.push(format!("【技法 · {title}】\n{}", trunc(&block, 3000)));
            }
            if let Ok(docs) = repo.list_outline_docs(&self.project_id) {
                if let Some(doc) = docs.into_iter().next() {
                    if let Ok(vols) = repo.list_outline_volumes(&doc.id) {
                        for v in vols.iter().take(12) {
                            if !v.shuangdian_json.trim().is_empty() {
                                shuang_parts.push(format!(
                                    "卷{} {}：{}",
                                    v.volume_no,
                                    v.title,
                                    trunc(&v.shuangdian_json, 300)
                                ));
                            }
                        }
                    }
                    if let Ok(chs) = repo.list_outline_chapters(&doc.id) {
                        let with_sd: Vec<_> = chs
                            .into_iter()
                            .filter(|c| !c.shuangdian.trim().is_empty())
                            .take(40)
                            .collect();
                        for c in with_sd {
                            shuang_parts.push(format!(
                                "章{}：{}",
                                c.chapter_no,
                                trunc(&c.shuangdian, 120)
                            ));
                        }
                    }
                }
            }
            let shuang_ctx = if shuang_parts.is_empty() {
                "（无爽点数据）".into()
            } else {
                trunc(&shuang_parts.join("\n"), 6000)
            };

            let chapters = repo
                .list_chapters_for_reader(&self.project_id)
                .unwrap_or_default();
            let (cf, ct) = match (chapter_from, chapter_to) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, a),
                (None, Some(b)) => (1, b),
                (None, None) => (1, 3),
            };
            let mut ch_parts = Vec::new();
            for c in chapters
                .iter()
                .filter(|c| c.chapter_no >= cf && c.chapter_no <= ct)
                .take(30)
            {
                // 开篇章多给一点，便于前300字扫描
                let body_limit = if c.chapter_no <= 3 { 4000 } else { 2000 };
                ch_parts.push(format!(
                    "======== 第{}章 {} ========\n{}",
                    c.chapter_no,
                    if c.title.is_empty() {
                        "未命名"
                    } else {
                        &c.title
                    },
                    trunc(&c.body, body_limit)
                ));
            }
            let chapter_ctx = if ch_parts.is_empty() {
                "（尚无已写正文；仅审设定/大纲时标注开篇相关维度样本不足）".into()
            } else {
                trunc(&ch_parts.join("\n\n"), 16000)
            };

            let delta = trunc(
                &repo
                    .render_world_delta_block(&self.project_id)
                    .unwrap_or_else(|_| "（无世界增量）".into()),
                8000,
            );

            (
                scan,
                world,
                outline,
                character_ctx,
                shuang_ctx,
                chapter_ctx,
                delta,
            )
        };

        let focus_display = if focus.is_empty() {
            "（未指定；做全库编辑总审）".to_string()
        } else {
            focus.clone()
        };
        let ctx = serde_json::json!({
            "checklist": checklist,
            "scan_report": scan_report.clone(),
            "focus": focus_display,
            "world_context": world_context,
            "outline_context": outline_context,
            "character_context": character_context,
            "shuangdian_context": shuangdian_context,
            "chapter_context": chapter_context,
            "world_delta_context": world_delta_context,
        });
        let system = render_audit_template("editor_audit.jinja", &ctx)?;
        let user = if focus.is_empty() {
            "请按系统提示对当前小说库出具完整编辑审定报告，并给出【修复路由】。".to_string()
        } else {
            format!("请按系统提示做编辑审定。用户要求：{focus}")
        };
        let report =
            run_nested_audit_labeled(&self.llm, &system, &user, "审计 · editor_audit").await?;
        let routes = parse_fix_routes(&report);
        let routes_json: Vec<Value> = routes
            .iter()
            .map(|r| {
                serde_json::json!({
                    "agent": r.agent,
                    "issue": r.issue,
                    "evidence": r.evidence,
                })
            })
            .collect();
        Ok(ToolResult {
            summary: report.clone(),
            data: serde_json::json!({
                "report": report,
                "scan": scan_report,
                "fix_routes": routes_json,
            }),
        })
    }
}

