//! Web 选区改写 user 模板。

use crate::{TemplateEngine, TemplateError};
use serde_json::json;
use std::path::PathBuf;

fn resolve_templates_dir() -> Option<PathBuf> {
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

fn fallback_selection_revise(
    selected_text: &str,
    before: &str,
    after: &str,
    instruction: &str,
    chapter_no: u32,
    routed_agent: &str,
) -> String {
    format!(
        "【本轮选区改写】\n\
         路由 Agent：{routed_agent}\n\
         章号：第{chapter_no}章\n\n\
         用户修改意见：\n{instruction}\n\n\
         选区前文：\n---\n{before}\n---\n\n\
         【选中原文】\n{selected_text}\n【选中原文结束】\n\n\
         选区后文：\n---\n{after}\n---\n\n\
         输出【技法】…【技法结束】、【修改】…【修改结束】、【改后片段】…【改后片段结束】。\n\
         只改选中片段；禁止整章；本轮不写库。"
    )
}

/// 渲染选区改写 user 提示。
pub fn render_selection_revise(
    selected_text: &str,
    before: &str,
    after: &str,
    instruction: &str,
    chapter_no: u32,
    routed_agent: &str,
) -> String {
    match render_selection_revise_inner(
        selected_text,
        before,
        after,
        instruction,
        chapter_no,
        routed_agent,
    ) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => fallback_selection_revise(
            selected_text,
            before,
            after,
            instruction,
            chapter_no,
            routed_agent,
        ),
    }
}

fn render_selection_revise_inner(
    selected_text: &str,
    before: &str,
    after: &str,
    instruction: &str,
    chapter_no: u32,
    routed_agent: &str,
) -> Result<String, TemplateError> {
    let Some(dir) = resolve_templates_dir() else {
        return Err(TemplateError::NotFound("templates".into()));
    };
    let eng = TemplateEngine::from_dir_cached(&dir)?;
    eng.render(
        "selection_revise.jinja",
        &json!({
            "selected_text": selected_text,
            "before": before,
            "after": after,
            "instruction": instruction,
            "chapter_no": chapter_no,
            "routed_agent": routed_agent,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_revise_renders_required_markers() {
        let s = render_selection_revise(
            "他走了过去。",
            "前文。",
            "后文。",
            "改得更有压迫感",
            3,
            "polish",
        );
        assert!(s.contains("选区改写") || s.contains("【改后片段】"));
        assert!(s.contains("【技法】"));
        assert!(s.contains("【修改】"));
        assert!(s.contains("【改后片段】"));
        assert!(s.contains("他走了过去。"));
        assert!(s.contains("polish"));
        assert!(s.contains("第3章"));
    }
}
