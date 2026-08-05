//! Drive Agent：提示词组装、草稿抽取、门闩文案。

use std::path::{Path, PathBuf};

use serde_json::json;
use xujing_templates::TemplateEngine;

fn templates_dir(project_root: &Path) -> PathBuf {
    let local = project_root.join("templates");
    if local.is_dir() {
        return local;
    }
    let candidates = [
        PathBuf::from("templates"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("templates"),
    ];
    for c in candidates {
        if c.is_dir() {
            return c;
        }
    }
    project_root.join("templates")
}

fn render_named(project_root: &Path, name: &str, ctx: &serde_json::Value, fallback: String) -> String {
    if let Ok(eng) = TemplateEngine::from_dir(&templates_dir(project_root)) {
        if let Ok(s) = eng.render(name, ctx) {
            let t = s.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    fallback
}

pub fn render_drive_beats_gen(project_root: &Path, chapter_no: i64, brief: &str) -> String {
    let ctx = json!({ "chapter_no": chapter_no, "brief": brief });
    render_named(
        project_root,
        "drive_beats_gen.jinja",
        &ctx,
        format!(
            "【drive · 生成第{chapter_no}章细纲】\n用户要求：\n{brief}\n请输出【细纲】…【细纲结束】。禁止拟写入。"
        ),
    )
}

pub fn render_drive_beats_revise(
    project_root: &Path,
    chapter_no: i64,
    revise_note: &str,
    beats_draft: &str,
    last_audit: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "revise_note": revise_note,
        "beats_draft": beats_draft,
        "last_audit": last_audit,
    });
    render_named(
        project_root,
        "drive_beats_revise.jinja",
        &ctx,
        format!(
            "【drive · 修改第{chapter_no}章细纲】\n意见：{revise_note}\n原稿：\n{beats_draft}\n请输出完整新细纲。禁止拟写入。"
        ),
    )
}

pub fn render_drive_beats_audit_revise(
    project_root: &Path,
    chapter_no: i64,
    audit_report: &str,
    beats_draft: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "audit_report": audit_report,
        "beats_draft": beats_draft,
    });
    render_named(
        project_root,
        "drive_beats_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 按审计改细纲 · 第{chapter_no}章】\n审计：\n{audit_report}\n原稿：\n{beats_draft}\n请同轮改出完整细纲。"
        ),
    )
}

pub fn render_drive_prose_gen(
    project_root: &Path,
    chapter_no: i64,
    brief: &str,
    beats_draft: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "brief": brief,
        "beats_draft": beats_draft,
    });
    render_named(
        project_root,
        "drive_prose_gen.jinja",
        &ctx,
        format!(
            "【drive · 生成第{chapter_no}章正文】\n要求：{brief}\n细纲：\n{beats_draft}\n请输出【正文】。禁止拟写入。"
        ),
    )
}

pub fn render_drive_prose_revise(
    project_root: &Path,
    chapter_no: i64,
    revise_note: &str,
    prose_draft: &str,
    last_audit: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "revise_note": revise_note,
        "prose_draft": prose_draft,
        "last_audit": last_audit,
    });
    render_named(
        project_root,
        "drive_prose_revise.jinja",
        &ctx,
        format!(
            "【drive · 修改第{chapter_no}章正文】\n意见：{revise_note}\n原稿：\n{prose_draft}\n请【修改】+【正文】。禁止拟写入。"
        ),
    )
}

pub fn render_drive_prose_audit_revise(
    project_root: &Path,
    chapter_no: i64,
    audit_report: &str,
    prose_draft: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "audit_report": audit_report,
        "prose_draft": prose_draft,
    });
    render_named(
        project_root,
        "drive_prose_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 按审计改正文 · 第{chapter_no}章】\n审计：\n{audit_report}\n原稿：\n{prose_draft}\n请同轮改稿。"
        ),
    )
}

pub fn render_drive_accept(
    project_root: &Path,
    chapter_no: i64,
    prose_draft: &str,
    beats_draft: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "prose_draft": prose_draft,
        "beats_draft": beats_draft,
    });
    render_named(
        project_root,
        "drive_accept.jinja",
        &ctx,
        format!(
            "【drive · 采纳第{chapter_no}章】\n正文：\n{prose_draft}\n请输出【本轮拟写入】（chapter_body + 世界增量）。"
        ),
    )
}

/// 从助手正文抽取【细纲】…【细纲结束】；缺标记则整段（截断）。
pub fn extract_beats_draft(narrative: &str) -> String {
    if let Some(inner) = extract_between(narrative, "【细纲】", "【细纲结束】") {
        return format!("【细纲】\n{}\n【细纲结束】", inner.trim());
    }
    let t = narrative.trim();
    if t.is_empty() {
        return String::new();
    }
    trunc(t, 8000)
}

/// 从助手正文抽取【正文】块；复用 body 标记逻辑。
pub fn extract_prose_draft(narrative: &str) -> String {
    if let Some(inner) = extract_between(narrative, "【正文】", "【正文结束】") {
        return format!("【正文】\n{}\n【正文结束】", inner.trim());
    }
    if let Some(body) = crate::audit_tool::extract_body_from_markers(narrative) {
        if !body.trim().is_empty() {
            return format!("【正文】\n{body}\n【正文结束】");
        }
    }
    trunc(narrative.trim(), 12000)
}

fn extract_between(text: &str, start: &str, end: &str) -> Option<String> {
    let i = text.find(start)?;
    let after = &text[i + start.len()..];
    let j = after.find(end)?;
    Some(after[..j].to_string())
}

fn trunc(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let take: String = s.chars().take(max).collect();
    format!("{take}\n…（已截断）")
}

/// 从细纲草稿解析短名 title（`title:` 行）。
pub fn parse_drive_title(beats_or_prose: &str) -> Option<String> {
    for line in beats_or_prose.lines() {
        let t = line.trim();
        let rest = t
            .strip_prefix("title:")
            .or_else(|| t.strip_prefix("title："))?;
        let title = rest.trim().trim_matches('"').trim().to_string();
        if !title.is_empty() {
            return Some(title);
        }
    }
    None
}

/// 将细纲草稿拆成 beats 条目（编号行），供 upsert。
pub fn parse_drive_beat_summaries(beats_draft: &str) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    let mut in_beats = false;
    for line in beats_draft.lines() {
        let t = line.trim();
        if t.starts_with("beats:") || t.starts_with("beats：") {
            in_beats = true;
            continue;
        }
        if t.starts_with("ending_hook:") || t.starts_with("ending_hook：") {
            break;
        }
        if !in_beats && !t.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Some((num, rest)) = split_numbered(t) {
            in_beats = true;
            let summary = rest.trim().to_string();
            if !summary.is_empty() {
                out.push((num, summary));
            }
        }
    }
    if out.is_empty() {
        // 整段当一条
        let body = extract_between(beats_draft, "【细纲】", "【细纲结束】")
            .unwrap_or_else(|| beats_draft.to_string());
        let s = body.trim();
        if !s.is_empty() {
            out.push((1, trunc(s, 2000)));
        }
    }
    out
}

fn split_numbered(line: &str) -> Option<(i64, &str)> {
    let line = line.trim();
    let mut digits = String::new();
    let mut rest = line;
    for (i, c) in line.char_indices() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            rest = &line[i..];
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    let num: i64 = digits.parse().ok()?;
    let rest = rest
        .trim_start_matches(|c: char| c == '.' || c == '、' || c == ')' || c == '）' || c.is_whitespace());
    Some((num, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_beats_markers() {
        let n = "前言\n【细纲】\nchapter_no: 1\ntitle: 开场\nbeats:\n1. a\n【细纲结束】\n后";
        let d = extract_beats_draft(n);
        assert!(d.contains("title: 开场"));
        assert!(d.starts_with("【细纲】"));
    }

    #[test]
    fn parse_beats_numbered() {
        let d = "【细纲】\nbeats:\n1. 开场冲突\n2. 反击\nending_hook: 悬念\n【细纲结束】";
        let v = parse_drive_beat_summaries(d);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1, "开场冲突");
    }
}
