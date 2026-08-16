//! Drive 闭环：细纲/正文门闩与采纳写库。
//! 审计与改稿分轮：审计轮只调 audit tool 出建议；改稿轮由正文/细纲模型按审计改稿。
use super::*;
use xujing_agent::{
    condense_audit_report_for_revise, extract_lock_terms, parse_drive_ending_hook,
    render_drive_prose_gen, render_drive_prose_precheck_revise, split_prose_draft,
    validate_beats_draft, ToolCallSummary,
};
use xujing_core::StateChange;
use xujing_templates::render_iron_scan_block;

mod after_turn;
mod accept;
mod beats;
mod clarify;
mod gate;
mod prose;

pub(crate) use after_turn::*;
pub(crate) use accept::*;
pub(crate) use beats::*;
pub(crate) use clarify::*;
pub(crate) use gate::*;
pub(crate) use prose::*;

/// 从 tool_summaries 提取审计完整报告：优先审计工具摘要里带标准「总评」行的，
/// 其次审计工具摘要里任意含【审计】的；老摘要无 tool 字段时回退到文本启发式。
pub(crate) fn audit_report_from_tool_summaries(tool_summaries: &[ToolCallSummary]) -> Option<String> {
    let audit_tool_texts: Vec<&str> = tool_summaries
        .iter()
        .filter(|s| {
            s.tool
                .as_deref()
                .map(|t| t.ends_with("_audit"))
                .unwrap_or(false)
        })
        .map(|s| s.text.as_str())
        .collect();
    let pick = |find: fn(&str) -> bool| audit_tool_texts.iter().copied().find(|t| find(t));
    pick(|t| t.contains("【审计】") && t.contains("总评"))
        .or_else(|| pick(|t| t.contains("【审计】")))
        // 回退：仅对无 tool 字段的历史摘要/测试摘要按文本找；带工具名的摘要一律按工具名判定
        .or_else(|| {
            tool_summaries
                .iter()
                .filter(|s| s.tool.is_none())
                .map(|s| s.text.as_str())
                .find(|t| t.contains("【审计】") && t.contains("总评"))
        })
        .or_else(|| {
            tool_summaries
                .iter()
                .filter(|s| s.tool.is_none())
                .map(|s| s.text.as_str())
                .find(|t| t.contains("【审计】"))
        })
        .map(str::to_string)
}

pub(crate) fn persist_drive_runtime(params: &mut RunParams) {
    let _ = params.session_store.save_meta(&params.session_meta);
}

/// 细纲是否已审计且总评非红（允许进入正文）。
/// 保守：解析不出灯色（None）时返回 false，绝不把解析失败当成通过。
/// 边界项黄灯（fidelity / chapter_continuity / world_consistency 等）视为未通过。
pub(crate) fn drive_beats_audit_ok(last_audit: &str) -> bool {
    let t = last_audit.trim();
    if t.is_empty() || !t.contains("【审计】") {
        return false;
    }
    match audit_report_light(t) {
        Some(AuditLight::Green) => true,
        Some(AuditLight::Yellow) => !audit_yellow_has_boundary_issue(t),
        _ => false,
    }
}

/// 正文审计总评是否非红。
/// 保守：解析不出灯色（None）时返回 false，绝不把解析失败当成通过。
/// 边界项黄灯视为未通过（须改稿后再采纳）。
pub(crate) fn drive_prose_audit_ok(last_audit: &str) -> bool {
    let t = last_audit.trim();
    if t.is_empty() || !t.contains("【审计】") {
        return false;
    }
    match audit_report_light(t) {
        Some(AuditLight::Green) => true,
        Some(AuditLight::Yellow) => !audit_yellow_has_boundary_issue(t),
        _ => false,
    }
}

/// 边界清单项 id：黄灯也强制改稿（锁字保真 / 跨章连续 / 世界一致）。
/// 覆盖 drive 各审计域实际清单里的保真/连续/一致项：
/// 细纲 fidelity、stitch beats_coverage_order、镜审 shot_beat_coverage / shot_lock_terms。
const BOUNDARY_CHECK_IDS: &[&str] = &[
    "fidelity",
    "beats_coverage_order",
    "shot_beat_coverage",
    "shot_lock_terms",
    "chapter_continuity",
    "world_consistency",
];

/// 审计报告【清单逐项】中边界项是否判定非绿（黄/红）。
/// 匹配形如 `outline_fidelity　判定：黄` / `6) chapter_continuity　判定：黄灯`。
pub(crate) fn audit_yellow_has_boundary_issue(report: &str) -> bool {
    let t = report.trim();
    if t.is_empty() {
        return false;
    }
    for line in t.lines() {
        let s = line.trim();
        // 清单行通常含 id 与「判定」
        if !s.contains("判定") {
            continue;
        }
        let hit_id = BOUNDARY_CHECK_IDS.iter().any(|id| s.contains(id));
        if !hit_id {
            continue;
        }
        // 非绿：黄/红（含「黄灯」「红灯」「黄」「红」）
        let is_green = s.contains("判定：绿")
            || s.contains("判定:绿")
            || s.contains("判定： 绿")
            || s.contains("判定：绿灯")
            || s.contains("判定:绿灯");
        if !is_green {
            return true;
        }
    }
    false
}

/// 审计是否需要改稿：红灯，或黄灯且含边界项。
/// 纯文风/对白密度等质量黄灯不强制改稿，避免 AI 味空转。
pub(crate) fn drive_audit_needs_fix(last_audit: &str, _unattended: bool) -> bool {
    let t = last_audit.trim();
    if t.is_empty() || !t.contains("【审计】") {
        return false;
    }
    match audit_report_light(t) {
        Some(AuditLight::Red) => true,
        Some(AuditLight::Yellow) => audit_yellow_has_boundary_issue(t),
        _ => false,
    }
}

/// dsh 门闩卡片附加上下文：drive 阶段 + 审计灯色 + 定点问题 + 字数。
/// 无 drive 态返回空串（不影响其它门闩卡）。
pub(crate) fn drive_gate_context_summary(params: &RunParams) -> String {
    let Some(d) = params.session_meta.drive.as_ref() else {
        return String::new();
    };
    let light = match audit_report_light(&d.last_audit) {
        Some(AuditLight::Green) => "绿灯",
        Some(AuditLight::Yellow) => "黄灯",
        Some(AuditLight::Red) => "红灯",
        None => "无/未审计",
    };
    let mut out = format!(
        "\n[drive] 第{}章 stage={} 细纲={}字 正文={}字 审计总评：{}",
        d.chapter_no,
        d.stage.as_str(),
        d.beats_draft.chars().count(),
        d.prose_draft.chars().count(),
        light,
    );
    if matches!(
        d.stage,
        DriveStage::WaitingModifyBeats | DriveStage::WaitingModifyProse
    ) {
        out.push_str(
            "\n[drive] 上次已选「修改」但未带修改意见：请重选「修改」并在 note 逐条给定点修改意见（或改选其它选项）。",
        );
    }
    if !d.last_audit.trim().is_empty() {
        let mut fix = condense_audit_report_for_revise(&d.last_audit);
        if fix.chars().count() > 1500 {
            fix = fix.chars().skip(fix.chars().count() - 1500).collect();
        }
        out.push_str("\n[drive 审计要点]\n");
        out.push_str(fix.trim());
    }
    out
}

