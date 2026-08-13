//! Drive 闭环：细纲/正文门闩与采纳写库。
//! 审计与改稿分轮：审计轮只调 audit tool 出建议；改稿轮由正文/细纲模型按审计改稿。
use super::*;
use xujing_agent::{
    extract_lock_terms, render_drive_prose_gen_ex, render_drive_prose_precheck_revise,
    split_prose_draft, validate_beats_draft, ToolCallSummary,
};
use xujing_core::StateChange;
use xujing_templates::render_iron_scan_block;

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

pub(crate) fn maybe_rewrite_drive_user_text(params: &mut RunParams, text: String) -> String {
    let Some(drive) = params.session_meta.drive.as_ref() else {
        return text;
    };
    let stage = drive.stage;
    let chapter_no = drive.chapter_no;
    let beats = drive.beats_draft.clone();
    let prose = drive.prose_draft.clone();
    let last_audit = drive.last_audit.clone();
    let lock_terms = drive.lock_terms.clone();
    match stage {
        DriveStage::WaitingModifyBeats => {
            if let Some(d) = params.session_meta.drive.as_mut() {
                d.stage = DriveStage::ReviseBeats;
            }
            persist_drive_runtime(params);
            render_drive_beats_revise(
                &params.project_root,
                chapter_no,
                &text,
                &beats,
                &last_audit,
            )
        }
        DriveStage::WaitingModifyProse => {
            if let Some(d) = params.session_meta.drive.as_mut() {
                d.stage = DriveStage::ReviseProse;
            }
            persist_drive_runtime(params);
            render_drive_prose_revise(
                &params.project_root,
                chapter_no,
                &text,
                &prose,
                &last_audit,
                &lock_terms,
            )
        }
        _ => text,
    }
}

/// 细纲是否已审计且总评非红（允许进入正文）。
/// 保守：解析不出灯色（None）时返回 false，绝不把解析失败当成通过。
/// 边界项黄灯（outline_fidelity / chapter_continuity / world_consistency）视为未通过。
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
const BOUNDARY_CHECK_IDS: &[&str] = &[
    "outline_fidelity",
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
fn drive_audit_needs_fix(last_audit: &str, _unattended: bool) -> bool {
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

/// 组装「上章末状态」块：上章正文末尾 + 人物最新状态（source < 本章）。
/// 第 1 章或无上章正文时返回空串。
pub(crate) fn build_prev_chapter_state_block(params: &RunParams, chapter_no: i64) -> String {
    if chapter_no <= 1 {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(body) = load_chapter_body_text(params, chapter_no - 1) {
        let tail = tail_chars(&body, 220);
        if !tail.trim().is_empty() {
            parts.push(format!(
                "上章（第{}章）正文末尾：\n{}",
                chapter_no - 1,
                tail.trim()
            ));
        }
    }
    if let Ok(conn) = params.conn.lock() {
        let repo = ProjectRepo::new(&conn);
        if let Ok(chars) =
            repo.list_characters_with_state_before(&params.project_id, Some(chapter_no))
        {
            let mut lines: Vec<String> = Vec::new();
            for c in chars.iter().take(8) {
                let st = c.current_state.trim();
                if st.is_empty() {
                    continue;
                }
                let label = if c.label.trim().is_empty() {
                    String::new()
                } else {
                    format!("（{}）", c.label.trim())
                };
                let clipped: String = st.chars().take(120).collect();
                lines.push(format!("- {}{}：{}", c.character.name, label, clipped));
            }
            if !lines.is_empty() {
                parts.push(format!(
                    "人物最新状态（截至第{}章开写前）：\n{}",
                    chapter_no,
                    lines.join("\n")
                ));
            }
        }
    }
    parts.join("\n\n")
}

fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let skip = n - max;
    s.chars().skip(skip).collect()
}

/// 启动细纲审计轮：只调 `drive_beats_audit`，禁止同轮改稿。
pub(crate) fn start_drive_beats_audit(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::AuditBeats;
    }
    persist_drive_runtime(params);
    lines.push(sys("Drive · 审计细纲（只出修改建议，不改稿）…"));
    let nudge = format!(
        "【drive · 审计细纲 · 第{}章】\n\
请调用 drive_beats_audit（beats_text=下方细纲，chapter_no={}）。\n\
收到 tool 返回的【审计】后：可简短复述要点，**禁止**输出新【细纲】、禁止同轮改稿、禁止拟写入。\n\
复述时**必须保留 tool 输出的固定总评行原样**（单独一行：`总评：红灯` / `总评：黄灯` / `总评：绿灯`），供编排层解析灯色。\n\
改稿由编排层下一轮交给生成模型。\n\n\
当前细纲：\n{}",
        drive.chapter_no, drive.chapter_no, drive.beats_draft
    );
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 按审计报告改细纲（生成模型；无 audit tool）。
/// `hint` 非空时附加到 nudge 末尾（如「上轮输出非【细纲】稿」）。
pub(crate) fn start_drive_beats_audit_revise(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    hint: &str,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::ReviseBeats;
        d.beats_audit_fix_count = d.beats_audit_fix_count.saturating_add(1);
    }
    persist_drive_runtime(params);
    let round = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.beats_audit_fix_count)
        .unwrap_or(1);
    lines.push(sys(format!(
        "Drive · 按审计改细纲（第 {round}/{DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮，生成模型）…"
    )));
    let nudge = render_drive_beats_audit_revise(
        &params.project_root,
        drive.chapter_no,
        &drive.last_audit,
        &drive.beats_draft,
    );
    let nudge = if hint.is_empty() {
        nudge
    } else {
        format!("{nudge}\n\n{}{}", "【提示】", hint)
    };
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 启动正文生成（须细纲审计非红）。
pub(crate) fn start_drive_prose_gen(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) -> bool {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return false;
    };
    if !drive_beats_audit_ok(&drive.last_audit) {
        lines.push(sys(
            "细纲须先审计且总评非红，才能生成正文。正在切入细纲审计…",
        ));
        start_drive_beats_audit(
            params,
            ui_mode,
            lines,
            turn,
            tools,
            gen_tx,
            follow_bottom,
        );
        return false;
    }
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::GenProse;
        d.prose_audit_fix_count = 0;
        d.prose_precheck_fix_count = 0;
    }
    persist_drive_runtime(params);
    lines.push(sys(format!(
        "Drive · 第{}章 · 按已审细纲写正文（drive_prose 模型）…",
        drive.chapter_no
    )));
    let prev_state = build_prev_chapter_state_block(params, drive.chapter_no);
    let yellow_hints = drive.last_audit_yellow_hints.clone();
    let nudge = render_drive_prose_gen_ex(
        &params.project_root,
        drive.chapter_no,
        &drive.brief,
        &drive.beats_draft,
        &drive.lock_terms,
        &prev_state,
        &yellow_hints,
    );
    // 黄灯要点只注入一次
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.last_audit_yellow_hints.clear();
    }
    persist_drive_runtime(params);
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
    true
}

/// 程序化铁律预检改稿轮（生成后、进 body_audit 前）。
pub(crate) fn start_drive_prose_precheck_revise(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    iron_scan_block: &str,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::ReviseProse;
        d.prose_precheck_fix_count = d.prose_precheck_fix_count.saturating_add(1);
    }
    persist_drive_runtime(params);
    let round = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.prose_precheck_fix_count)
        .unwrap_or(1);
    lines.push(sys(format!(
        "Drive · 程序化铁律预检未过 · 改正文（第 {round}/{DRIVE_MAX_PRECHECK_FIX_ROUNDS} 轮，drive_prose）…"
    )));
    let nudge = render_drive_prose_precheck_revise(
        &params.project_root,
        drive.chapter_no,
        iron_scan_block,
        &drive.prose_draft,
        &drive.lock_terms,
    );
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 启动正文审计轮：只调 `body_audit`，禁止同轮改稿。
pub(crate) fn start_drive_prose_audit(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::AuditProse;
    }
    persist_drive_runtime(params);
    lines.push(sys("Drive · 审计正文（只出修改建议，不改稿）…"));
    let beats_ref = if drive.beats_draft.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n\n细纲原文（beats_ref · 锁字/数值以原文为准）：\n{}",
            drive.beats_draft
        )
    };
    let nudge = format!(
        "【drive · 审计正文 · 第{}章】\n\
请调用 body_audit（chapter_text=下方正文，chapter_no={}{}）。\n\
收到 tool 返回的【审计】后：可简短复述要点，**禁止**输出新【正文】、禁止【修改】清单、禁止同轮改稿、禁止拟写入。\n\
复述时**必须保留 tool 输出的固定总评行原样**（单独一行：`总评：红灯` / `总评：黄灯` / `总评：绿灯`），供编排层解析灯色。\n\
改稿由编排层下一轮交给 drive_prose 正文模型。\n\n\
当前正文：\n{}{}",
        drive.chapter_no, drive.chapter_no, if beats_ref.is_empty() { "" } else { "，beats_ref=下方细纲原文" }, drive.prose_draft, beats_ref
    );
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 按审计报告改正文（drive_prose 模型；无 audit tool）。
pub(crate) fn start_drive_prose_audit_revise(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::ReviseProse;
        d.prose_audit_fix_count = d.prose_audit_fix_count.saturating_add(1);
    }
    persist_drive_runtime(params);
    let round = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.prose_audit_fix_count)
        .unwrap_or(1);
    lines.push(sys(format!(
        "Drive · 按审计改正文（第 {round}/{DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮，drive_prose 模型）…"
    )));
    let nudge = render_drive_prose_audit_revise(
        &params.project_root,
        drive.chapter_no,
        &drive.last_audit,
        &drive.prose_draft,
        &drive.lock_terms,
    );
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

fn show_drive_beats_gate(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    audited: bool,
) {
    let tip = if audited {
        "Drive 细纲已审计。请选择：修改 / 再审计 / 生成正文。"
    } else {
        "Drive 细纲稿已就绪。请选择：修改 / 审计 / 生成正文。"
    };
    lines.push(sys(tip));
    let audit_label = if audited { "再审计" } else { "审计" };
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        choice3_request(
            "drive_beats",
            "细纲门闩",
            "本章细纲如何处理？",
            "修改",
            "输入修改意见后改细纲",
            audit_label,
            "对照库审计（只出建议；改稿另轮）",
            "生成正文",
            "须审计非红后按细纲写正文",
        ),
        UserInputPurpose::DriveBeatsGate,
    );
}

fn show_drive_prose_gate(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    audited: bool,
) {
    let tip = if audited {
        "Drive 正文已审计。请选择：修改 / 再审计 / 采纳。"
    } else {
        "Drive 正文稿已就绪。请选择：修改 / 审计 / 采纳。"
    };
    lines.push(sys(tip));
    let audit_label = if audited { "再审计" } else { "审计" };
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        choice3_request(
            "drive_prose",
            "正文门闩",
            "本章正文如何处理？",
            "修改",
            "输入修改意见后改正文",
            audit_label,
            "对照库审计（只出建议；改稿由正文模型另轮）",
            "采纳",
            "写入正文+细纲+世界增量",
        ),
        UserInputPurpose::DriveProseGate,
    );
}

pub(crate) fn maybe_enter_drive_gate_after_turn(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
    tool_summaries: &[ToolCallSummary],
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) -> bool {
    let unattended = goal_unattended(params);
    let Some(drive) = params.session_meta.drive.as_mut() else {
        return false;
    };
    let stage = drive.stage;

    if stage.awaits_beats_gate() {
        // 审计轮：只保存【审计】，不覆盖细纲草稿（审计侧禁止出新细纲）
        if matches!(stage, DriveStage::AuditBeats) {
            // 优先用审计 tool 完整输出（含标准总评行），复述作回退
            let audit_text = audit_report_from_tool_summaries(tool_summaries)
                .unwrap_or_else(|| narrative.to_string());
            if audit_text.contains("【审计】") {
                drive.last_audit = audit_text.clone();
                // 黄灯改向要点：钉入后续正文生成 prompt
                let hints = extract_audit_yellow_hints(&audit_text);
                if !hints.is_empty() {
                    drive.last_audit_yellow_hints = hints;
                }
            }
        } else {
            let draft = extract_beats_draft(narrative);
            if !draft.trim().is_empty() {
                drive.beats_draft = draft;
            }
            // gen/revise 后清审计，强制再审；并刷新锁字清单
            if matches!(stage, DriveStage::GenBeats | DriveStage::ReviseBeats) {
                drive.last_audit.clear();
                drive.lock_terms = extract_lock_terms(&drive.beats_draft);
            }
        }
        let chapter_no = drive.chapter_no;
        let last_audit = drive.last_audit.clone();
        let fix_count = drive.beats_audit_fix_count;
        let beats_draft = drive.beats_draft.clone();
        persist_drive_runtime(params);

        // 细纲 gen/revise 后：先校验结构；无效直接开改稿轮（不审），有效才自动审计
        if matches!(stage, DriveStage::GenBeats | DriveStage::ReviseBeats) {
            // 结构校验（只读草稿副本；drive 借用于此结束）
            let structure_err = validate_beats_draft(&beats_draft).err();
            if let Some(reason) = structure_err {
                if fix_count < DRIVE_MAX_AUDIT_FIX_ROUNDS {
                    lines.push(sys(format!(
                        "Drive · 第{chapter_no}章细纲结构无效（{reason}），交生成模型重出…"
                    )));
                    start_drive_beats_audit_revise(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                        "上轮输出未形成完整【细纲】稿（须含编号 beats 与 ending_hook 行），请只输出完整新细纲。",
                    );
                    return true;
                }
                lines.push(sys(format!(
                    "Drive · 细纲结构无效且已达 {DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮上限（{reason}），请人工修改。"
                )));
                show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, false);
                return true;
            }
            if unattended {
                lines.push(sys(format!(
                    "Drive · 第{chapter_no}章细纲就绪 · 无人值守自动审计…"
                )));
            } else {
                lines.push(sys(format!(
                    "Drive · 第{chapter_no}章细纲就绪 · 默认进入审计…"
                )));
            }
            start_drive_beats_audit(
                params,
                ui_mode,
                lines,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }

        // AuditBeats：需改稿则另开改稿轮；非红且结构有效可进正文；否则门闩
        if matches!(stage, DriveStage::AuditBeats) {
            // 结构校验：审计非红但细纲结构无效 → 视为不过，强制进改稿轮
            let structure_valid = validate_beats_draft(&beats_draft).is_ok();
            if drive_audit_needs_fix(&last_audit, unattended)
                && fix_count < DRIVE_MAX_AUDIT_FIX_ROUNDS
            {
                lines.push(sys(
                    "Drive · 细纲审计需改 · 交生成模型按建议改稿…",
                ));
                start_drive_beats_audit_revise(
                    params,
                    ui_mode,
                    lines,
                    turn,
                    tools,
                    gen_tx,
                    follow_bottom,
                    "",
                );
                return true;
            }
            if !structure_valid {
                if fix_count < DRIVE_MAX_AUDIT_FIX_ROUNDS {
                    lines.push(sys(
                        "Drive · 细纲审计虽非红但结构无效，交生成模型重出…",
                    ));
                    start_drive_beats_audit_revise(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                        "上轮细纲结构无效（须含编号 beats 与 ending_hook 行），请只输出完整新细纲。",
                    );
                    return true;
                }
                lines.push(sys(
                    "Drive · 细纲结构无效已达上限，请人工修改或再审计。",
                ));
                show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, true);
                return true;
            }
            if drive_beats_audit_ok(&last_audit) {
                if unattended {
                    lines.push(sys(
                        "Drive · 细纲审计非红 · 无人值守自动生成正文…",
                    ));
                    let _ = start_drive_prose_gen(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                    return true;
                }
            } else if fix_count >= DRIVE_MAX_AUDIT_FIX_ROUNDS {
                lines.push(sys(format!(
                    "Drive · 细纲审计改稿已达 {DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮上限，请人工修改或再审计。"
                )));
            }
            show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, true);
            return true;
        }

        show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, false);
        return true;
    }

    if stage.awaits_prose_gate() {
        // 审计轮：只保存【审计】，不覆盖正文草稿
        if matches!(stage, DriveStage::AuditProse) {
            // 优先用审计 tool 完整输出（含标准总评行），复述作回退
            let audit_text = audit_report_from_tool_summaries(tool_summaries)
                .unwrap_or_else(|| narrative.to_string());
            if audit_text.contains("【审计】") {
                drive.last_audit = audit_text;
            }
        } else {
            let draft = extract_prose_draft(narrative);
            if !draft.trim().is_empty() {
                drive.prose_draft = draft;
            }
            if matches!(stage, DriveStage::GenProse | DriveStage::ReviseProse) {
                // 改稿后清审计，须再审才采纳（无人值守路径会自动审）
                drive.last_audit.clear();
            }
        }
        let chapter_no = drive.chapter_no;
        let last_audit = drive.last_audit.clone();
        let fix_count = drive.prose_audit_fix_count;
        persist_drive_runtime(params);

        // 正文 gen/revise 后：先程序化铁律预检；未过且未达上限 → 预检改稿轮；否则无人值守默认审计 / 人手开门闩
        if matches!(stage, DriveStage::GenProse | DriveStage::ReviseProse) {
            let prose_draft = params
                .session_meta
                .drive
                .as_ref()
                .map(|d| d.prose_draft.clone())
                .unwrap_or_default();
            let precheck_count = params
                .session_meta
                .drive
                .as_ref()
                .map(|d| d.prose_precheck_fix_count)
                .unwrap_or(0);
            let (_, body_only) = split_prose_draft(&prose_draft);
            let body_for_scan = if body_only.trim().is_empty() {
                prose_draft.clone()
            } else {
                body_only
            };
            let iron = scan_iron_violations(&body_for_scan);
            if !iron.passed() && precheck_count < DRIVE_MAX_PRECHECK_FIX_ROUNDS {
                let block = render_iron_scan_block(&body_for_scan, "strict");
                lines.push(sys(format!(
                    "Drive · 第{chapter_no}章正文未过程序化铁律预检（{} 处），先改再审…",
                    iron.violations.len()
                )));
                start_drive_prose_precheck_revise(
                    params,
                    ui_mode,
                    lines,
                    turn,
                    tools,
                    gen_tx,
                    follow_bottom,
                    &block,
                );
                return true;
            }
            if unattended {
                lines.push(sys(format!(
                    "Drive · 第{chapter_no}章正文就绪 · 无人值守自动审计…"
                )));
                start_drive_prose_audit(
                    params,
                    ui_mode,
                    lines,
                    turn,
                    tools,
                    gen_tx,
                    follow_bottom,
                );
                return true;
            }
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, false);
            return true;
        }

        // AuditProse：需改稿则另开 drive_prose 改稿轮
        if matches!(stage, DriveStage::AuditProse) {
            if drive_audit_needs_fix(&last_audit, unattended)
                && fix_count < DRIVE_MAX_AUDIT_FIX_ROUNDS
            {
                lines.push(sys(
                    "Drive · 正文审计需改 · 交 drive_prose 模型按建议改稿…",
                ));
                start_drive_prose_audit_revise(
                    params,
                    ui_mode,
                    lines,
                    turn,
                    tools,
                    gen_tx,
                    follow_bottom,
                );
                return true;
            }
            if !drive_prose_audit_ok(&last_audit)
                && fix_count >= DRIVE_MAX_AUDIT_FIX_ROUNDS
            {
                // 修补轮用尽：仅文风类红灯且无人值守 → 默认采纳，避免改不完的 AI 味死循环
                if unattended && audit_red_is_style_only(&last_audit) {
                    lines.push(sys(format!(
                        "Drive · 正文审计改稿已达 {DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮上限，红灯仅文风类且无人值守，默认采纳…"
                    )));
                    start_drive_accept(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                    return true;
                }
                lines.push(sys(format!(
                    "Drive · 正文审计改稿已达 {DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮上限，请人工修改或再审计。"
                )));
            }
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, true);
            return true;
        }

        show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, false);
        return true;
    }
    false
}

pub(crate) fn handle_drive_slash(
    arg: &str,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if arg.is_empty() || arg == "status" {
        if let Some(d) = params.session_meta.drive.as_ref() {
            lines.push(sys(format!(
                "Drive · 第{}章 · stage={} · 细纲{}字 · 正文{}字",
                d.chapter_no,
                d.stage.as_str(),
                d.beats_draft.chars().count(),
                d.prose_draft.chars().count()
            )));
        } else {
            lines.push(sys("Drive 未启动。用法：/drive <章号> [写作要求]"));
        }
        return;
    }
    let mut parts = arg.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    let Ok(chapter_no) = first.parse::<i64>() else {
        lines.push(err("用法：/drive <章号> [写作要求] 或 /drive status"));
        return;
    };
    if chapter_no < 1 {
        lines.push(err("章号须 ≥ 1"));
        return;
    }
    let brief = if rest.is_empty() {
        format!("写第{chapter_no}章")
    } else {
        rest.to_string()
    };
    if let Err(e) = begin_drive_chapter(
        params,
        chapter_no,
        &brief,
        None,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    ) {
        lines.push(err(e));
    }
}

pub(crate) fn begin_drive_chapter(
    params: &mut RunParams,
    chapter_no: i64,
    brief: &str,
    goal_item_id: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) -> Result<(), String> {
    set_writing_chapter(params, chapter_no)?;
    // 幂等守卫：手动路径（无 goal_item_id）且该章已有正文 → 弹确认，防误覆盖已写章
    if goal_item_id.is_none() && chapter_has_body_in_db(params, chapter_no)? {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::WaitingRewriteConfirm;
            d.chapter_no = chapter_no;
            d.brief = brief.to_string();
            d.goal_item_id = goal_item_id.clone();
        }
        persist_drive_runtime(params);
        lines.push(sys(format!(
            "Drive · 第{chapter_no}章已有正文。重写采纳后将覆盖原稿，请确认…"
        )));
        enter_or_llm_gate(
            ui_mode,
            lines,
            params,
            gen_tx,
            follow_bottom,
            yes_no_request(
                "drive_rewrite",
                "重写确认",
                &format!("第{chapter_no}章已有正文，是否重写覆盖？"),
                "继续重写",
                "清空草稿，重新走 细纲→审计→正文→采纳 闭环",
                "取消",
                "不启动 Drive，保持现状",
            ),
            UserInputPurpose::DriveRewriteConfirm,
        );
        return Ok(());
    }
    params.status.agent_thread = "drive".into();
    params.session_force_main = false;
    persist_agent_thread(params);
    let mut rt = DriveRuntime::start(chapter_no, brief);
    rt.goal_item_id = goal_item_id;
    params.session_meta.drive = Some(rt);
    persist_drive_runtime(params);
    let nudge = render_drive_beats_gen(&params.project_root, chapter_no, brief);
    lines.push(sys(format!(
        "Drive · 第{chapter_no}章 · 生成细纲（草稿不入库）…"
    )));
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
    Ok(())
}

/// 该章是否已有入库正文（幂等守卫查询；doc 缺失时按 project+chapter 兜底）。
fn chapter_has_body_in_db(params: &RunParams, chapter_no: i64) -> Result<bool, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let doc_id = match repo.get_outline_state(&params.project_id) {
        Ok(Some(ol)) => ol.active_doc_id,
        _ => None,
    };
    if let Some(did) = doc_id {
        if let Ok(Some(ch)) = repo.get_chapter_by_no(&params.project_id, &did, chapter_no) {
            return Ok(!ch.body.trim().is_empty());
        }
    }
    let row: Option<String> = conn
        .query_row(
            "SELECT body FROM chapters WHERE project_id=?1 AND chapter_no=?2
             ORDER BY updated_at DESC LIMIT 1",
            rusqlite::params![params.project_id, chapter_no],
            |r| r.get(0),
        )
        .ok();
    Ok(row.map(|b| !b.trim().is_empty()).unwrap_or(false))
}

/// 重写确认门闩：继续重写 → 清草稿重走闭环；取消 → 保持现状。
pub(crate) fn handle_drive_rewrite_gate(
    resp: &UserInputResponse,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let label = resp.selected_label("drive_rewrite").unwrap_or("");
    let (chapter_no, brief, goal_item_id) = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| (d.chapter_no, d.brief.clone(), d.goal_item_id.clone()))
        .unwrap_or((0, String::new(), None));
    if !label.contains("重写") {
        lines.push(sys(format!(
            "已取消重写。第{chapter_no}章保持现状，Drive 未启动。"
        )));
        params.session_meta.drive = None;
        persist_drive_runtime(params);
        return;
    }
    params.status.agent_thread = "drive".into();
    params.session_force_main = false;
    persist_agent_thread(params);
    let mut rt = DriveRuntime::start(chapter_no, &brief);
    rt.goal_item_id = goal_item_id;
    params.session_meta.drive = Some(rt);
    persist_drive_runtime(params);
    let nudge = render_drive_beats_gen(&params.project_root, chapter_no, &brief);
    lines.push(sys(format!(
        "Drive · 第{chapter_no}章 · 重新生成细纲（草稿不入库）…"
    )));
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn handle_drive_beats_gate(
    resp: &UserInputResponse,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let label = resp.selected_label("drive_beats").unwrap_or("");
    if label.contains("修改") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::WaitingModifyBeats;
        }
        persist_drive_runtime(params);
        lines.push(sys("请输入细纲修改意见后发送。"));
        return;
    }
    if label.contains("审计") {
        start_drive_beats_audit(
            params,
            ui_mode,
            lines,
            turn,
            tools,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    // 生成正文：须细纲审计非红
    let _ = start_drive_prose_gen(
        params,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn handle_drive_prose_gate(
    resp: &UserInputResponse,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let label = resp.selected_label("drive_prose").unwrap_or("");
    if label.contains("修改") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::WaitingModifyProse;
        }
        persist_drive_runtime(params);
        lines.push(sys("请输入正文修改意见后发送。"));
        return;
    }
    if label.contains("审计") {
        start_drive_prose_audit(
            params,
            ui_mode,
            lines,
            turn,
            tools,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    start_drive_accept(
        params,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 采纳正文：stage=Accepting 后渲染采纳 nudge 并启动生成轮（写库由编排层执行）。
pub(crate) fn start_drive_accept(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::Accepting;
    }
    persist_drive_runtime(params);
    let nudge = render_drive_accept(
        &params.project_root,
        drive.chapter_no,
        &drive.prose_draft,
        &drive.beats_draft,
    );
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn apply_drive_accept_outline_with_repo(
    repo: &ProjectRepo<'_>,
    params: &RunParams,
    pending: &mut PendingWriteback,
) -> Result<(), String> {
    let Some(drive) = params.session_meta.drive.as_ref() else {
        return Ok(());
    };
    let chapter_no = drive.chapter_no;
    let title = parse_drive_title(&drive.prose_draft)
        .or_else(|| parse_drive_title(&drive.beats_draft))
        .unwrap_or_else(|| "未命名".into());
    let ending_hook = drive
        .beats_draft
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("ending_hook:")
                .or_else(|| l.trim().strip_prefix("ending_hook："))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default();
    let core_event = parse_drive_beat_summaries(&drive.beats_draft)
        .first()
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let beats = parse_drive_beat_summaries(&drive.beats_draft);
    let chapter_id = repo
        .ensure_outline_chapter_for_drive(
            &params.project_id,
            chapter_no,
            &title,
            &core_event,
            &ending_hook,
        )
        .map_err(|e| e.to_string())?;
    let _ = repo.upsert_drive_beats(&chapter_id, &beats);
    let _ = repo.set_writing_chapter(&params.project_id, chapter_no, Some(chapter_id.as_str()), None);

    // 编排层确定性写入 chapter_body：正文 SSOT = 会话草稿，不依赖模型抄写整章。
    // 修正后即使模型拟写入把 body 抄错（空/过短/含 title 头），也以草稿为准。
    let (draft_title, body_plain) = split_prose_draft(&drive.prose_draft);
    let title = if draft_title.is_empty() { title } else { draft_title };
    if body_plain.trim().is_empty() {
        return Ok(());
    }
    let mut payload = serde_json::Map::new();
    payload.insert("chapter_no".into(), serde_json::json!(chapter_no));
    payload.insert("title".into(), serde_json::Value::String(title.clone()));
    payload.insert(
        "outline_chapter_id".into(),
        serde_json::Value::String(chapter_id),
    );
    payload.insert("body".into(), serde_json::Value::String(body_plain));
    payload.insert("status".into(), serde_json::Value::String("accepted".into()));

    let changes = &mut pending.state_changes.changes;
    let change = if let Some(existing) = changes
        .iter_mut()
        .find(|c| c.entity == "chapter_body")
    {
        // 保留模型附带的 word_count / audit_json / writing_card_json（若有）
        if let Some(obj) = existing.payload.as_object_mut() {
            for k in ["word_count", "audit_json", "writing_card_json"] {
                if let Some(v) = obj.remove(k) {
                    payload.insert(k.into(), v);
                }
            }
        }
        existing
    } else {
        changes.push(StateChange {
            entity: "chapter_body".into(),
            action: "upsert".into(),
            summary: String::new(),
            payload: serde_json::Value::Object(serde_json::Map::new()),
        });
        changes.last_mut().unwrap()
    };
    change.entity = "chapter_body".into();
    change.action = "upsert".into();
    change.summary = format!("第{chapter_no}章 {title}");
    change.payload = serde_json::Value::Object(payload);
    Ok(())
}
