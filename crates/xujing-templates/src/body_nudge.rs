//! Body 近端提示：定点回改 nudge。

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

fn fallback_revise_nudge() -> String {
    "【本轮定点回改】\n\
     只改【AI味定点】与用户点名处；先输出【修改】…【修改结束】再输出【正文】。\n\
     禁止整章换皮；改完再调 body_audit；本轮不写库。"
        .into()
}

/// 渲染 B4 定点回改近端提示。
pub fn render_body_revise_nudge() -> String {
    match render_body_revise_nudge_inner() {
        Ok(s) if !s.trim().is_empty() => s,
        _ => fallback_revise_nudge(),
    }
}

fn render_body_revise_nudge_inner() -> Result<String, TemplateError> {
    let Some(dir) = resolve_templates_dir() else {
        return Err(TemplateError::NotFound("templates".into()));
    };
    let eng = TemplateEngine::from_dir_cached(&dir)?;
    eng.render("body_revise_nudge.jinja", &json!({}))
}

/// 确认入库用语（不触发回改 nudge）。
pub fn is_body_commit_confirm(user_input: &str) -> bool {
    let t = user_input.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_lowercase();
    let exact = [
        "通过",
        "确认写入",
        "确认入库",
        "可以入库",
        "入库",
        "写入",
        "commit",
        "yes",
        "y",
        "同意入库",
        "定稿入库",
    ];
    if exact.iter().any(|k| t == *k || lower == *k) {
        return true;
    }
    if (t.contains("通过") || t.contains("确认"))
        && (t.contains("入库") || t.contains("写入") || t.contains("拟写入") || t.chars().count() <= 12)
    {
        return true;
    }
    false
}

/// 最近助手消息含【审计】且用户不是确认入库 → 注入回改 nudge。
pub fn should_inject_body_revise_nudge(last_assistant: Option<&str>, user_input: &str) -> bool {
    if is_body_commit_confirm(user_input) {
        return false;
    }
    last_assistant
        .map(|c| c.contains("【审计】"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revise_nudge_renders() {
        let s = render_body_revise_nudge();
        assert!(s.contains("定点回改") || s.contains("【修改】"));
        assert!(s.contains("【正文】"));
    }

    #[test]
    fn revise_inject_rules() {
        let audit = "【技法】…\n【审计】第1章…【审计结束】";
        assert!(should_inject_body_revise_nudge(Some(audit), "按定点改一下"));
        assert!(!should_inject_body_revise_nudge(Some(audit), "通过"));
        assert!(!should_inject_body_revise_nudge(Some(audit), "确认入库"));
        assert!(!should_inject_body_revise_nudge(None, "改一下"));
        assert!(!should_inject_body_revise_nudge(Some("普通正文"), "改一下"));
    }
}
