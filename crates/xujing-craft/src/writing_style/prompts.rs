//! prompts
use super::*;


pub(crate) fn build_chunk_prompt(
    templates: Option<&TemplateEngine>,
    chunk: &TextChunk,
    total: usize,
    project_root: Option<&str>,
    window_index: Option<usize>,
    window_total: Option<usize>,
) -> Result<String, EvolutionError> {
    let window_index = window_index.unwrap_or(1);
    let window_total = window_total.unwrap_or(1).max(1);
    let ctx = json!({
        "chunk_index": chunk.index,
        "chunk_total": total,
        "approx_tokens": chunk.approx_tokens,
        "chunk_text": chunk.text,
        "window_index": window_index,
        "window_total": window_total,
        "banned_words_seed": deai_seed_for(project_root),
        "style_reference": style_ref_for(project_root),
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_chunk.jinja", &ctx) {
            return Ok(s);
        }
    }
    let window_hint = if window_total > 1 {
        format!("（本窗 {window_index}/{window_total}）")
    } else {
        String::new()
    };
    Ok(format!(
        "分析第 {}/{} 段文风{window_hint}（去专名，偏氛围与感觉，提取人类指纹与禁词），输出九维 JSON。\n{}\n禁词种子：\n{}\n---\n{}\n---",
        chunk.index + 1,
        total,
        style_ref_for(project_root),
        deai_seed_for(project_root),
        chunk.text
    ))
}

pub(crate) fn build_merge_prompt(
    templates: Option<&TemplateEngine>,
    craft_types: &[CraftTypeDef],
    partials: &[Value],
    project_root: Option<&str>,
) -> Result<String, EvolutionError> {
    let types_json: Vec<_> = craft_types
        .iter()
        .map(|t| json!({"id": t.id, "description": t.description}))
        .collect();
    let partials_json = serde_json::to_string_pretty(partials)
        .map_err(|e| EvolutionError::Message(format!("partials 序列化失败：{e}")))?;
    let ctx = json!({
        "craft_types": types_json,
        "partials_json": partials_json,
        "banned_words_seed": deai_seed_for(project_root),
        "style_reference": style_ref_for(project_root),
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_merge.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok(format!(
        "合并为完整 StyleProfile JSON（九维+氛围导向+prompt_block 够用即可，去专名）：\n{}\n禁词种子：\n{}\n{partials_json}",
        style_ref_for(project_root),
        deai_seed_for(project_root)
    ))
}

pub(super) fn build_outline_prompt(
    templates: Option<&TemplateEngine>,
    title: &str,
    text: &str,
) -> Result<String, EvolutionError> {
    let ctx = json!({"chapter_title": title, "chapter_text": text});
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_chapter_outline.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok(format!("提取细纲 JSON。标题：{title}\n---\n{text}\n---"))
}

pub(super) fn build_generate_prompt(
    templates: Option<&TemplateEngine>,
    outline: &Value,
    profile: &Value,
    project_root: Option<&str>,
) -> Result<String, EvolutionError> {
    let ctx = json!({
        "outline_json": serde_json::to_string_pretty(outline).unwrap_or_default(),
        "style_profile_json": serde_json::to_string_pretty(profile).unwrap_or_default(),
        "style_reference": style_ref_for(project_root),
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_chapter_generate.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok(format!(
        "按细纲与文风档案仿写一章正文（对齐文风参考氛围）。\n{}\n细纲：{}\n文风：{}",
        style_ref_for(project_root),
        ctx["outline_json"],
        ctx["style_profile_json"]
    ))
}

pub(super) fn build_score_prompt(
    templates: Option<&TemplateEngine>,
    profile: &Value,
    original: &str,
    generated: &str,
    project_root: Option<&str>,
) -> Result<String, EvolutionError> {
    let ctx = json!({
        "style_profile_json": serde_json::to_string_pretty(profile).unwrap_or_default(),
        "original_chapter": original,
        "generated_chapter": generated,
        "style_reference": style_ref_for(project_root),
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_audit_score.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok("对比原文与仿写，输出文风评分 JSON（含氛围与参考对齐）。".into())
}

pub(super) fn build_revise_prompt(
    templates: Option<&TemplateEngine>,
    profile: &Value,
    audit: &StyleAuditReport,
    project_root: Option<&str>,
) -> Result<String, EvolutionError> {
    let audit_json = serde_json::to_value(audit)
        .map_err(|e| EvolutionError::Message(e.to_string()))?;
    let ctx = json!({
        "style_profile_json": serde_json::to_string_pretty(profile).unwrap_or_default(),
        "audit_json": serde_json::to_string_pretty(&audit_json).unwrap_or_default(),
        "banned_words_seed": deai_seed_for(project_root),
        "style_reference": style_ref_for(project_root),
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("extractor_writing_style_revise.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok("根据审计修订 StyleProfile JSON（补强氛围、人类指纹与禁词；对齐文风参考）。".into())
}

pub(crate) fn parse_json_value(raw: &str) -> Option<Value> {
    let cleaned = strip_fences(raw.trim());
    serde_json::from_str(cleaned).ok()
}

pub(super) fn strip_fences(s: &str) -> &str {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix("```json") {
        return rest.strip_suffix("```").unwrap_or(rest).trim();
    }
    if let Some(rest) = s.strip_prefix("```") {
        return rest.strip_suffix("```").unwrap_or(rest).trim();
    }
    s
}

/// 旧接口兼容：解析为单行文风档案。
pub fn parse_crafts_json(raw: &str) -> Option<WritingStyleCraft> {
    if let Some(profile) = parse_style_profile(raw) {
        return Some(profile_to_candidates(&profile));
    }
    None
}

pub(super) fn default_templates_dir() -> Option<PathBuf> {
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
