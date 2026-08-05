//! Drive 闭环：细纲/正文门闩与采纳写库。
use super::*;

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
            )
        }
        _ => text,
    }
}

pub(crate) fn maybe_enter_drive_gate_after_turn(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
) -> bool {
    let Some(drive) = params.session_meta.drive.as_mut() else {
        return false;
    };
    let stage = drive.stage;
    if stage.awaits_beats_gate() {
        let draft = extract_beats_draft(narrative);
        if !draft.trim().is_empty() {
            drive.beats_draft = draft;
        }
        if narrative.contains("【审计】") {
            drive.last_audit = narrative.to_string();
        }
        persist_drive_runtime(params);
        lines.push(sys("Drive 细纲稿已就绪。请选择：修改 / 审计 / 生成正文。"));
        enter_user_input(
            ui_mode,
            choice3_request(
                "drive_beats",
                "细纲门闩",
                "本章细纲如何处理？",
                "修改",
                "输入修改意见后改细纲",
                "审计",
                "对照库审计并同轮改稿",
                "生成正文",
                "按当前细纲写正文",
            ),
            UserInputPurpose::DriveBeatsGate,
        );
        return true;
    }
    if stage.awaits_prose_gate() {
        let draft = extract_prose_draft(narrative);
        if !draft.trim().is_empty() {
            drive.prose_draft = draft;
        }
        if narrative.contains("【审计】") {
            drive.last_audit = narrative.to_string();
        }
        persist_drive_runtime(params);
        lines.push(sys("Drive 正文稿已就绪。请选择：修改 / 审计 / 采纳。"));
        enter_user_input(
            ui_mode,
            choice3_request(
                "drive_prose",
                "正文门闩",
                "本章正文如何处理？",
                "修改",
                "输入修改意见后改正文",
                "审计",
                "对照库审计并同轮改稿",
                "采纳",
                "写入正文+细纲+世界增量",
            ),
            UserInputPurpose::DriveProseGate,
        );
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
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if label.contains("修改") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::WaitingModifyBeats;
        }
        persist_drive_runtime(params);
        lines.push(sys("请输入细纲修改意见后发送。"));
        return;
    }
    if label.contains("审计") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::AuditBeats;
        }
        persist_drive_runtime(params);
        lines.push(sys("Drive · 审计细纲并同轮改稿…"));
        let nudge = format!(
            "【drive · 审计并同轮改细纲 · 第{}章】\n\
请先调用 drive_beats_audit（beats_text=下方细纲，chapter_no={}），\
收到【审计】后按审计同轮输出完整新【细纲】（可先贴审计摘要）。禁止拟写入。\n\n\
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
        return;
    }
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::GenProse;
    }
    persist_drive_runtime(params);
    let nudge = render_drive_prose_gen(
        &params.project_root,
        drive.chapter_no,
        &drive.brief,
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
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if label.contains("修改") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::WaitingModifyProse;
        }
        persist_drive_runtime(params);
        lines.push(sys("请输入正文修改意见后发送。"));
        return;
    }
    if label.contains("审计") {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::AuditProse;
        }
        persist_drive_runtime(params);
        lines.push(sys("Drive · 审计正文并同轮改稿…"));
        let nudge = format!(
            "【drive · 审计并同轮改正文 · 第{}章】\n\
请先调用 body_audit（chapter_text=下方正文，chapter_no={}），\
收到【审计】后按审计同轮输出【修改】+完整【正文】。禁止拟写入。\n\n\
当前正文：\n{}",
            drive.chapter_no, drive.chapter_no, drive.prose_draft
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
        return;
    }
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
    _pending: &PendingWriteback,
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
    Ok(())
}
