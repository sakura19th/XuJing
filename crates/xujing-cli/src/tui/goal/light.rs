//! Goal 编排子模块。
use super::*;

#[allow(dead_code)]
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
/// 自文末向前取**最后一条**固定总评（避免中间噪声盖过文末定稿）。
pub(crate) fn audit_report_light(report: &str) -> Option<AuditLight> {
    let mut last: Option<AuditLight> = None;
    for line in report.lines() {
        let t = line.trim();
        if let Some(light) = parse_summary_light_line(t) {
            last = Some(light);
        }
    }
    if last.is_some() {
        return last;
    }
    // 旧报告 / 变体回退（全文；无标准总评行时才用）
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

fn parse_summary_light_line(line: &str) -> Option<AuditLight> {
    // 标准：总评：红灯 / 总评:绿灯 / 总评红灯
    let after = if let Some(rest) = line.strip_prefix("总评：") {
        rest
    } else if let Some(rest) = line.strip_prefix("总评:") {
        rest
    } else if line.starts_with("总评红灯") || line.starts_with("总评绿灯") || line.starts_with("总评黄灯")
    {
        return if line.contains("红灯") {
            Some(AuditLight::Red)
        } else if line.contains("绿灯") {
            Some(AuditLight::Green)
        } else if line.contains("黄灯") {
            Some(AuditLight::Yellow)
        } else {
            None
        };
    } else {
        return None;
    };
    let after = after.trim();
    if after.starts_with("红灯") || after.starts_with('红') {
        Some(AuditLight::Red)
    } else if after.starts_with("绿灯") || after.starts_with('绿') {
        Some(AuditLight::Green)
    } else if after.starts_with("黄灯") || after.starts_with('黄') {
        Some(AuditLight::Yellow)
    } else {
        None
    }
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

/// 清单项段结束位置：下一 `- [`、总评行，或约 600 字节预算（字符边界）。
fn checklist_segment_end(tail: &str) -> usize {
    let mut end = floor_char_boundary(tail, tail.len().min(600));
    if let Some(e) = tail.find("\n- [").filter(|e| *e <= 800) {
        end = end.min(e);
    }
    // 勿把文末「总评：红灯」吞进末项段
    for marker in ["\n总评：", "\n总评:", "\n总评红灯", "\n总评绿灯", "\n总评黄灯"] {
        if let Some(e) = tail.find(marker) {
            end = end.min(e);
        }
    }
    // 段首即总评（极少见）
    for marker in ["总评：", "总评:", "总评红灯", "总评绿灯", "总评黄灯"] {
        if tail.starts_with(marker) {
            return 0;
        }
    }
    end
}

/// 清单项段内是否判红：只认结构化标记，禁止裸「红灯」（避免「不强制红灯」误判）。
fn segment_is_red(seg: &str) -> bool {
    ["灯色：红", "灯色:红", "须红", "必须红", "不达标", "未通过"]
        .iter()
        .any(|k| seg.contains(k))
}

/// body 审计报告中 `[ai_smell]` 清单项被判红时返回 true。
/// 定位该项到下一清单项 / 总评行（或约 600 字节、落在字符边界）之间。
pub(crate) fn body_ai_smell_red(report: &str) -> bool {
    let Some(idx) = report.find("[ai_smell]") else {
        return false;
    };
    let tail = &report[idx..];
    let end = checklist_segment_end(tail);
    let seg = &tail[..end];
    segment_is_red(seg)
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
        let budget_end = floor_char_boundary(report, (tail_from + 600).min(report.len()));
        let mut seg_end = match next {
            Some(n) if n - tail_from <= 800 => n,
            _ => budget_end,
        };
        // 勿吞入文末总评行
        let seg_tail = &report[tail_from..];
        for marker in ["\n总评：", "\n总评:", "\n总评红灯", "\n总评绿灯", "\n总评黄灯"] {
            if let Some(e) = seg_tail.find(marker) {
                let abs = tail_from + e;
                if abs < seg_end {
                    seg_end = abs;
                }
            }
        }
        let seg = &report[tail_from..seg_end];
        if segment_is_red(seg) {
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
    // 保存上一轮审计报告全文，用于红灯去重收敛判断（下方会覆盖本字段）。
    let prev_audit_report = params.goal_last_audit_report.clone();
    // ai_smell 段红 → 升级总评红灯（用户确认 hard_red），保证触发修补轮
    let mut effective_light = light;
    if is_body && !matches!(effective_light, Some(AuditLight::Red)) && body_ai_smell_red(report) {
        effective_light = Some(AuditLight::Red);
    }
    // 修补轮摘录：只提取对修补最关键的段（矛盾定点/总评/自拟五维/清单红项），
    // 替代「报告前 1800 字」——后者常截断在自拟五维，看不到矛盾定点清单。
    let excerpt: String = audit_excerpt_for_fix(report);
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
    // 红灯去重收敛：同一红项跨轮重复（本轮签名与上轮重叠）→ 修补未收敛，
    // 置 stalled 停止自动空转，交由 execute 拦截转用户介入。
    let is_red = matches!(light, Some(AuditLight::Red));
    if (is_worldbuild || is_outline)
        && is_red
        && !prev_audit_report.is_empty()
        && !params.goal_audit_fix_stalled
    {
        if let Some(item_id) = params.goal_active_item_id.clone() {
            if audit_fix_rounds_of(params, &item_id) >= 1 {
                let cur_sig = audit_red_signature(report);
                let prev_sig = audit_red_signature(&prev_audit_report);
                if audit_red_signatures_overlap(&cur_sig, &prev_sig) {
                    params.goal_audit_fix_stalled = true;
                }
            }
        }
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

/// 审计报告中的小节标题（用作文本切段边界）。
const AUDIT_SECTION_MARKERS: &[&str] = &[
    "【自拟五维】",
    "【清单逐项】",
    "【矛盾定点】",
    "【聚焦结论",
    "【审计结束】",
];

/// `report[start..]` 内下一小节标题的字节位置（找不到则到文末）。
fn audit_section_end(report: &str, start: usize) -> usize {
    let mut end = report.len();
    for m in AUDIT_SECTION_MARKERS {
        if let Some(rel) = report[start..].find(m) {
            let abs = start + rel;
            if abs > start && abs < end {
                end = abs;
            }
        }
    }
    end
}

/// 提取单个小节正文（含小节标题，到下一小节前），无内容则 `None`。
fn extract_audit_section<'a>(report: &'a str, marker: &str) -> Option<&'a str> {
    let rel = report.find(marker)?;
    let end = audit_section_end(report, rel);
    let body = report[rel..end].trim();
    if body.is_empty() {
        None
    } else {
        Some(body)
    }
}

/// 提取同名小节的全部出现（按序），无内容则跳过。
fn extract_audit_sections<'a>(report: &'a str, marker: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = report[cursor..].find(marker) {
        let start = cursor + rel;
        let end = audit_section_end(report, start);
        let body = report[start..end].trim();
        if !body.is_empty() {
            out.push(body);
        }
        cursor = end;
        if cursor >= report.len() {
            break;
        }
    }
    out
}

/// 提取文末固定总评行（`总评…` 开头），无则 `None`。
fn extract_audit_summary_line(report: &str) -> Option<&str> {
    report
        .lines()
        .map(str::trim)
        .find(|t| t.starts_with("总评"))
}

/// 提取清单逐项中判红（`segment_is_red`）的项，拼接为一段；无红项则 `None`。
fn extract_audit_red_checklist(report: &str) -> Option<String> {
    let rel = report.find("【清单逐项】")?;
    let end = audit_section_end(report, rel);
    let seg = &report[rel..end];
    let mut items: Vec<&str> = Vec::new();
    let mut cursor = 0usize;
    while let Some(r) = seg[cursor..].find("- [") {
        let from = cursor + r;
        let Some(close_rel) = seg[from..].find(']') else {
            break;
        };
        let next = seg[from + close_rel + 1..].find("- [");
        let item_end = match next {
            Some(rr) => from + close_rel + 1 + rr,
            None => seg.len(),
        };
        let item = seg[from..item_end].trim();
        if segment_is_red(item) {
            items.push(item);
        }
        match next {
            Some(rr) => cursor = from + close_rel + 1 + rr,
            None => break,
        }
    }
    if items.is_empty() {
        None
    } else {
        Some(items.join("\n"))
    }
}

/// 修补轮审计摘录：只保留对修补最关键的段落。
/// 优先级（总预算 4000 字）：【矛盾定点】> 总评行 > 【自拟五维】> 清单判红项。
/// 替代原「报告前 1800 字」截断，保证修补 agent 能看到完整矛盾清单与总评。
pub(crate) fn audit_excerpt_for_fix(report: &str) -> String {
    let budget = 4000usize;
    let mut out = String::new();
    let mut push = |out: &mut String, text: &str| {
        let remain = budget.saturating_sub(out.chars().count());
        if remain == 0 {
            return;
        }
        if !out.is_empty() {
            out.push_str("\n---\n");
        }
        if text.chars().count() > remain {
            out.push_str(&text.chars().take(remain).collect::<String>());
        } else {
            out.push_str(text);
        }
    };
    for c in extract_audit_sections(report, "【矛盾定点】") {
        push(&mut out, c);
    }
    if let Some(s) = extract_audit_summary_line(report) {
        push(&mut out, s);
    }
    if let Some(s) = extract_audit_section(report, "【自拟五维】") {
        push(&mut out, s);
    }
    if let Some(s) = extract_audit_red_checklist(report) {
        push(&mut out, &s);
    }
    if out.is_empty() {
        report.chars().take(1800).collect()
    } else {
        out
    }
}

/// 审计报告红灯签名：提取所有红灯定位（自拟五维维名 + 清单判红项键），归一化排序拼接。
/// 用于判断两轮红灯是否重复（重叠 = 修补未收敛）。
pub(crate) fn audit_red_signature(report: &str) -> String {
    let mut marks: Vec<String> = Vec::new();
    // 自拟五维：行内含「灯色：红」且可定位维名（`N. 维名：xxx / 灯色：红`）
    for line in report.lines() {
        let t = line.trim();
        if !(t.contains("灯色：红") || t.contains("灯色:红")) {
            continue;
        }
        if let Some(idx) = t.find("维名：") {
            let rest = t[idx + "维名：".len()..].split('/').next().unwrap_or("").trim();
            if !rest.is_empty() {
                marks.push(format!("五维:{rest}"));
            }
        }
    }
    // 清单逐项：`- [key]` 段内判红
    if let Some(rel) = report.find("【清单逐项】") {
        let end = audit_section_end(report, rel);
        let seg = &report[rel..end];
        let mut cursor = 0usize;
        while let Some(r) = seg[cursor..].find("- [") {
            let from = cursor + r;
            let Some(close_rel) = seg[from..].find(']') else {
                break;
            };
            let key = seg[from + 3..from + close_rel].trim().to_string();
            let next = seg[from + close_rel + 1..].find("- [");
            let item_end = match next {
                Some(rr) => from + close_rel + 1 + rr,
                None => seg.len(),
            };
            if segment_is_red(&seg[from..item_end]) && !key.is_empty() {
                marks.push(format!("清单:{key}"));
            }
            match next {
                Some(rr) => cursor = from + close_rel + 1 + rr,
                None => break,
            }
        }
    }
    marks.sort();
    marks.dedup();
    marks.join("|")
}

/// 两轮红灯签名是否重叠（任一红灯定位同时在两轮出现）。
fn audit_red_signatures_overlap(a: &str, b: &str) -> bool {
    a.split('|')
        .filter(|m| !m.is_empty())
        .any(|m| b.split('|').any(|n| n == m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report(five_dim: &str, checklist_key: &str) -> String {
        format!(
            "【审计】\n\n【自拟五维】\n1. 维名：{five_dim} / 灯色：红\n   证据：证据锚点\n   改向：修补方向\n\n---\n\n【清单逐项】\n- [{checklist_key}] 条目自洽\n  判定：红（不达标）\n  证据：xxx\n\n---\n\n【矛盾定点】\n1. 条目A：E级 / 条目B：D级最低难度\n\n---\n\n【聚焦结论】\n- 红灯须修。\n\n总评：红灯\n【审计结束】"
        )
    }

    #[test]
    fn excerpt_keeps_conflicts_and_summary() {
        let r = sample_report("金手指降格", "power_system");
        let ex = audit_excerpt_for_fix(&r);
        // 修补摘录必须保留矛盾定点与总评，不能只截报告前 1800 字
        assert!(ex.contains("【矛盾定点】"), "缺失矛盾定点：{ex}");
        assert!(ex.contains("E级"), "缺失矛盾定点内容：{ex}");
        assert!(ex.contains("总评"), "缺失总评行：{ex}");
        assert!(ex.contains("金手指降格"), "缺失自拟五维：{ex}");
    }

    #[test]
    fn red_signature_overlap_detects_repeat() {
        let r1 = sample_report("金手指降格", "power_system");
        let r2 = sample_report("金手指降格", "power_system");
        let r3 = sample_report("难度阶梯命名", "society");
        let s1 = audit_red_signature(&r1);
        let s2 = audit_red_signature(&r2);
        let s3 = audit_red_signature(&r3);
        assert!(s1.contains("五维:金手指降格"), "{s1}");
        assert!(s1.contains("清单:power_system"), "{s1}");
        assert!(
            audit_red_signatures_overlap(&s1, &s2),
            "同一红项跨轮应判定重复：{s1} vs {s2}"
        );
        assert!(
            !audit_red_signatures_overlap(&s1, &s3),
            "不同红项不应判定重复：{s1} vs {s3}"
        );
    }
}
