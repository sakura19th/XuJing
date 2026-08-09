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
            "【drive · 按审计改细纲 · 第{chapter_no}章】\n审计：\n{audit_report}\n原稿：\n{beats_draft}\n请按建议改出完整细纲（勿再调审计）。"
        ),
    )
}

/// 从细纲草稿抽取 lock_terms 清单。
/// 解析 `lock_terms:` 块行（`- 条目`）；块结束于 causal_notes/tone_hint/beats/ending_hook 等顶层字段。
/// 无 lock_terms 块时回退抓取 `「」` 引号短语。
pub fn extract_lock_terms(beats_draft: &str) -> Vec<String> {
    const MAX_TERM: usize = 24;
    let mut out: Vec<String> = Vec::new();
    let mut in_block = false;
    for line in beats_draft.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("lock_terms:") {
            in_block = true;
            let item = rest.trim().trim_start_matches('-').trim().to_string();
            if !item.is_empty() && item.chars().count() <= MAX_TERM {
                out.push(item);
            }
            continue;
        }
        if in_block {
            if t.is_empty() {
                continue;
            }
            let top_field = [
                "causal_notes", "tone_hint", "beats", "ending_hook", "hard_rules",
                "chapter_no", "title",
            ]
            .iter()
            .any(|k| t.starts_with(k));
            if t.contains(':') && top_field {
                in_block = false;
                continue;
            }
            let item = t.trim_start_matches('-').trim().to_string();
            if !item.is_empty() && item.chars().count() <= MAX_TERM {
                out.push(item);
            }
        }
    }
    if out.is_empty() {
        let mut seen: Vec<String> = Vec::new();
        for (i, c) in beats_draft.char_indices() {
            if c != '「' {
                continue;
            }
            let rest = &beats_draft[i + c.len_utf8()..];
            if let Some(end) = rest.find('」') {
                let p = rest[..end].trim().to_string();
                if !p.is_empty()
                    && p.chars().count() <= MAX_TERM
                    && !seen.iter().any(|x| x == &p)
                {
                    seen.push(p.clone());
                    out.push(p);
                }
            }
        }
    }
    out
}

/// 渲染锁字清单 prompt 块（空列表返回空串）。
pub fn render_lock_terms_block(lock_terms: &[String]) -> String {
    if lock_terms.is_empty() {
        return String::new();
    }
    let items: Vec<&str> = lock_terms.iter().map(|s| s.as_str()).collect();
    format!("- {}", items.join("\n- "))
}

/// 校验细纲草稿结构：须含【细纲】块、编号 beats（`beats:` 或数字行）、ending_hook 行。
/// 返回 Err(原因) 说明缺什么。
pub fn validate_beats_draft(draft: &str) -> Result<(), String> {
    if !draft.contains("【细纲】") {
        return Err("缺【细纲】标记".into());
    }
    let has_beats = draft.lines().any(|l| {
        let t = l.trim();
        t.starts_with("beats:")
            || t.starts_with("beats：")
            || t.chars().next().is_some_and(|c| c.is_ascii_digit())
    });
    if !has_beats {
        return Err("无编号 beats 条目".into());
    }
    let has_hook = draft
        .lines()
        .any(|l| l.trim().starts_with("ending_hook:") || l.trim().starts_with("ending_hook："));
    if !has_hook {
        return Err("缺 ending_hook 行".into());
    }
    Ok(())
}

pub fn render_drive_prose_gen(
    project_root: &Path,
    chapter_no: i64,
    brief: &str,
    beats_draft: &str,
    lock_terms: &[String],
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "brief": brief,
        "beats_draft": beats_draft,
        "lock_terms_block": render_lock_terms_block(lock_terms),
    });
    render_named(
        project_root,
        "drive_prose_gen.jinja",
        &ctx,
        format!(
            "【drive · 生成第{chapter_no}章正文】\n要求：{brief}\n细纲：\n{beats_draft}\n{}本轮 tools 仅 db_query：可查库核对设定硬锁，禁技法选型；禁自造缺省。请输出【正文】。禁止拟写入。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

pub fn render_drive_prose_revise(
    project_root: &Path,
    chapter_no: i64,
    revise_note: &str,
    prose_draft: &str,
    last_audit: &str,
    lock_terms: &[String],
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "revise_note": revise_note,
        "prose_draft": prose_draft,
        "last_audit": last_audit,
        "lock_terms_block": render_lock_terms_block(lock_terms),
    });
    render_named(
        project_root,
        "drive_prose_revise.jinja",
        &ctx,
        format!(
            "【drive · 修改第{chapter_no}章正文】\n意见：{revise_note}\n原稿：\n{prose_draft}\n{}本轮 tools 仅 db_query：可查库核对设定硬锁，禁技法选型。请【修改】+【正文】。禁止拟写入。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

pub fn render_drive_prose_audit_revise(
    project_root: &Path,
    chapter_no: i64,
    audit_report: &str,
    prose_draft: &str,
    lock_terms: &[String],
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "audit_report": audit_report,
        "prose_draft": prose_draft,
        "lock_terms_block": render_lock_terms_block(lock_terms),
    });
    render_named(
        project_root,
        "drive_prose_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 按审计改正文 · 第{chapter_no}章】\n审计：\n{audit_report}\n原稿：\n{prose_draft}\n{}本轮 tools 仅 db_query：可查库核对设定硬锁，禁技法选型。请【修改】+完整【正文】（勿再调审计）。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

/// 锁字 fallback 文案（模板缺失时兜底）。
fn lock_terms_fallback(lock_terms: &[String]) -> String {
    let b = render_lock_terms_block(lock_terms);
    if b.is_empty() {
        String::new()
    } else {
        format!("【锁字 · 必须原字兑现，禁近义改写】\n{b}\n\n")
    }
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

/// 从【正文】草稿拆出 (短名 title, 纯正文)。
///
/// 草稿形态：`【正文】` → `title: <短名>` → `---` → `<正文>` → `【正文结束】`。
/// 返回值 `body` **不含** title 头与 `---` 分隔，可直接写入 `chapter_body.body`；
/// title 为空时由调用方回退到细纲 title。
pub fn split_prose_draft(prose_draft: &str) -> (String, String) {
    let mut title = String::new();
    let mut body = String::new();
    let mut after_sep = false;
    for raw in prose_draft.lines() {
        let line = raw.trim_end();
        let t = line.trim();
        if t == "【正文】" || t == "【正文结束】" {
            continue;
        }
        if !after_sep {
            if let Some(rest) = t
                .strip_prefix("title:")
                .or_else(|| t.strip_prefix("title："))
            {
                let tl = rest.trim().trim_matches('"').trim();
                if !tl.is_empty() {
                    title = tl.to_string();
                }
                continue;
            }
            if t == "---" {
                after_sep = true;
                continue;
            }
        }
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(line);
    }
    (title, body)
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

    #[test]
    fn lock_terms_from_block() {
        let d = "【细纲】\nlock_terms:\n- 勿应声\n- 灵源值 30/30\nbeats:\n1. 出场\nending_hook: 石灯\n【细纲结束】";
        let v = extract_lock_terms(d);
        assert_eq!(v, vec!["勿应声".to_string(), "灵源值 30/30".to_string()]);
    }

    #[test]
    fn lock_terms_fallback_to_quotes() {
        let d = "【细纲】\nbeats:\n1. 触碰「规则之眼」\nending_hook: 石灯\n【细纲结束】";
        let v = extract_lock_terms(d);
        assert!(v.contains(&"规则之眼".to_string()));
    }

    #[test]
    fn lock_terms_blank_when_none() {
        let d = "【细纲】\nbeats:\n1. 出场\nending_hook: 石灯\n【细纲结束】";
        assert!(extract_lock_terms(d).is_empty());
    }

    #[test]
    fn validate_beats_ok_and_reject() {
        let ok = "【细纲】\nbeats:\n1. 出场\nending_hook: 石灯\n【细纲结束】";
        assert!(validate_beats_draft(ok).is_ok());
        assert!(validate_beats_draft("没有标记").is_err());
        let no_beats = "【细纲】\ntitle: 开场\nending_hook: 石灯\n【细纲结束】";
        assert!(validate_beats_draft(no_beats).is_err());
        let no_hook = "【细纲】\nbeats:\n1. 出场\n【细纲结束】";
        assert!(validate_beats_draft(no_hook).is_err());
    }

    #[test]
    fn split_prose_draft_strips_title_and_sep() {
        let draft = "【正文】\ntitle: 黄昏入盘\n---\n肺里全是一股焦糊的粉尘味，安全气囊的碎屑还沾在脸上。\n\n她睁开眼。\n【正文结束】";
        let (title, body) = split_prose_draft(draft);
        assert_eq!(title, "黄昏入盘");
        assert!(body.contains("肺里全是一股焦糊的粉尘味"));
        assert!(body.contains("她睁开眼。"));
        assert!(!body.contains("title:"), "body 不应含 title 头: {body:?}");
        assert!(!body.contains("---"), "body 不应含分隔: {body:?}");
        assert!(!body.contains("【正文"), "body 不应含标记: {body:?}");
    }

    #[test]
    fn split_prose_draft_empty_title_fallback() {
        let draft = "【正文】\n---\n她推开门。\n【正文结束】";
        let (title, body) = split_prose_draft(draft);
        assert!(title.is_empty());
        assert_eq!(body.trim(), "她推开门。");
    }
}
