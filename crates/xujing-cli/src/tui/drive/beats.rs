//! Drive 子模块。
use super::*;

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

