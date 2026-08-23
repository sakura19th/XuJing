//! gen_rx 非阻塞泵：流式增量 / 阶段 / 提取 / 审计 / Goal 回调。
use super::*;

use crate::gate_sink::GateSink;

/// 生成/审计紧凑单行仅限 TUI：无头模式按行增量打印，原地刷新的状态行会吞掉工具摘要/进度。
pub(crate) fn extract_progress_compact(ui_mode: &UiMode, headless: bool) -> bool {
    !headless
        && matches!(
            ui_mode,
            UiMode::Generating { .. } | UiMode::Auditing { .. }
        )
}

/// 排空当前 gen 通道；返回是否收到过消息。
pub(crate) async fn pump_gen_msgs(
    gen_rx: &mut mpsc::UnboundedReceiver<GenMsg>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    queue: &mut VecDeque<String>,
    extract_preview: &mut ExtractPreviewState,
    thinking_panel: &mut ThinkingPanel,
    follow_bottom: &mut bool,
    turn: &mut u32,
    headless: bool,
    gate_sink: Option<&GateSink>,
) -> bool {
// 非阻塞收生成结果 / 流式增量 / 阶段切换 / 提取进度
let mut got_msg = false;
while let Ok(msg) = gen_rx.try_recv() {
    got_msg = true;
    match msg {
        GenMsg::Chunk(delta) => {
            thinking_panel.stop_chat_stream();
            if let Some(buf) = extract_preview.focused_mut() {
                if buf.thinking && buf.acc.is_empty() {
                    buf.thinking = false;
                    lines.retain(|l| !matches!(l.kind, LineKind::Thinking));
                }
            }
            apply_narrative_chunk(lines, &delta);
        }
        GenMsg::Phase(phase) => {
            if let UiMode::Generating {
                phase: p, ..
            } = ui_mode
            {
                *p = phase;
            }
            let label = match phase {
                TurnPhase::Streaming => "Agent · 生成中",
                TurnPhase::ToolCalling => "Agent · 工具调用",
                TurnPhase::Extracting => "Agent · 状态提取",
            };
            let compact = extract_progress_compact(ui_mode, headless);
            apply_extract_progress(
                lines,
                extract_preview,
                thinking_panel,
                ExtractProgress::Stage {
                    label: label.into(),
                },
                compact,
            );
            if phase == TurnPhase::ToolCalling {
                remove_assembling_lines(lines);
                *follow_bottom = true;
            } else if phase == TurnPhase::Extracting {
                remove_assembling_lines(lines);
                *follow_bottom = true;
            }
        }
        GenMsg::ToolSummary(summary) => {
            remove_assembling_lines(lines);
            lines.retain(|l| {
                !(matches!(l.kind, LineKind::System) && l.text.contains("工具调用中"))
            });
            if extract_progress_compact(ui_mode, headless) {
                let short = trunc_tool_summary_line(&summary, 60);
                refresh_activity_status_line(lines, &format!("工具 · {short}"));
            } else {
                // 完整正文已由 UiProgressBridge → ExtractProgress 进尾窗；此处只留短摘要行
                let short = trunc_tool_summary_line(&summary, 100);
                lines.push(ChatLine::new(LineKind::Tool, short));
            }
            *follow_bottom = true;
        }
        GenMsg::NeedUserInput {
            request,
            response_tx,
        } => {
            if headless {
                if let Some(sink) = gate_sink {
                    // DSH 门闩：Tool Loop 提问（request_user_input）落盘等答案。
                    let kind = "elicit";
                    let objective = params
                        .session_meta
                        .goal
                        .as_ref()
                        .map(|g| g.objective.clone())
                        .unwrap_or_default();
                    let checklist = params
                        .session_meta
                        .goal
                        .as_ref()
                        .map(|g| g.format_checklist())
                        .unwrap_or_default();
                    let summary = snapshot_summary_text(params);
                    let resp = sink
                        .await_answer(&request, kind, &objective, &checklist, &summary)
                        .await;
                    if resp.is_some() {
                        lines.push(sys("DSH 门闩〔elicit〕已作答"));
                    } else {
                        lines.push(sys("DSH 门闩〔elicit〕等待超时，自动取消。"));
                    }
                    let _ = response_tx.send(resp);
                } else {
                    // 无头模式：不挂交互卡片，自动取消本次提问并继续（Goal 门闩走 GoalGateJudging）。
                    let n = request.questions.len();
                    lines.push(sys(format!(
                        "无头模式：跳过交互提问（{n} 题），自动取消。"
                    )));
                    let _ = response_tx.send(None);
                }
                *follow_bottom = true;
            } else if let UiMode::Generating {
                cancel,
                turn: t,
                user_text,
                phase,
            } = ui_mode
            {
                let n = request.questions.len();
                lines.push(sys(format!(
                    "需要你拍板（{n} 题）——↑↓ 选择，Enter 确认，Tab 备注，Esc 取消"
                )));
                *ui_mode = UiMode::AwaitingUserInput {
                    overlay: OverlayState::new(request),
                    purpose: UserInputPurpose::EditorToolElicit {
                        response_tx,
                        cancel: cancel.clone(),
                        turn: *t,
                        user_text: user_text.clone(),
                        phase: *phase,
                    },
                };
                *follow_bottom = true;
            } else {
                let _ = response_tx.send(None);
            }
        }
        GenMsg::CollabChunk {
            task_name,
            prefix,
            delta,
        } => {
            thinking_panel.stop_chat_stream();
            apply_collab_chunk(lines, &task_name, &prefix, &delta);
            *follow_bottom = true;
        }
        GenMsg::CollabPhase { task_name, phase } => {
            let label = match phase {
                TurnPhase::Streaming => "生成中",
                TurnPhase::ToolCalling => "工具调用",
                TurnPhase::Extracting => "状态提取",
            };
            if extract_progress_compact(ui_mode, headless) {
                refresh_activity_status_line(
                    lines,
                    &format!("协作 · `{task_name}` · {label}"),
                );
            } else {
                lines.push(sys(format!("协作 · `{task_name}` · {label}")));
            }
            *follow_bottom = true;
        }
        GenMsg::CollabToolSummary { task_name, summary } => {
            let short = trunc_tool_summary_line(&summary, 80);
            lines.push(ChatLine::new(
                LineKind::Tool,
                format!("协作 · `{task_name}` · {short}"),
            ));
            *follow_bottom = true;
        }
        GenMsg::CollabEvent { task_name, kind } => {
            handle_collab_event(
                params,
                lines,
                ui_mode,
                gen_tx,
                follow_bottom,
                *turn,
                &task_name,
                kind,
            );
        }
        GenMsg::Done(result) => {
            UiProgressBridge::global().clear();
            finalize_extract_preview(lines, extract_preview);
            handle_gen_done(
                result,
                ui_mode,
                lines,
                turn,
                params,
                tools,
                queue,
                gen_tx,
                follow_bottom,
            )
            .await;
        }
        GenMsg::ExtractProgress(progress) => {
            apply_extract_progress(
                lines,
                extract_preview,
                thinking_panel,
                progress,
                extract_progress_compact(ui_mode, headless),
            );
            *follow_bottom = true;
        }
        GenMsg::ExtractDone(result) => {
            finalize_extract_preview(lines, extract_preview);
            *ui_mode = UiMode::Idle;
            match result {
                Ok(full) => {
                    handle_extract_done(
                        full,
                        ui_mode,
                        lines,
                        turn,
                        params,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                }
                Err(e) => {
                    lines.push(err(e));
                    if goal_active(&params) {
                        if let Some(g) = params.session_meta.goal.as_mut() {
                            g.status = GoalStatus::Active;
                            g.block_reason = "提取失败，可 /goal resume 重试".into();
                        }
                        sync_shared_goal_from_meta(&params);
                        persist_goal(params);
                        lines.push(sys("Goal 暂停推进：提取失败。可 /goal resume。"));
                    }
                }
            }
            *follow_bottom = true;
        }
        GenMsg::GlobalExtractDone(result) => {
            finalize_extract_preview(lines, extract_preview);
            *ui_mode = UiMode::Idle;
            match result {
                Ok(full) => {
                    handle_global_extract_done(
                        full,
                        ui_mode,
                        lines,
                        params,
                        gen_tx,
                        follow_bottom,
                    );
                }
                Err(e) => lines.push(err(e)),
            }
            *follow_bottom = true;
        }
        GenMsg::GlobalAllExtractDone(result) => {
            finalize_extract_preview(lines, extract_preview);
            *ui_mode = UiMode::Idle;
            match result {
                Ok(full) => {
                    handle_global_all_extract_done(full, ui_mode, lines, follow_bottom);
                }
                Err(e) => lines.push(err(e)),
            }
            *follow_bottom = true;
        }
        GenMsg::ReverseDone(result) => {
            finalize_extract_preview(lines, extract_preview);
            *ui_mode = UiMode::Idle;
            match result {
                Ok(r) => {
                    let warn_n = r.warnings.len();
                    lines.push(sys(format!(
                        "逆向完成 · {} · 分析 {}/{} 段 · applied={} · 警告 {}",
                        r.kind.label(),
                        r.chunks_analyzed,
                        r.chunks_total,
                        r.applied_total,
                        warn_n
                    )));
                    if warn_n > 0 {
                        for w in r.warnings.iter().take(5) {
                            lines.push(sys(format!("  · {w}")));
                        }
                        if warn_n > 5 {
                            lines.push(sys(format!("  · …另有 {} 条警告", warn_n - 5)));
                        }
                    }
                    if goal_active(&params) {
                        mark_goal_reverse_kind_done(params, r.kind);
                        maybe_continue_goal(
                            ui_mode,
                            lines,
                            turn,
                            params,
                            tools,
                            gen_tx,
                            follow_bottom,
                        );
                    }
                }
                Err(e) => {
                    lines.push(err(e));
                    if goal_active(&params) {
                        if let Some(g) = params.session_meta.goal.as_mut() {
                            g.status = GoalStatus::Active;
                            g.block_reason = "逆向失败，可 /goal resume 重试".into();
                        }
                        sync_shared_goal_from_meta(&params);
                        persist_goal(params);
                        lines.push(sys("Goal 暂停推进：逆向失败。可 /goal resume。"));
                    }
                }
            }
            *follow_bottom = true;
        }
        GenMsg::ExtractResumeDone(result) => {
            finalize_extract_preview(lines, extract_preview);
            *ui_mode = UiMode::Idle;
            match result {
                Ok(r) => apply_extract_resume_result(
                    r,
                    ui_mode,
                    lines,
                    &params,
                    gen_tx,
                    follow_bottom,
                ),
                Err(e) => lines.push(err(e)),
            }
            *follow_bottom = true;
        }
        GenMsg::StyleAuditRevised(result) => {
            finalize_extract_preview(lines, extract_preview);
            lines.retain(|l| {
                !(matches!(l.kind, LineKind::System)
                    && (l.text.starts_with("提取进度：")
                        || l.text.starts_with("审计 · 按评分修订")))
            });
            match result {
                Ok((
                    pending,
                    profile,
                    audit,
                    round,
                    sample_title,
                    sample_text,
                    run_dir,
                )) => {
                    let full = WritingStyleExtractResult {
                        pending,
                        profile,
                        audit,
                        run_dir,
                        sample_chapter_title: sample_title,
                        sample_chapter_text: sample_text,
                    };
                    lines.push(sys(format!("已按评分修订并重审（第 {round} 轮）")));
                    handle_extract_done_with_round(
                        full,
                        round,
                        ui_mode,
                        lines,
                        turn,
                        params,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                }
                Err(e) => {
                    lines.push(err(e));
                    *ui_mode = UiMode::Idle;
                }
            }
            *follow_bottom = true;
        }
        GenMsg::AuditDone {
            tool,
            result,
            chapter_no,
        } => {
            UiProgressBridge::global().clear();
            finalize_extract_preview(lines, extract_preview);
            // 清掉「正在执行 …」动效行
            lines.retain(|l| {
                !(matches!(l.kind, LineKind::System)
                    && l.text.starts_with("正在执行 ")
                    && l.text.contains('…'))
            });
            let still_waiting = matches!(
                &ui_mode,
                UiMode::Auditing { cancel, .. }
                    if !cancel.load(Ordering::SeqCst)
            );
            if !still_waiting {
                // Esc 已取消等待，或状态已变：忽略迟到结果
                *follow_bottom = true;
            } else {
                *ui_mode = UiMode::Idle;
                match result {
                    Ok(report) => {
                        lines.push(sys(trunc_tool_summary_line(&report, 120)));
                        let _ = params.session_store.append(
                            &params.session_meta.id,
                            &TranscriptEvent::new(
                                *turn,
                                TranscriptKind::System,
                                report.clone(),
                            ),
                        );
                        let light_ok = audit_report_light(&report).is_some();
                        if tool == "worldbuild_audit" {
                            apply_audit_flags_from_report(
                                params,
                                "worldbuild_audit",
                                &report,
                                None,
                            );
                        }
                        if tool == "outline_audit" {
                            apply_audit_flags_from_report(
                                params,
                                "outline_audit",
                                &report,
                                None,
                            );
                        }
                        if tool == "body_audit" {
                            let audited_ch = chapter_no
                                .or_else(|| parse_chapter_no_from_text(&report))
                                .or_else(|| {
                                    build_domain_snapshot(&params)
                                        .latest_chapter_with_body()
                                });
                            apply_audit_flags_from_report(
                                params,
                                "body_audit",
                                &report,
                                audited_ch,
                            );
                        }
                        if tool == "maintain_audit" {
                            params.goal_maintain_audit_done = true;
                        }
                        if tool == "editor_audit" {
                            params.goal_editor_audit_done = true;
                            maybe_enter_editor_yes_no(
                                params,
                                ui_mode,
                                lines,
                                &report,
                                &[],
                            );
                        }
                        if matches!(
                            tool.as_str(),
                            "worldbuild_audit" | "outline_audit" | "body_audit"
                        ) {
                            if handle_goal_audit_report_outcome(
                                params,
                                lines,
                                *turn,
                                &tool,
                                light_ok,
                            ) {
                                *follow_bottom = true;
                                continue;
                            }
                        }
                    }
                    Err(e) => lines.push(err(e)),
                }
                *follow_bottom = true;
                maybe_continue_goal(
                    ui_mode,
                    lines,
                    turn,
                    params,
                    tools,
                    gen_tx,
                    follow_bottom,
                );
            }
        }
        GenMsg::GoalLlmDone { kind, result } => {
            lines.retain(|l| {
                !(matches!(l.kind, LineKind::System)
                    && (l.text.starts_with("Goal · 制定计划")
                        || l.text.starts_with("Goal · 主模型验收")
                        || l.text.starts_with("Goal · 判断计划项是否完成")
                        || (l.text.starts_with("正在执行 ") && l.text.contains('…'))))
            });
            let still_waiting = matches!(
                &ui_mode,
                UiMode::Auditing { cancel, .. }
                    if !cancel.load(Ordering::SeqCst)
            );
            if !still_waiting {
                *follow_bottom = true;
            } else {
                *ui_mode = UiMode::Idle;
                let is_plan = matches!(kind, GoalLlmKind::Plan);
                match (kind, result) {
                    (GoalLlmKind::Plan, Ok(raw)) => {
                        let ready = apply_goal_plan_result(
                            &raw,
                            lines,
                            turn,
                            params,
                        );
                        if ready && goal_active(&params) {
                            enter_goal_plan_confirm(
                                ui_mode,
                                lines,
                                &params,
                                gen_tx,
                                follow_bottom,
                            );
                        }
                    }
                    (GoalLlmKind::Verify, Ok(raw)) => {
                        apply_goal_verify_result(
                            &raw,
                            lines,
                            turn,
                            params,
                            ui_mode,
                            gen_tx,
                            follow_bottom,
                        );
                    }
                    (GoalLlmKind::ItemDone { item_id }, Ok(raw)) => {
                        apply_goal_item_done_result(
                            &item_id,
                            &raw,
                            lines,
                            turn,
                            params,
                            ui_mode,
                            tools,
                            gen_tx,
                            follow_bottom,
                        );
                    }
                    (_, Err(e)) => {
                        lines.push(err(format!("Goal 主模型失败：{e}")));
                        let snap = build_domain_snapshot(&params);
                        let mut ready_fallback = false;
                        if let Some(g) = params.session_meta.goal.as_mut() {
                            // 计划失败时用启发式回退，避免卡死
                            if is_plan && g.items.is_empty() {
                                let items = fallback_items_from_heuristic(g, &snap);
                                if items.is_empty() {
                                    g.phase = GoalPhase::Blocked;
                                    g.status = GoalStatus::Blocked;
                                    g.block_reason = e.clone();
                                    lines.push(sys(
                                        "Goal 暂停：无法制定计划。可 /goal resume 或换目标。",
                                    ));
                                } else {
                                    g.items = items;
                                    g.sync_body_limit_from_items();
                                    g.plan_version = g.plan_version.max(1);
                                    g.phase = GoalPhase::Executing;
                                    lines.push(sys(
                                        "Goal · 主模型失败，已用启发式回退计划：",
                                    ));
                                    lines.push(sys(g.format_checklist()));
                                    ready_fallback = true;
                                }
                            } else {
                                g.phase = GoalPhase::Blocked;
                                g.status = GoalStatus::Blocked;
                                g.block_reason = e;
                                lines.push(sys("Goal 暂停推进。可 /goal resume。"));
                            }
                        }
                        sync_shared_goal_from_meta(&params);
                        persist_goal(params);
                        if ready_fallback && goal_active(&params) {
                            enter_goal_plan_confirm(
                                ui_mode,
                                lines,
                                &params,
                                gen_tx,
                                follow_bottom,
                            );
                        }
                    }
                }
                *follow_bottom = true;
                maybe_continue_goal(
                    ui_mode,
                    lines,
                    turn,
                    params,
                    tools,
                    gen_tx,
                    follow_bottom,
                );
            }
        }
        GenMsg::GoalGateDone { result } => {
            UiProgressBridge::global().clear();
            let taken = std::mem::replace(ui_mode, UiMode::Idle);
            let UiMode::GoalGateJudging {
                request, purpose, ..
            } = taken
            else {
                *follow_bottom = true;
                continue;
            };
            match result {
                Ok(raw) => {
                    let opts = request
                        .questions
                        .first()
                        .map(|q| q.options.len())
                        .unwrap_or(0);
                    match parse_goal_gate_json(&raw, opts) {
                        Ok(gate) => {
                            let q = request.questions.first();
                            let label = q
                                .and_then(|q| q.options.get(gate.choice_index))
                                .map(|o| o.label.as_str())
                                .unwrap_or("?");
                            let header = q.map(|q| q.header.as_str()).unwrap_or("门闩");
                            let reason = if gate.reason.is_empty() {
                                String::new()
                            } else {
                                format!("：{}", gate.reason)
                            };
                            let msg = format!(
                                "Goal 代确认〔{header}〕选「{label}」{reason}"
                            );
                            push_sys_marker(&params, lines, *turn, &msg);
                            let resp = response_from_gate_choice(&request, gate.choice_index);
                            apply_user_input_response(
                                purpose,
                                resp,
                                &request,
                                ui_mode,
                                lines,
                                params,
                                queue,
                                turn,
                                tools,
                                gen_tx,
                                follow_bottom,
                            )
                            .await;
                        }
                        Err(e) => {
                            lines.push(err(format!("Goal 代确认解析失败：{e}")));
                            pause_active_goal(
                                params,
                                lines,
                                "代确认解析失败",
                            );
                        }
                    }
                }
                Err(e) => {
                    lines.push(err(format!("Goal 代确认失败：{e}")));
                    pause_active_goal(params, lines, "代确认失败");
                }
            }
            *follow_bottom = true;
        }
    }
}
    got_msg
}

