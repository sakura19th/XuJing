//! Drive 子模块。
use super::*;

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
    let Some(drive_ref) = params.session_meta.drive.as_ref() else {
        return false;
    };
    let stage = drive_ref.stage;
    // 效果澄清轮：抽【效果】或等待补充
    if stage.awaits_clarify_gate() {
        return handle_clarify_after_turn(
            params,
            ui_mode,
            lines,
            narrative,
            gen_tx,
            follow_bottom,
        );
    }
    // 按拍循环须先分流，避免与下方 as_mut 借用冲突
    if stage.awaits_prose_gate() && drive_ref.in_shot_loop() {
        return handle_shot_prose_after_turn(
            params,
            ui_mode,
            lines,
            narrative,
            tool_summaries,
            turn,
            tools,
            gen_tx,
            follow_bottom,
            unattended,
        );
    }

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
                        "Drive · 细纲审计非红 · 无人值守自动按拍写正文…",
                    ));
                    let _ = start_drive_shot_loop(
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

        // 章级 stitch 后的 gen/revise（整章定点改）：预检 → stitch 再审 / 门闩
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
            // 拼接后默认再走 stitch 审计（人手也自动审一次）
            lines.push(sys(format!(
                "Drive · 第{chapter_no}章正文就绪 · 进入章级 stitch 审计…"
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
            return true;
        }

        // AuditProse（章级）：需改稿则另开 drive_prose 改稿轮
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
            // 无人值守且非红 → 直接采纳；否则开门闩
            if unattended && drive_prose_audit_ok(&last_audit) {
                lines.push(sys(
                    "Drive · 章级审计非红 · 无人值守自动采纳…",
                ));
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
            show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, true);
            return true;
        }

        show_drive_prose_gate(params, ui_mode, lines, gen_tx, follow_bottom, false);
        return true;
    }
    false
}

