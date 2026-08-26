//! Drive 子模块。
use super::*;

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
        DriveStage::WaitingClarify => {
            rewrite_waiting_clarify_user_text(params, text.clone()).unwrap_or(text)
        }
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

pub(crate) fn show_drive_beats_gate(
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

/// `/resume` 与无头 DSH 恢复门闩时的提示风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DriveGateRestoreHint {
    /// 交互式 /resume：不额外打 DSH 前缀行。
    Interactive,
    /// 无头 DSH 循环 Idle 边界。
    DshHeadless,
}

/// drive 是否停在可重挂门闩态且章号一致。
pub(crate) fn drive_gate_resumeable(chapter_no: i64, stage: DriveStage) -> bool {
    matches!(
        stage,
        DriveStage::AuditBeats
            | DriveStage::AuditProse
            | DriveStage::WaitingModifyBeats
            | DriveStage::WaitingModifyProse
    ) && chapter_no >= 1
}

/// 手动 `/drive` 同章停在门闩态且 brief 变化时，应弹「继续门闩 / 重开闭环」确认。
pub(crate) fn manual_drive_needs_gate_restart_confirm(
    goal_item_id: Option<&str>,
    existing_brief: &str,
    new_brief: &str,
) -> bool {
    goal_item_id.is_none() && existing_brief.trim() != new_brief.trim()
}

/// `begin_drive_chapter` 结果：供 Goal 文案区分重挂 vs 新开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BeginDriveChapterResult {
    /// 新建或重走闭环（含效果澄清起笔）。
    Started,
    /// 同章停在门闩态，已重挂细纲/正文卡。
    RemountedGate { prose_gate: bool },
    /// 等待用户确认（重写 / 门闩重开）。
    WaitingConfirm,
}

/// 若 drive 停在等门闩态，重挂对应卡片。返回是否已挂卡。
pub(crate) fn maybe_restore_drive_gate(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    hint: DriveGateRestoreHint,
) -> bool {
    let Some((stage, audited)) = params.session_meta.drive.as_ref().map(|d| {
        (
            d.stage,
            d.last_audit.contains("【审计】"),
        )
    }) else {
        return false;
    };
    match stage {
        DriveStage::WaitingModifyBeats => {
            if hint == DriveGateRestoreHint::DshHeadless {
                lines.push(sys("DSH 门闩：修改未带修改意见，重新挂细纲门闩…"));
            }
            show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
            true
        }
        DriveStage::WaitingModifyProse => {
            if hint == DriveGateRestoreHint::DshHeadless {
                lines.push(sys("DSH 门闩：修改未带修改意见，重新挂正文门闩…"));
            }
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
            true
        }
        DriveStage::AuditBeats => {
            if hint == DriveGateRestoreHint::DshHeadless {
                let tip = if audited {
                    "DSH 门闩：恢复细纲门闩（审计完成）…"
                } else {
                    "DSH 门闩：恢复细纲门闩（细纲已就绪）…"
                };
                lines.push(sys(tip));
            } else {
                lines.push(sys("Drive · 已恢复细纲门闩。"));
            }
            show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
            true
        }
        DriveStage::AuditProse => {
            if hint == DriveGateRestoreHint::DshHeadless {
                let tip = if audited {
                    "DSH 门闩：恢复正文门闩（审计完成）…"
                } else {
                    "DSH 门闩：恢复正文门闩（正文已就绪）…"
                };
                lines.push(sys(tip));
            } else {
                lines.push(sys("Drive · 已恢复正文门闩。"));
            }
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
            true
        }
        _ => false,
    }
}

fn remount_drive_gate(
    params: &mut RunParams,
    goal_item_id: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) -> BeginDriveChapterResult {
    params.status.agent_thread = "drive".into();
    params.session_force_main = false;
    persist_agent_thread(params);
    if let Some(d) = params.session_meta.drive.as_mut() {
        if let Some(id) = goal_item_id {
            d.goal_item_id = Some(id);
        }
    }
    persist_drive_runtime(params);
    let audited = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.last_audit.contains("【审计】"))
        .unwrap_or(false);
    let prose_gate = matches!(
        params.session_meta.drive.as_ref().map(|d| d.stage),
        Some(DriveStage::AuditProse) | Some(DriveStage::WaitingModifyProse)
    );
    match params.session_meta.drive.as_ref().map(|d| d.stage) {
        Some(DriveStage::AuditBeats) | Some(DriveStage::WaitingModifyBeats) => {
            show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
        }
        Some(DriveStage::AuditProse) | Some(DriveStage::WaitingModifyProse) => {
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
        }
        _ => {}
    }
    BeginDriveChapterResult::RemountedGate { prose_gate }
}

pub(crate) fn show_drive_prose_gate(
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
                "Drive · 第{}章 · stage={} · 效果{}字 · 细纲{}字 · 正文{}字",
                d.chapter_no,
                d.stage.as_str(),
                d.effect_draft.chars().count(),
                d.beats_draft.chars().count(),
                d.prose_draft.chars().count(),
            )));
        } else {
            lines.push(sys("Drive 未启动。用法：/drive <章号> [写作要求]"));
        }
        return;
    }
    let Some((chapter_no, brief)) = parse_drive_chapter_brief(arg) else {
        lines.push(err("用法：/drive <章号> [写作要求] 或 /drive status"));
        return;
    };
    if chapter_no < 1 {
        lines.push(err("章号须 ≥ 1"));
        return;
    }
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

/// 解析 `<章号> [要求]`（`/write` / `/drive` 共用）。
pub(crate) fn parse_drive_chapter_brief(arg: &str) -> Option<(i64, String)> {
    let arg = arg.trim();
    if arg.is_empty() {
        return None;
    }
    let mut parts = arg.splitn(2, char::is_whitespace);
    let first = parts.next()?.trim();
    let rest = parts.next().unwrap_or("").trim();
    let chapter_no: i64 = first.parse().ok()?;
    let brief = if rest.is_empty() {
        format!("写第{chapter_no}章")
    } else {
        rest.to_string()
    };
    Some((chapter_no, brief))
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
) -> Result<BeginDriveChapterResult, String> {
    set_writing_chapter(params, chapter_no)?;
    // resume 断点恢复：drive 运行时已存在且停在「等门闩」态（审计完成/等待修改意见），
    // 不新建重置（会丢正文/审计状态重跑整轮），保留草稿并重挂对应门闩卡。
    // 触发路径：/goal resume 后计划项重派 SetChapterAndDriveNudge → 本函数。
    // 仅当章号一致才挂回；旧 drive 残留（如上一章已采纳入库但 runtime 未清）须走正常新建路径。
    if let Some(existing) = params.session_meta.drive.as_ref() {
        let resumeable = existing.chapter_no == chapter_no
            && drive_gate_resumeable(chapter_no, existing.stage);
        if resumeable {
            if manual_drive_needs_gate_restart_confirm(
                goal_item_id.as_deref(),
                &existing.brief,
                brief,
            ) {
                if let Some(d) = params.session_meta.drive.as_mut() {
                    d.brief = brief.to_string();
                }
                persist_drive_runtime(params);
                lines.push(sys(format!(
                    "Drive · 第{chapter_no}章草稿停在门闩态，且写作要求已变化。请选择继续门闩或重开闭环…"
                )));
                enter_or_llm_gate(
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                    yes_no_request(
                        "drive_gate_restart",
                        "门闩重开确认",
                        &format!("第{chapter_no}章已有细纲/正文草稿停在门闩，是否按新要求重开闭环？"),
                        "继续门闩",
                        "保留草稿，重挂当前细纲/正文门闩卡",
                        "重开闭环",
                        "清空草稿，重新走 效果确认→细纲→审计→正文→采纳",
                    ),
                    UserInputPurpose::DriveGateRestartConfirm,
                );
                return Ok(BeginDriveChapterResult::WaitingConfirm);
            }
            return Ok(remount_drive_gate(
                params,
                goal_item_id,
                ui_mode,
                lines,
                gen_tx,
                follow_bottom,
            ));
        }
    }
    params.status.agent_thread = "drive".into();
    // 幂等守卫：手动路径（无 goal_item_id）且该章已有正文 → 弹确认，防误覆盖已写章
    if goal_item_id.is_none() && chapter_has_body_in_db(params, chapter_no)? {
        let mut rt = params
            .session_meta
            .drive
            .take()
            .unwrap_or_else(|| DriveRuntime::start(chapter_no, brief));
        rt.stage = DriveStage::WaitingRewriteConfirm;
        rt.chapter_no = chapter_no;
        rt.brief = brief.to_string();
        rt.goal_item_id = goal_item_id.clone();
        params.session_meta.drive = Some(rt);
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
                "清空草稿，重新走 效果确认→细纲→审计→正文→采纳 闭环",
                "取消",
                "不启动 Drive，保持现状",
            ),
            UserInputPurpose::DriveRewriteConfirm,
        );
        return Ok(BeginDriveChapterResult::WaitingConfirm);
    }
    params.status.agent_thread = "drive".into();
    params.session_force_main = false;
    persist_agent_thread(params);
    let mut rt = DriveRuntime::start(chapter_no, brief);
    rt.goal_item_id = goal_item_id;
    params.session_meta.drive = Some(rt);
    persist_drive_runtime(params);
    launch_drive_generation(
        params,
        ui_mode,
        lines,
        turn,
        tools,
        gen_tx,
        follow_bottom,
    );
    Ok(BeginDriveChapterResult::Started)
}

/// 门闩重开确认：继续门闩 → 重挂；重开 → 清草稿重走闭环。
pub(crate) fn handle_drive_gate_restart_confirm(
    resp: &UserInputResponse,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let label = resp.selected_label("drive_gate_restart").unwrap_or("");
    let (chapter_no, brief, goal_item_id) = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| (d.chapter_no, d.brief.clone(), d.goal_item_id.clone()))
        .unwrap_or((0, String::new(), None));
    if label.contains("重开") {
        params.status.agent_thread = "drive".into();
        params.session_force_main = false;
        persist_agent_thread(params);
        let mut rt = DriveRuntime::start(chapter_no, &brief);
        rt.goal_item_id = goal_item_id;
        params.session_meta.drive = Some(rt);
        persist_drive_runtime(params);
        launch_drive_generation(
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
    if label.contains("继续") {
        let _ = remount_drive_gate(
            params,
            goal_item_id,
            ui_mode,
            lines,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    lines.push(sys(format!(
        "门闩重开确认收到未识别选项「{label}」，已取消。"
    )));
    params.session_meta.drive = None;
    persist_drive_runtime(params);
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
    launch_drive_generation(
        params,
        ui_mode,
        lines,
        turn,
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
        // 无头 dsh：note 即修改意见，直接发起改稿；TUI 点「修改」未带 note 仍等打字。
        if let Some(note) = resp.selected_note("drive_beats").map(str::to_string) {
            crate::tui::start_generation(
                note,
                ui_mode,
                lines,
                turn,
                params,
                tools,
                gen_tx,
                follow_bottom,
            );
        } else {
            lines.push(sys("请输入细纲修改意见后发送。"));
        }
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
    if label.contains("生成正文") {
        // 生成正文：须细纲审计非红 → 整章一次生成
        let _ = start_drive_prose_gen(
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
    // 未识别选项（含 dsh 越界 choice 落「其它」）：重新挂卡等重答，绝不兜底进正文。
    let audited = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.last_audit.contains("【审计】"))
        .unwrap_or(false);
    lines.push(sys(format!(
        "细纲门闩收到未识别选项「{label}」，请重新选择。"
    )));
    show_drive_beats_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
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
        // 无头 dsh：note 即修改意见，直接发起改稿；TUI 点「修改」未带 note 仍等打字。
        if let Some(note) = resp.selected_note("drive_prose").map(str::to_string) {
            crate::tui::start_generation(
                note,
                ui_mode,
                lines,
                turn,
                params,
                tools,
                gen_tx,
                follow_bottom,
            );
        } else {
            lines.push(sys("请输入正文修改意见后发送。"));
        }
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
    if label.contains("采纳") {
        start_drive_accept(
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
    // 未识别选项（含 dsh 越界 choice 落「其它」）：重新挂卡等重答，绝不兜底采纳写库。
    let audited = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| d.last_audit.contains("【审计】"))
        .unwrap_or(false);
    lines.push(sys(format!(
        "正文门闩收到未识别选项「{label}」，请重新选择。"
    )));
    show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, audited);
}

#[cfg(test)]
mod tests {
    use super::{
        drive_gate_resumeable, manual_drive_needs_gate_restart_confirm, parse_drive_chapter_brief,
    };
    use xujing_core::DriveStage;

    #[test]
    fn drive_gate_resumeable_matches_waiting_stages() {
        assert!(drive_gate_resumeable(3, DriveStage::AuditBeats));
        assert!(drive_gate_resumeable(3, DriveStage::WaitingModifyProse));
        assert!(!drive_gate_resumeable(3, DriveStage::GenBeats));
        assert!(!drive_gate_resumeable(0, DriveStage::AuditBeats));
    }

    #[test]
    fn manual_restart_confirm_only_when_brief_changes_without_goal() {
        assert!(!manual_drive_needs_gate_restart_confirm(
            Some("item"),
            "写第3章",
            "写第3章 冲突"
        ));
        assert!(manual_drive_needs_gate_restart_confirm(
            None,
            "写第3章",
            "写第3章 冲突"
        ));
        assert!(!manual_drive_needs_gate_restart_confirm(
            None,
            "写第3章",
            "写第3章"
        ));
    }

    #[test]
    fn parse_write_drive_brief_with_and_without_rest() {
        let (n, b) = parse_drive_chapter_brief("3").unwrap();
        assert_eq!(n, 3);
        assert_eq!(b, "写第3章");
        let (n, b) = parse_drive_chapter_brief("3 开场三百字冲突").unwrap();
        assert_eq!(n, 3);
        assert_eq!(b, "开场三百字冲突");
        assert!(parse_drive_chapter_brief("abc").is_none());
        assert!(parse_drive_chapter_brief("").is_none());
    }
}

