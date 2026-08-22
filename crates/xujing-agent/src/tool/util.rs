//! util
use super::*;

pub(super) fn clip(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

/// 自定义技法/逆向笔记摘要（title / brief / prompt 摘要）。
pub(super) fn format_custom_notes_summary(
    scope: &str,
    rows: &[serde_json::Value],
    query: &str,
) -> String {
    let q = query.trim().to_ascii_lowercase();
    let lines: Vec<String> = rows
        .iter()
        .filter(|r| {
            if q.is_empty() {
                return true;
            }
            let title = r.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let brief = r.get("brief").and_then(|v| v.as_str()).unwrap_or("");
            let prompt = r.get("prompt_block").and_then(|v| v.as_str()).unwrap_or("");
            let source = r.get("source_path").and_then(|v| v.as_str()).unwrap_or("");
            title.to_ascii_lowercase().contains(&q)
                || brief.to_ascii_lowercase().contains(&q)
                || prompt.to_ascii_lowercase().contains(&q)
                || source.to_ascii_lowercase().contains(&q)
        })
        .map(|r| {
            let title = r.get("title").and_then(|v| v.as_str()).unwrap_or("?");
            let brief = r.get("brief").and_then(|v| v.as_str()).unwrap_or("");
            let prompt = r.get("prompt_block").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "· {}｜brief={}｜prompt={}",
                title,
                clip(brief, 80),
                clip(prompt, 120)
            )
        })
        .collect();
    if lines.is_empty() {
        format!("调用了 db_query · {scope}：无匹配")
    } else {
        format!(
            "调用了 db_query · {scope}（{}）：\n{}",
            lines.len(),
            lines.join("\n")
        )
    }
}

pub(super) fn empty_object_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {},
        "additionalProperties": true
    })
}
