//! Drive 按拍（一镜）生成与镜级审计编排。
use super::*;
use xujing_agent::{
    extract_shot_body_plain, parse_drive_beat_summaries, parse_drive_ending_hook,
    render_drive_prose_shot_audit_revise, render_drive_prose_shot_gen,
    render_drive_prose_shot_precheck_revise, render_lock_terms_block, render_shot_audit_digest,
    resolve_stitch_title, shot_handoff_tail, split_beat_pe, stitch_shot_bodies_to_prose_draft,
    ShotNextAction, decide_shot_next,
};

/// 细纲就绪后启动按拍循环（第 1 拍）。
pub(crate) fn start_drive_shot_loop(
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
            "细纲须先审计且总评非红，才能按拍写正文。正在切入细纲审计…",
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
    let beats = parse_drive_beat_summaries(&drive.beats_draft);
    let total = beats.len().max(1) as u32;
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.shot_bodies.clear();
        d.shot_audits.clear();
        d.prose_draft.clear();
        d.prose_audit_fix_count = 0;
        d.prose_precheck_fix_count = 0;
        d.begin_shot(1, total);
    }
    persist_drive_runtime(params);
    start_drive_shot_gen(
        params,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    );
    true
}

fn current_beat_summary(drive: &DriveRuntime) -> (String, String) {
    let beats = parse_drive_beat_summaries(&drive.beats_draft);
    let idx = drive.shot_index.max(1) as usize;
    let raw = beats
        .get(idx.saturating_sub(1))
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| {
            if beats.is_empty() {
                "（无细纲拍摘要）".into()
            } else {
                // 拍号超出细纲范围属异常状态，不得回退用第 1 拍摘要写第 N 拍。
                format!("（第{idx}拍超出细纲拍数{}，请衔接上一拍续写）", beats.len())
            }
        });
    let (summary, pe) = split_beat_pe(&raw);
    (summary, pe.unwrap_or_default())
}

fn prev_handoff_for(drive: &DriveRuntime) -> String {
    if drive.shot_index <= 1 {
        return String::new();
    }
    let i = (drive.shot_index as usize).saturating_sub(2);
    drive
        .shot_bodies
        .get(i)
        .map(|b| shot_handoff_tail(b, 3))
        .unwrap_or_default()
}

/// 生成当前拍正文。
pub(crate) fn start_drive_shot_gen(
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
    if drive.shot_index == 0 {
        let _ = start_drive_shot_loop(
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
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::GenProse;
        d.shot_precheck_fix_count = 0;
        d.last_audit.clear();
    }
    persist_drive_runtime(params);
    let (beat_summary, pe) = current_beat_summary(&drive);
    let ending_hook = parse_drive_ending_hook(&drive.beats_draft);
    let is_first = drive.shot_index == 1;
    let is_last = drive.shot_index >= drive.shot_total;
    let prev_state = if is_first {
        build_prev_chapter_state_block(params, drive.chapter_no)
    } else {
        String::new()
    };
    let yellow = if is_first {
        drive.last_audit_yellow_hints.clone()
    } else {
        String::new()
    };
    let handoff = prev_handoff_for(&drive);
    lines.push(sys(format!(
        "Drive · 第{}章 · 第{}/{}拍写正文（drive_prose）…",
        drive.chapter_no, drive.shot_index, drive.shot_total
    )));
    let nudge = render_drive_prose_shot_gen(
        &params.project_root,
        drive.chapter_no,
        drive.shot_index,
        drive.shot_total,
        &drive.brief,
        &beat_summary,
        &pe,
        &ending_hook,
        &drive.lock_terms,
        &handoff,
        &prev_state,
        &yellow,
        is_first,
        is_last,
    );
    if is_first {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.last_audit_yellow_hints.clear();
        }
        persist_drive_runtime(params);
    }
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

pub(crate) fn start_drive_shot_precheck_revise(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    iron_block: &str,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::ReviseProse;
        d.shot_precheck_fix_count = d.shot_precheck_fix_count.saturating_add(1);
    }
    persist_drive_runtime(params);
    let round = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.shot_precheck_fix_count)
        .unwrap_or(1);
    let idx = drive.shot_index.max(1) as usize;
    let shot_body = drive
        .shot_bodies
        .get(idx - 1)
        .cloned()
        .unwrap_or_default();
    lines.push(sys(format!(
        "Drive · 第{}/{}拍铁律预检未过 · 改稿（第 {round}/{DRIVE_MAX_PRECHECK_FIX_ROUNDS} 轮）…",
        drive.shot_index, drive.shot_total
    )));
    let nudge = render_drive_prose_shot_precheck_revise(
        &params.project_root,
        drive.chapter_no,
        drive.shot_index,
        drive.shot_total,
        iron_block,
        &shot_body,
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

pub(crate) fn start_drive_shot_audit(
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
    let idx = drive.shot_index.max(1) as usize;
    let shot_body = drive
        .shot_bodies
        .get(idx - 1)
        .cloned()
        .unwrap_or_default();
    let (beat_summary, _) = current_beat_summary(&drive);
    let ending_hook = parse_drive_ending_hook(&drive.beats_draft);
    let handoff = prev_handoff_for(&drive);
    let lock_block = render_lock_terms_block(&drive.lock_terms);
    lines.push(sys(format!(
        "Drive · 第{}/{}拍镜级审计（drive_shot_audit）…",
        drive.shot_index, drive.shot_total
    )));
    let nudge = format!(
        "【drive · 镜级审计 · 第{}章第{}/{}拍】\n\
请调用 drive_shot_audit（shot_text=下方本拍正文，chapter_no={}，shot_index={}，shot_total={}，beat_summary=本拍细纲，ending_hook/lock_terms/prev_handoff 见下）。\n\
收到【审计】后可简短复述，**必须保留总评行原样**；禁止输出新【正文】、禁止改稿、禁止拟写入。\n\n\
本拍细纲：{}\n\
ending_hook：{}\n\
lock_terms：\n{}\n\
prev_handoff：\n{}\n\n\
本拍正文：\n{}",
        drive.chapter_no,
        drive.shot_index,
        drive.shot_total,
        drive.chapter_no,
        drive.shot_index,
        drive.shot_total,
        beat_summary,
        ending_hook,
        if lock_block.is_empty() { "（无）" } else { &lock_block },
        if handoff.is_empty() { "（首拍无）" } else { &handoff },
        shot_body,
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

pub(crate) fn start_drive_shot_audit_revise(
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
        d.shot_audit_fix_count = d.shot_audit_fix_count.saturating_add(1);
    }
    persist_drive_runtime(params);
    let round = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.shot_audit_fix_count)
        .unwrap_or(1);
    let idx = drive.shot_index.max(1) as usize;
    let shot_body = drive
        .shot_bodies
        .get(idx - 1)
        .cloned()
        .unwrap_or_default();
    let (beat_summary, _) = current_beat_summary(&drive);
    let handoff = prev_handoff_for(&drive);
    lines.push(sys(format!(
        "Drive · 第{}/{}拍按审计改稿（第 {round}/{DRIVE_MAX_AUDIT_FIX_ROUNDS} 轮）…",
        drive.shot_index, drive.shot_total
    )));
    let nudge = render_drive_prose_shot_audit_revise(
        &params.project_root,
        drive.chapter_no,
        drive.shot_index,
        drive.shot_total,
        &drive.last_audit,
        &shot_body,
        &beat_summary,
        &drive.lock_terms,
        &handoff,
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

/// 拼接各拍 → prose_draft，并启动章级 stitch 审计。
pub(crate) fn stitch_and_start_chapter_audit(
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
    // 拼接短名只取细纲；禁止用第 1 拍正文里残留的 title: 行覆盖细纲短名
    let title = resolve_stitch_title(&drive.beats_draft);
    let draft = stitch_shot_bodies_to_prose_draft(&title, &drive.shot_bodies);
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.prose_draft = draft;
        d.finish_shot_loop();
        d.prose_audit_fix_count = 0;
        d.last_audit.clear();
    }
    persist_drive_runtime(params);
    lines.push(sys(format!(
        "Drive · 第{}章 · 已拼接 {} 拍 → 章级 stitch 审计…",
        drive.chapter_no,
        drive.shot_total
    )));
    start_drive_prose_stitch_audit(
        params,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 章级 stitch 审计（body_audit scope=stitch）。
pub(crate) fn start_drive_prose_stitch_audit(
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
        d.shot_index = 0;
    }
    persist_drive_runtime(params);
    let digest = render_shot_audit_digest(&drive.shot_audits);
    let beats_ref = if drive.beats_draft.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n\n细纲原文（beats_ref）：\n{}",
            drive.beats_draft
        )
    };
    let digest_arg = if digest.is_empty() {
        String::new()
    } else {
        format!("，shot_audit_digest=下方各拍摘要")
    };
    lines.push(sys("Drive · 章级 stitch 审计（body_audit scope=stitch）…"));
    let nudge = format!(
        "【drive · 章级 stitch 审计 · 第{}章】\n\
请调用 body_audit（chapter_text=下方正文，chapter_no={}，scope=stitch{}{}）。\n\
收到【审计】后可简短复述，**必须保留总评行原样**；禁止输出新【正文】、禁止同轮改稿、禁止拟写入。\n\n\
各拍审计摘要：\n{}\n\n\
当前正文：\n{}{}",
        drive.chapter_no,
        drive.chapter_no,
        digest_arg,
        if beats_ref.is_empty() {
            ""
        } else {
            "，beats_ref=下方细纲"
        },
        if digest.is_empty() {
            "（无）"
        } else {
            &digest
        },
        drive.prose_draft,
        beats_ref,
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

/// 拍循环生成结束后的枢纽：存本拍 → 预检/镜审/下一拍/拼接。
pub(crate) fn handle_shot_prose_after_turn(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
    tool_summaries: &[ToolCallSummary],
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    unattended: bool,
) -> bool {
    let Some(drive) = params.session_meta.drive.as_mut() else {
        return false;
    };
    if !drive.in_shot_loop() {
        return false;
    }
    let stage = drive.stage;
    let shot_index = drive.shot_index;
    let shot_total = drive.shot_total;

    let mut audit_retry_round: Option<u32> = None;
    let mut audit_missing_final = false;
    if matches!(stage, DriveStage::AuditProse) {
        let audit_text = audit_report_from_tool_summaries(tool_summaries)
            .unwrap_or_else(|| narrative.to_string());
        let i = shot_index.max(1) as usize;
        while drive.shot_audits.len() < i {
            drive.shot_audits.push(String::new());
        }
        if audit_text.contains("【审计】") {
            drive.last_audit = audit_text.clone();
            drive.shot_audits[i - 1] = audit_text;
        } else if drive.shot_audit_retry_count < DRIVE_MAX_AUDIT_FIX_ROUNDS {
            // 审计缺失（模型未调工具/输出被截断）不得当作通过：重发审计轮。
            drive.shot_audit_retry_count += 1;
            audit_retry_round = Some(drive.shot_audit_retry_count);
        } else {
            drive.shot_audits[i - 1] = "（镜级审计缺失）".into();
            audit_missing_final = true;
        }
    } else if matches!(stage, DriveStage::GenProse | DriveStage::ReviseProse) {
        let plain = extract_shot_body_plain(narrative);
        if !plain.trim().is_empty() {
            let i = shot_index.max(1) as usize;
            while drive.shot_bodies.len() < i {
                drive.shot_bodies.push(String::new());
            }
            drive.shot_bodies[i - 1] = plain;
        }
        drive.last_audit.clear();
    }
    let last_audit = drive.last_audit.clone();
    let fix_count = drive.shot_audit_fix_count;
    let precheck_count = drive.shot_precheck_fix_count;
    let shot_body = {
        let i = shot_index.max(1) as usize;
        drive
            .shot_bodies
            .get(i - 1)
            .cloned()
            .unwrap_or_default()
    };
    persist_drive_runtime(params);

    if let Some(round) = audit_retry_round {
        lines.push(sys(format!(
            "Drive · 第{shot_index}/{shot_total}拍镜级审计缺失，重发审计（第 {round}/{DRIVE_MAX_AUDIT_FIX_ROUNDS} 次）…",
        )));
        start_drive_shot_audit(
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
    if audit_missing_final {
        lines.push(sys(format!(
            "Drive · 第{shot_index}/{shot_total}拍镜级审计连续缺失（已达重试上限），本拍审计留缺继续…",
        )));
    }

    if matches!(stage, DriveStage::GenProse | DriveStage::ReviseProse) {
        let iron = scan_iron_violations(&shot_body);
        let action = decide_shot_next(
            shot_index,
            shot_total,
            iron.passed(),
            precheck_count,
            false,
            fix_count,
            true,
            false,
            true,
        );
        match action {
            ShotNextAction::PrecheckRevise => {
                let block = render_iron_scan_block(&shot_body, "strict");
                lines.push(sys(format!(
                    "Drive · 第{shot_index}/{shot_total}拍未过程序化铁律预检（{} 处）…",
                    iron.violations.len()
                )));
                start_drive_shot_precheck_revise(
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
            _ => {
                // 人手与无人值守均自动进镜审
                start_drive_shot_audit(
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
        }
    }

    if matches!(stage, DriveStage::AuditProse) {
        let needs = drive_audit_needs_fix(&last_audit, unattended);
        let action = decide_shot_next(
            shot_index,
            shot_total,
            true,
            precheck_count,
            needs,
            fix_count,
            false,
            true,
            true,
        );
        match action {
            ShotNextAction::ShotAuditRevise => {
                lines.push(sys(
                    "Drive · 镜级审计需改 · 交 drive_prose 改正拍…",
                ));
                start_drive_shot_audit_revise(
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
            ShotNextAction::NextShot => {
                if needs && fix_count >= DRIVE_MAX_AUDIT_FIX_ROUNDS {
                    lines.push(sys(format!(
                        "Drive · 第{shot_index}拍审计改稿已达上限，保留本拍继续下一拍…"
                    )));
                }
                let next = shot_index + 1;
                if let Some(d) = params.session_meta.drive.as_mut() {
                    d.begin_shot(next, shot_total);
                }
                persist_drive_runtime(params);
                start_drive_shot_gen(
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
            ShotNextAction::StitchAndChapterAudit => {
                if needs && fix_count >= DRIVE_MAX_AUDIT_FIX_ROUNDS {
                    lines.push(sys(
                        "Drive · 末拍审计改稿已达上限，保留本拍进入拼接…",
                    ));
                }
                stitch_and_start_chapter_audit(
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
            _ => {
                stitch_and_start_chapter_audit(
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
        }
    }
    false
}
