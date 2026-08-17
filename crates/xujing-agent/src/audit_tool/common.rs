//! common
use super::*;

#[derive(Debug, Clone, Deserialize)]
pub(super) struct AuditChecklistFile {
    checks: Vec<AuditCheck>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct AuditCheck {
    id: String,
    title: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    items: Vec<String>,
}

pub(super) fn resolve_config_file(project_root: &Path, name: &str) -> PathBuf {
    let in_project = project_root.join("config").join(name);
    if in_project.is_file() {
        return in_project;
    }
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config")
        .join(name);
    if from_manifest.is_file() {
        return from_manifest;
    }
    xujing_assets::config_dir()
        .map(|c| c.join(name))
        .unwrap_or(from_manifest)
}

pub(super) fn load_audit_checklist(project_root: &Path, filename: &str) -> Result<String, ToolError> {
    let path = resolve_config_file(project_root, filename);
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        ToolError::Message(format!("读取审计清单失败 {}: {e}", path.display()))
    })?;
    let parsed: AuditChecklistFile = serde_json::from_str(&raw).map_err(|e| {
        ToolError::Message(format!("解析审计清单失败 {}: {e}", path.display()))
    })?;
    let mut out = String::new();
    for c in &parsed.checks {
        out.push_str(&format!(
            "- [{}] {}（severity={}）\n",
            c.id, c.title, c.severity
        ));
        for it in &c.items {
            out.push_str(&format!("  · {it}\n"));
        }
    }
    if out.is_empty() {
        out.push_str("（清单为空）\n");
    }
    Ok(out)
}

pub(super) fn resolve_templates_dir() -> Option<PathBuf> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("templates"))
        .filter(|p| p.is_dir())
        .or_else(xujing_assets::templates_dir)
}

pub(super) fn render_audit_template(template_name: &str, ctx: &Value) -> Result<String, ToolError> {
    let Some(dir) = resolve_templates_dir() else {
        return Err(ToolError::Message("找不到 templates 目录".into()));
    };
    let eng = xujing_templates::TemplateEngine::from_dir_cached(&dir)
        .map_err(|e| ToolError::Message(e.to_string()))?;
    eng.render(template_name, ctx)
        .map_err(|e| ToolError::Message(e.to_string()))
}

/// 从工具 args 读审计严格度：`minimal` 透传，其余（含缺省/非法）回退 `strict`。
pub(super) fn audit_mode_from_args(args: &Value) -> &'static str {
    match args
        .get("mode")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
    {
        Some("minimal") => "minimal",
        _ => "strict",
    }
}

/// 若缺起止标记则包裹；已有则原样返回。
pub fn normalize_audit_report(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return "【审计】\n（审计器未返回内容）\n【审计结束】".into();
    }
    if t.contains("【审计】") && t.contains("【审计结束】") {
        return t.to_string();
    }
    format!("【审计】\n{t}\n【审计结束】")
}

pub async fn run_nested_audit(
    llm: &SharedLlmHandle,
    system_prompt: &str,
    user_hint: &str,
) -> Result<String, ToolError> {
    run_nested_audit_labeled(llm, system_prompt, user_hint, "审计 · 嵌套LLM").await
}

/// 流式嵌套审计；经 [`UiProgressBridge::global`] 推 Thinking / LlmDelta。
pub async fn run_nested_audit_labeled(
    llm: &SharedLlmHandle,
    system_prompt: &str,
    user_hint: &str,
    stage_label: &str,
) -> Result<String, ToolError> {
    let provider = llm.provider().map_err(ToolError::Message)?;
    let model = llm.model().map_err(ToolError::Message)?;
    let temperature = llm.temperature().map_err(ToolError::Message)?;
    let extra_body = llm.extra_body().map_err(ToolError::Message)?;
    let progress = UiProgressBridge::global();
    progress.thinking(stage_label);

    let request = LlmRequest {
        messages: vec![
            ChatMessage::system(system_prompt.to_string()),
            ChatMessage::user(user_hint.to_string()),
        ],
        model,
        stream: true,
        tools: None,
        temperature,
        extra_body: extra_body.clone(),
    };
    let mut stream = provider
        .stream(&request)
        .await
        .map_err(|e| ToolError::Message(e.to_string()))?;

    let mut acc = String::new();
    let mut saw_content = false;
    let mut last_thinking = std::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);

    while let Some(item) = stream.next().await {
        match item.map_err(|e| ToolError::Message(e.to_string()))? {
            LlmStreamEvent::ContentDelta { text } => {
                if !text.is_empty() {
                    saw_content = true;
                    acc.push_str(&text);
                    progress.delta(stage_label, text);
                }
            }
            LlmStreamEvent::ReasoningDelta { text } => {
                if !text.is_empty() {
                    progress.reasoning(stage_label, text);
                } else if !saw_content && last_thinking.elapsed() >= Duration::from_millis(300)
                {
                    last_thinking = std::time::Instant::now();
                    progress.thinking(stage_label);
                }
            }
            LlmStreamEvent::ToolCallDelta { .. } => {}
            LlmStreamEvent::Finished { .. } => break,
        }
    }

    // 部分 provider 流结束无 Finished；空结果时尝试一次 complete 兜底
    if acc.trim().is_empty() {
        let mut req = LlmRequest::simple(
            vec![
                ChatMessage::system(system_prompt.to_string()),
                ChatMessage::user(user_hint.to_string()),
            ],
            llm.model().map_err(ToolError::Message)?,
            false,
        );
        req.temperature = temperature;
        req.extra_body = extra_body;
        match provider.complete(&req).await {
            Ok(result) if !result.content.trim().is_empty() => {
                acc = result.content;
                progress.delta(stage_label, &acc);
            }
            Ok(_) => {}
            Err(e) => {
                let msg = e.to_string();
                if !is_benign_stream_eof_msg(&msg) {
                    return Err(ToolError::Message(msg));
                }
            }
        }
    }

    Ok(normalize_audit_report(&acc))
}

pub(super) fn trunc(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{head}…（已截断，共{n}字）")
}

/// 建设定审计用世界观上下文：lore 全文优先，角色 L1 摘要，场景简述。
/// `lore_max_bytes` 传给 `render_world_md_summary`；外层再按 `total_max_chars` 截断。
pub(super) const WORLDBUILD_AUDIT_LORE_MAX_BYTES: usize = 14000;
pub(super) const WORLDBUILD_AUDIT_TOTAL_MAX_CHARS: usize = 16000;
pub(super) const WORLDBUILD_AUDIT_CHAR_LINE_MAX: usize = 400;
pub(super) const WORLDBUILD_AUDIT_SCENE_LINE_MAX: usize = 200;

pub(super) fn format_character_audit_line(c: &xujing_db::Character, max_chars: usize) -> String {
    let mut parts = Vec::new();
    if !c.role.is_empty() {
        parts.push(c.role.clone());
    }
    if !c.role_type.is_empty() {
        parts.push(format!("类型:{}", c.role_type));
    }
    for (label, val) in [
        ("身份", &c.tag_identity),
        ("性格", &c.tag_personality),
        ("能力", &c.tag_ability),
        ("主驱", &c.primary_drive),
        ("表面", &c.surface_identity),
        ("隐藏", &c.hidden_identity),
        ("外貌", &c.appearance),
        ("底线", &c.bottom_line),
    ] {
        let t = val.trim();
        if !t.is_empty() {
            parts.push(format!("{label}:{t}"));
        }
    }
    if !c.description.trim().is_empty() {
        parts.push(c.description.trim().to_string());
    }
    let body = if parts.is_empty() {
        "-".into()
    } else {
        parts.join(" · ")
    };
    format!("- {}：{}", c.name, trunc(&body, max_chars))
}

/// 组装 worldbuild_audit 的 `world_context`（可单测）。
pub fn build_worldbuild_audit_context(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    lore_max_bytes: usize,
    total_max_chars: usize,
) -> String {
    let mut parts = Vec::new();
    parts.push(
        repo.render_world_md_summary(project_id, lore_max_bytes)
            .unwrap_or_else(|_| "（无 lore）".into()),
    );
    if let Ok(chars) = repo.list_characters_with_state(project_id) {
        parts.push("## 角色".into());
        for c in chars.iter().take(30) {
            parts.push(format_character_audit_line(
                &c.character,
                WORLDBUILD_AUDIT_CHAR_LINE_MAX,
            ));
        }
    }
    if let Ok(scenes) = repo.list_scenes(project_id) {
        parts.push("## 场景".into());
        for s in scenes.iter().take(20) {
            parts.push(format!(
                "- {}：{}",
                s.name,
                trunc(&s.description, WORLDBUILD_AUDIT_SCENE_LINE_MAX)
            ));
        }
    }
    trunc(&parts.join("\n"), total_max_chars)
}

/// 从【正文】…【正文结束】中提取正文；过短则 None。
pub fn extract_body_from_markers(text: &str) -> Option<String> {
    let start = text.find("【正文】")?;
    let rest = &text[start + "【正文】".len()..];
    let end = rest.find("【正文结束】")?;
    let body = rest[..end].trim();
    if body.chars().count() < 40 {
        return None;
    }
    Some(body.to_string())
}

/// 从本轮旁白或会话消息中找回待审正文（B3 草稿尚未入库时用）。
pub fn find_draft_chapter_text(round_content: &str, messages: &[ChatMessage]) -> Option<String> {
    if let Some(body) = extract_body_from_markers(round_content) {
        return Some(body);
    }
    let round = round_content.trim();
    if round.chars().count() >= 200 && !round.contains("【审计】") {
        return Some(round.to_string());
    }
    for m in messages.iter().rev() {
        if m.role != xujing_llm::Role::Assistant {
            continue;
        }
        if let Some(body) = extract_body_from_markers(&m.content) {
            return Some(body);
        }
    }
    None
}

/// 若 body_audit 缺 chapter_text，用本轮/会话草稿补全。
pub fn enrich_body_audit_args(
    mut args: Value,
    round_content: &str,
    messages: &[ChatMessage],
) -> Value {
    let existing = args
        .get("chapter_text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if !existing.is_empty() {
        return args;
    }
    if let Some(body) = find_draft_chapter_text(round_content, messages) {
        if let Some(obj) = args.as_object_mut() {
            obj.insert("chapter_text".into(), Value::String(body));
        } else {
            args = serde_json::json!({ "chapter_text": body });
        }
    }
    args
}

/// 统一解析待审计章号：正文与章纲必须同号。
///
/// - 显式 `chapter_no` 优先
/// - 有草稿且库中无前缀匹配 → 优先 `writing_state.current_chapter_no`（未入库草稿）
/// - 无草稿 → 重审已入库章：指针超前时回退 latest
pub fn resolve_body_audit_chapter_no(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    args_chapter_no: Option<i64>,
    chapter_text: &str,
) -> Result<i64, ToolError> {
    if let Some(n) = args_chapter_no.filter(|n| *n > 0) {
        return Ok(n);
    }
    let has_draft = !chapter_text.trim().is_empty();
    if has_draft {
        if let Ok(Some(n)) = repo.find_chapter_no_by_body_prefix(project_id, chapter_text) {
            return Ok(n);
        }
        // 草稿未入库：跟写作指针，便于对照本章章纲
        let st = repo
            .ensure_writing_state(project_id)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        return Ok(st.current_chapter_no.max(1));
    }

    // 无草稿：重审库内已写章（入库后指针常已 +1，须回落到最近有正文的章）
    let st = repo
        .ensure_writing_state(project_id)
        .map_err(|e| ToolError::Message(e.to_string()))?;
    let current = st.current_chapter_no.max(1);
    let latest = repo.latest_chapter_no(project_id).ok().flatten();

    let outline_exists = |no: i64| -> bool {
        let Some(ref doc) = st.active_doc_id else {
            return false;
        };
        repo.find_outline_chapter_by_no(doc, no)
            .ok()
            .flatten()
            .is_some()
    };

    if let Some(max) = latest {
        if current > max {
            return Ok(max);
        }
        if outline_exists(current) {
            return Ok(current);
        }
        return Ok(max);
    }
    Ok(current)
}

// ─── body_audit ───────────────────────────────────────────
