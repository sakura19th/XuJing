//! Goal 编排子模块。
use super::*;

pub(crate) fn audit_report_is_red(report: &str) -> bool {
    matches!(audit_report_light(report), Some(AuditLight::Red))
}

#[allow(dead_code)]
pub(crate) fn audit_report_is_green(report: &str) -> bool {
    matches!(audit_report_light(report), Some(AuditLight::Green))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuditLight {
    Red,
    Yellow,
    Green,
}

/// 解析审计报告总评灯色；无总评行则 `None`。
pub(crate) fn audit_report_light(report: &str) -> Option<AuditLight> {
    // 优先认固定总评行（避免中间 lamp=red 噪声盖过文末总评）
    if report.contains("总评：红灯") || report.contains("总评:红灯") || report.contains("总评红灯")
    {
        return Some(AuditLight::Red);
    }
    if report.contains("总评：绿灯") || report.contains("总评:绿灯") {
        return Some(AuditLight::Green);
    }
    if report.contains("总评：黄灯") || report.contains("总评:黄灯") {
        return Some(AuditLight::Yellow);
    }
    // 旧报告 / 变体回退
    if report.contains("【总评】红")
        || report.contains("lamp=red")
        || report.contains("lamp=\"red\"")
        || report.contains("总评灯色：红")
        || report.contains("总评灯色:红")
        || report.contains("审计结果：不通过")
        || report.contains("审计结果:不通过")
    {
        return Some(AuditLight::Red);
    }
    None
}

/// 将 byte index 下压到最近合法 UTF-8 字符边界（含 0 / len）。
fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// body 审计报告中 `[ai_smell]` 清单项被判红时返回 true。
/// 定位该项到下一清单项（或约 600 字节、落在字符边界）之间，命中「灯色：红/须红/必须红/红灯/不达标/未通过」即判红。
pub(crate) fn body_ai_smell_red(report: &str) -> bool {
    let Some(idx) = report.find("[ai_smell]") else {
        return false;
    };
    let tail = &report[idx..];
    let end = tail
        .find("\n- [")
        .filter(|e| *e <= 800)
        .unwrap_or_else(|| floor_char_boundary(tail, tail.len().min(600)));
    let seg = &tail[..end];
    ["灯色：红", "灯色:红", "须红", "必须红", "红灯", "不达标", "未通过"]
        .iter()
        .any(|k| seg.contains(k))
}

/// 判定审计红灯是否**全部**落在文风类清单项（`ai_smell` / `style_taboo`）。
/// 用于 Unattended 模式下修补轮用尽后的分级采纳：只红文风类可默认采纳，事实/世界一致性红则不采纳。
/// 任一非文风类清单项判红、或无法定位到判红清单项时均返回 false（保守，绝不误放行）。
pub(crate) fn audit_red_is_style_only(report: &str) -> bool {
    let mut style_red = false;
    let mut non_style_red = false;
    let mut cursor = 0usize;
    loop {
        let Some(rel) = report[cursor..].find("- [") else {
            break;
        };
        let start = cursor + rel;
        let Some(close_rel) = report[start..].find(']') else {
            break;
        };
        let key = report[start + 3..start + close_rel].trim();
        let tail_from = start + close_rel + 1;
        let next = report[tail_from..].find("- [").map(|r| tail_from + r);
        let seg_end = match next {
            Some(n) if n - tail_from <= 800 => n,
            // 约 600 字节预算，须落在字符边界（中文报告 +600 易切到字中间）
            _ => floor_char_boundary(report, (tail_from + 600).min(report.len())),
        };
        let seg = &report[tail_from..seg_end];
        let red = ["灯色：红", "灯色:红", "须红", "必须红", "红灯", "不达标", "未通过"]
            .iter()
            .any(|k| seg.contains(k));
        if red {
            if matches!(key, "ai_smell" | "style_taboo") {
                style_red = true;
            } else {
                non_style_red = true;
            }
        }
        cursor = next.unwrap_or(report.len());
    }
    style_red && !non_style_red
}

pub(crate) fn apply_audit_flags_from_report(
    params: &mut RunParams,
    kind: &str,
    report: &str,
    body_chapter_no: Option<i64>,
) {
    let light = audit_report_light(report);
    let is_worldbuild = kind.contains("worldbuild");
    let is_outline = kind.contains("outline");
    let is_body = kind.contains("body") || kind == "body_audit";
    // ai_smell 段红 → 升级总评红灯（用户确认 hard_red），保证触发修补轮
    let mut effective_light = light;
    if is_body && !matches!(effective_light, Some(AuditLight::Red)) && body_ai_smell_red(report) {
        effective_light = Some(AuditLight::Red);
    }
    let excerpt: String = report.chars().take(1800).collect();
    if is_worldbuild || is_outline || is_body {
        params.goal_last_audit_excerpt = excerpt;
        params.goal_last_audit_report = report.chars().take(6000).collect();
    }
    if light.is_none() {
        // 无固定总评行：不置 done，交由 handle_goal_audit_report_outcome 计数
        return;
    }
    // 有合法总评：清当前审计项的 invalid 计数
    if let Some(item_id) = params.goal_active_item_id.clone().or_else(|| {
        params
            .session_meta
            .goal
            .as_ref()
            .and_then(|g| g.first_pending_item().map(|i| i.id.clone()))
    }) {
        clear_goal_audit_invalid(params, &item_id);
    }
    if is_worldbuild {
        params.goal_worldbuild_audit_done = true;
        params.goal_worldbuild_audit_red = matches!(light, Some(AuditLight::Red));
        params.goal_worldbuild_audit_green = matches!(light, Some(AuditLight::Green));
    }
    if is_outline {
        // 仅当能解析总评时才标记 done（禁止仅凭工具名假绿）
        params.goal_outline_audit_done = true;
        params.goal_outline_audit_red = matches!(light, Some(AuditLight::Red));
        params.goal_outline_audit_green = matches!(light, Some(AuditLight::Green));
    }
    if is_body {
        params.goal_body_audit_done = true;
        params.goal_body_audit_red = matches!(effective_light, Some(AuditLight::Red));
        params.goal_body_audit_green = matches!(effective_light, Some(AuditLight::Green));
        // 任意灯色均记入已审计章（ready 不要求绿灯）；禁止用入库后 +1 的写作指针
        let ch = body_chapter_no
            .or_else(|| parse_chapter_no_from_text(report))
            .or_else(|| build_domain_snapshot(params).latest_chapter_with_body());
        if let Some(ch) = ch.filter(|n| *n > 0) {
            if !params.goal_body_audited_chapters.contains(&ch) {
                params.goal_body_audited_chapters.push(ch);
            }
            let light_str = match effective_light {
                Some(AuditLight::Red) => "red",
                Some(AuditLight::Yellow) => "yellow",
                Some(AuditLight::Green) => "green",
                None => "none",
            };
            upsert_goal_body_audit_light(params, ch, light_str);
        }
    }
    // 审计黄灯：抽取改向/修复建议行，注入下一项 nudge 一次后清空
    if is_worldbuild || is_outline || is_body {
        if matches!(effective_light, Some(AuditLight::Yellow)) {
            let hints = extract_audit_yellow_hints(report);
            if !hints.is_empty() {
                params.goal_last_audit_yellow_hints = Some(hints);
            }
        }
    }
}

/// 从审计报告抽取黄灯项的改向/修复建议行（截断约 800 字）。
pub(crate) fn extract_audit_yellow_hints(report: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in report.lines() {
        let t = line.trim();
        if !t.starts_with("改向") || !t.contains('：') {
            continue;
        }
        let rest = t.trim_start_matches("改向").trim_start_matches('：').trim();
        if rest.is_empty() {
            continue;
        }
        out.push(rest.to_string());
    }
    let mut joined = String::new();
    for s in out {
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(&s);
        if joined.chars().count() >= 800 {
            break;
        }
    }
    joined.chars().take(800).collect()
}
