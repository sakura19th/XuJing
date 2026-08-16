//! Drive 提示词渲染。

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
    xujing_assets::templates_dir().unwrap_or_else(|| project_root.join("templates"))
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

pub fn render_drive_clarify(project_root: &Path, chapter_no: i64, brief: &str) -> String {
    let ctx = json!({ "chapter_no": chapter_no, "brief": brief });
    render_named(
        project_root,
        "drive_clarify.jinja",
        &ctx,
        format!(
            "【drive · 第{chapter_no}章 · 效果澄清】\n用户要求：\n{brief}\n请核实本章效果（铰链提问或【效果】草案）。禁止细纲/正文/拟写入。"
        ),
    )
}

pub fn render_drive_clarify_continue(
    project_root: &Path,
    chapter_no: i64,
    brief: &str,
    effect_draft: &str,
    user_note: &str,
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "brief": brief,
        "effect_draft": effect_draft,
        "user_note": user_note,
    });
    render_named(
        project_root,
        "drive_clarify_continue.jinja",
        &ctx,
        format!(
            "【drive · 第{chapter_no}章 · 效果澄清续轮】\n补充：{user_note}\n上轮效果：\n{effect_draft}\n初始要求：\n{brief}\n请修订【效果】或继续提问。禁止细纲/正文。"
        ),
    )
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
    let condensed = condense_audit_report_for_revise(audit_report);
    let ctx = json!({
        "chapter_no": chapter_no,
        "audit_report": condensed,
        "beats_draft": beats_draft,
    });
    render_named(
        project_root,
        "drive_beats_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 按审计改细纲 · 第{chapter_no}章】\n审计：\n{condensed}\n原稿：\n{beats_draft}\n请按建议改出完整细纲（勿再调审计）。"
        ),
    )
}

/// 改稿轮审计报告瘦身：只保留定点小节 + 总评 + 黄灯改向，砍自拟五维与清单绿项。
/// 格式异常时回退原文。
pub fn condense_audit_report_for_revise(report: &str) -> String {
    let t = report.trim();
    if t.is_empty() {
        return String::new();
    }
    if !t.contains("【审计】") {
        return t.to_string();
    }

    const KEEP_MARKERS: &[&str] = &[
        "【程序化铁律扫描】",
        "【AI味定点】",
        "【重复定点】",
        "【浅白定点】",
        "【解释定点】",
        "【剧情丰富定点】",
        "【连续性对照摘要】",
        "【锁字核对",
    ];
    // 切分边界：所有已知小节标题
    const ALL_MARKERS: &[&str] = &[
        "【自拟五维】",
        "【清单逐项】",
        "【程序化铁律扫描】",
        "【AI味定点】",
        "【重复定点】",
        "【浅白定点】",
        "【解释定点】",
        "【剧情丰富定点】",
        "【连续性对照摘要】",
        "【锁字核对",
        "【矛盾定点】",
        "【聚焦结论",
        "【审计结束】",
    ];

    fn section_end(report: &str, start: usize, markers: &[&str]) -> usize {
        let mut end = report.len();
        for m in markers {
            if let Some(rel) = report[start..].find(m) {
                let abs = start + rel;
                if abs > start && abs < end {
                    end = abs;
                }
            }
        }
        end
    }

    let mut parts: Vec<String> = Vec::new();
    // 标题行（第 N 章审计）
    if let Some(first) = t.lines().find(|l| {
        let s = l.trim();
        s.starts_with("【审计】") || s.contains("章审计")
    }) {
        parts.push(first.trim().to_string());
    }

    for marker in KEEP_MARKERS {
        let mut cursor = 0usize;
        while let Some(rel) = t[cursor..].find(marker) {
            let start = cursor + rel;
            let end = section_end(t, start, ALL_MARKERS);
            let body = t[start..end].trim();
            if !body.is_empty() {
                parts.push(body.to_string());
            }
            cursor = end;
            if cursor >= t.len() {
                break;
            }
        }
    }

    // 黄灯改向行（改向：…）
    let mut hints: Vec<String> = Vec::new();
    for line in t.lines() {
        let s = line.trim();
        if s.starts_with("改向") && s.contains('：') {
            hints.push(s.to_string());
        }
    }
    if !hints.is_empty() {
        parts.push("【黄灯改向】".into());
        // 去重并截断
        let mut seen = std::collections::HashSet::new();
        let mut n = 0usize;
        for h in hints {
            if seen.insert(h.clone()) {
                parts.push(h);
                n += 1;
                if n >= 12 {
                    break;
                }
            }
        }
    }

    // 总评行（取最后一条）
    if let Some(summary) = t
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("总评"))
        .last()
    {
        parts.push(summary.to_string());
    }

    let joined = parts.join("\n\n");
    // 过短（几乎没切到）则回退原文
    if joined.chars().count() < 40 {
        return t.to_string();
    }
    joined
}

/// 渲染锁字清单 prompt 块（空列表返回空串）。
pub fn render_lock_terms_block(lock_terms: &[String]) -> String {
    if lock_terms.is_empty() {
        return String::new();
    }
    let items: Vec<&str> = lock_terms.iter().map(|s| s.as_str()).collect();
    format!("- {}", items.join("\n- "))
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
    let condensed = condense_audit_report_for_revise(audit_report);
    let ctx = json!({
        "chapter_no": chapter_no,
        "audit_report": condensed,
        "prose_draft": prose_draft,
        "lock_terms_block": render_lock_terms_block(lock_terms),
    });
    render_named(
        project_root,
        "drive_prose_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 按审计改正文 · 第{chapter_no}章】\n审计：\n{condensed}\n原稿：\n{prose_draft}\n{}本轮 tools 仅 db_query：可查库核对设定硬锁，禁技法选型。请【修改】+完整【正文】（勿再调审计）。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

/// 正文生成期程序化铁律预检改稿 prompt。
pub fn render_drive_prose_precheck_revise(
    project_root: &Path,
    chapter_no: i64,
    iron_scan_block: &str,
    prose_draft: &str,
    lock_terms: &[String],
) -> String {
    let ctx = json!({
        "chapter_no": chapter_no,
        "iron_scan_block": iron_scan_block,
        "prose_draft": prose_draft,
        "lock_terms_block": render_lock_terms_block(lock_terms),
    });
    render_named(
        project_root,
        "drive_prose_precheck_revise.jinja",
        &ctx,
        format!(
            "【drive · 程序化铁律预检改正文 · 第{chapter_no}章】\n{iron_scan_block}\n原稿：\n{prose_draft}\n{}请定点改正文（先否后肯→陈述；短独段并入；比喻五段至多一；段末升华→落动作/未决；三段排比→自然陈述）。输出【修改】+完整【正文】。禁止拟写入；勿调审计。",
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

/// 整章一次生成正文（细纲施工单整章写满，不再按拍分次）。
pub fn render_drive_prose_gen(
    project_root: &Path,
    chapter_no: i64,
    brief: &str,
    beats_draft: &str,
    ending_hook: &str,
    lock_terms: &[String],
    prev_chapter_state: &str,
    yellow_hints: &str,
) -> String {
    let style_excerpt = xujing_templates::style_reference_excerpt(
        Some(project_root),
        xujing_templates::STYLE_REFERENCE_EXCERPT_CHARS,
    );
    let ctx = json!({
        "chapter_no": chapter_no,
        "brief": brief,
        "beats_draft": beats_draft,
        "ending_hook": ending_hook,
        "lock_terms_block": render_lock_terms_block(lock_terms),
        "prev_chapter_state": prev_chapter_state,
        "yellow_hints": yellow_hints,
        "style_excerpt": style_excerpt,
    });
    let mut fallback = format!(
        "【drive · 生成第{chapter_no}章正文】\n要求：{brief}\n细纲施工单：\n{beats_draft}\n{}请按细纲整章一次写满 2500～3500 字；输出【正文】。禁止拟写入；禁止调用审计。",
        lock_terms_fallback(lock_terms),
    );
    if !prev_chapter_state.trim().is_empty() {
        fallback.push_str(&format!("\n上章末状态：\n{}", prev_chapter_state.trim()));
    }
    if !ending_hook.trim().is_empty() {
        fallback.push_str(&format!("\n章末 hook：{}", ending_hook.trim()));
    }
    render_named(project_root, "drive_prose_gen.jinja", &ctx, fallback)
}

// —— 以下 shot_* 渲染属旧按拍分镜编排（2026-08-16 起整章一次生成，CLI 编排已无调用方）。
// 保留以便回滚按拍模式；模板 drive_prose_shot_*.jinja 同步保留。

/// 按拍生成正文（一镜）。
pub fn render_drive_prose_shot_gen(
    project_root: &Path,
    chapter_no: i64,
    shot_index: u32,
    shot_total: u32,
    brief: &str,
    beat_summary: &str,
    pe_structure: &str,
    ending_hook: &str,
    lock_terms: &[String],
    prev_handoff: &str,
    prev_chapter_state: &str,
    yellow_hints: &str,
    is_first: bool,
    is_last: bool,
) -> String {
    let style_excerpt = xujing_templates::style_reference_excerpt(
        Some(project_root),
        xujing_templates::STYLE_REFERENCE_EXCERPT_CHARS,
    );
    let ctx = json!({
        "chapter_no": chapter_no,
        "shot_index": shot_index,
        "shot_total": shot_total,
        "brief": brief,
        "beat_summary": beat_summary,
        "pe_structure": pe_structure,
        "ending_hook": ending_hook,
        "lock_terms_block": render_lock_terms_block(lock_terms),
        "prev_handoff": prev_handoff,
        "prev_chapter_state": prev_chapter_state,
        "yellow_hints": yellow_hints,
        "is_first": is_first,
        "is_last": is_last,
        "style_excerpt": style_excerpt,
    });
    let mut fallback = format!(
        "【drive · 第{chapter_no}章 · 第{shot_index}/{shot_total}拍正文】\n要求：{brief}\n本拍：{beat_summary}\n{}只写本拍 400～800 字；输出【正文】。禁止拟写入；禁止写其它拍。",
        lock_terms_fallback(lock_terms),
    );
    if !prev_handoff.trim().is_empty() {
        fallback.push_str(&format!("\n上拍末句（须承接）：\n{}", prev_handoff.trim()));
    }
    if is_last && !ending_hook.trim().is_empty() {
        fallback.push_str(&format!("\n章末 hook：{}", ending_hook.trim()));
    }
    render_named(project_root, "drive_prose_shot_gen.jinja", &ctx, fallback)
}

/// 按拍：铁律预检改稿。
pub fn render_drive_prose_shot_precheck_revise(
    project_root: &Path,
    chapter_no: i64,
    shot_index: u32,
    shot_total: u32,
    iron_scan_block: &str,
    shot_body: &str,
    lock_terms: &[String],
) -> String {
    let style_excerpt = xujing_templates::style_reference_excerpt(
        Some(project_root),
        xujing_templates::STYLE_REFERENCE_EXCERPT_CHARS,
    );
    let ctx = json!({
        "chapter_no": chapter_no,
        "shot_index": shot_index,
        "shot_total": shot_total,
        "iron_scan_block": iron_scan_block,
        "shot_body": shot_body,
        "lock_terms_block": render_lock_terms_block(lock_terms),
        "style_excerpt": style_excerpt,
    });
    render_named(
        project_root,
        "drive_prose_shot_precheck_revise.jinja",
        &ctx,
        format!(
            "【drive · 第{chapter_no}章第{shot_index}/{shot_total}拍 · 铁律预检改稿】\n{iron_scan_block}\n本拍原稿：\n{shot_body}\n{}只改正拍；输出【修改】+【正文】（仅本拍）。禁止拟写入。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

/// 按拍：按镜级审计改稿。
pub fn render_drive_prose_shot_audit_revise(
    project_root: &Path,
    chapter_no: i64,
    shot_index: u32,
    shot_total: u32,
    audit_report: &str,
    shot_body: &str,
    beat_summary: &str,
    lock_terms: &[String],
    prev_handoff: &str,
) -> String {
    let condensed = condense_audit_report_for_revise(audit_report);
    let style_excerpt = xujing_templates::style_reference_excerpt(
        Some(project_root),
        xujing_templates::STYLE_REFERENCE_EXCERPT_CHARS,
    );
    let ctx = json!({
        "chapter_no": chapter_no,
        "shot_index": shot_index,
        "shot_total": shot_total,
        "audit_report": condensed,
        "shot_body": shot_body,
        "beat_summary": beat_summary,
        "lock_terms_block": render_lock_terms_block(lock_terms),
        "prev_handoff": prev_handoff,
        "style_excerpt": style_excerpt,
    });
    render_named(
        project_root,
        "drive_prose_shot_audit_revise.jinja",
        &ctx,
        format!(
            "【drive · 第{chapter_no}章第{shot_index}/{shot_total}拍 · 按审计改稿】\n本拍：{beat_summary}\n审计：\n{condensed}\n原稿：\n{shot_body}\n{}只改正拍；输出【修改】+【正文】。禁止拟写入；勿再调审计。",
            lock_terms_fallback(lock_terms),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condense_audit_keeps_fixpoints_drops_green_checklist() {
        let report = "\
【审计】\n\
第 3 章审计\n\
\n\
【自拟五维】\n\
1. 维名：测试 / 灯色：绿\n\
   证据：无\n\
\n\
【清单逐项】\n\
1) outline_fidelity　判定：绿\n\
   证据：ok\n\
\n\
【AI味定点】\n\
1. 位置：开篇 / 「喉头发紧」\n\
   类型：禁用词\n\
   改写方向：改动作\n\
\n\
【重复定点】\n\
无\n\
\n\
总评：黄灯\n\
【审计结束】";
        let c = condense_audit_report_for_revise(report);
        assert!(c.contains("【AI味定点】"), "{c}");
        assert!(c.contains("喉头发紧"), "{c}");
        assert!(c.contains("总评：黄灯"), "{c}");
        assert!(!c.contains("【自拟五维】"), "{c}");
        assert!(!c.contains("【清单逐项】"), "{c}");
    }

    #[test]
    fn prose_gen_is_whole_chapter() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let s = render_drive_prose_gen(
            &root,
            3,
            "写第三章",
            "1. 开场冲突 | 落点\nending_hook: 门后有人",
            "门后有人",
            &[],
            "上章末",
            "改向",
        );
        assert!(s.contains("第3章"), "{s}");
        assert!(s.contains("【正文】"), "{s}");
        assert!(s.contains("禁止拟写入"), "{s}");
        assert!(s.contains("门后有人"), "{s}");
        // 整章一次生成：不出现拍号分镜标记。
        assert!(!s.contains("第 1/"), "{s}");
        assert!(!s.contains("本拍"), "{s}");
    }
}

