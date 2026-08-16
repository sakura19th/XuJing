//! Drive 子模块。
use super::*;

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

/// 细纲就绪后启动整章一次生成正文（不再按拍分次）。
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
            "细纲须先审计且总评非红，才能写正文。正在切入细纲审计…",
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
        d.prose_draft.clear();
        d.prose_audit_fix_count = 0;
        d.prose_precheck_fix_count = 0;
        d.last_audit.clear();
        // 遗留拍循环态清零：整章一次生成不再用 shot_*。
        d.shot_index = 0;
        d.shot_total = 0;
        d.shot_bodies.clear();
        d.shot_audits.clear();
        d.shot_audit_fix_count = 0;
        d.shot_audit_retry_count = 0;
        d.shot_precheck_fix_count = 0;
    }
    persist_drive_runtime(params);
    let ending_hook = parse_drive_ending_hook(&drive.beats_draft);
    let prev_state = build_prev_chapter_state_block(params, drive.chapter_no);
    let yellow = drive.last_audit_yellow_hints.clone();
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.last_audit_yellow_hints.clear();
    }
    persist_drive_runtime(params);
    lines.push(sys(format!(
        "Drive · 第{}章 · 整章一次写正文（drive_prose）…",
        drive.chapter_no
    )));
    let nudge = render_drive_prose_gen(
        &params.project_root,
        drive.chapter_no,
        &drive.brief,
        &drive.beats_draft,
        &ending_hook,
        &drive.lock_terms,
        &prev_state,
        &yellow,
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
    true
}

/// 章级完整审计（body_audit full；整章一次生成后的唯一正文审计）。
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
        d.shot_index = 0;
    }
    persist_drive_runtime(params);
    let beats_ref = if drive.beats_draft.trim().is_empty() {
        String::new()
    } else {
        format!("\n\n细纲原文（beats_ref）：\n{}", drive.beats_draft)
    };
    lines.push(sys(format!(
        "Drive · 第{}章 · 章级 body_audit（full）…",
        drive.chapter_no
    )));
    let nudge = format!(
        "【drive · 章级审计 · 第{}章】\n\
请调用 body_audit（chapter_text=下方正文，chapter_no={}，beats_ref=下方细纲）。\n\
收到【审计】后可简短复述，**必须保留总评行原样**；禁止输出新【正文】、禁止同轮改稿、禁止拟写入。\n\n\
当前正文：\n{}{}",
        drive.chapter_no, drive.chapter_no, drive.prose_draft, beats_ref,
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

