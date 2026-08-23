//! TUI 辅助（从 mod 拆出）。
use super::*;

pub(crate) fn start_generation(
    text: String,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let text = maybe_rewrite_drive_user_text(params, text);
    *follow_bottom = true;
    *turn += 1;
    let t = *turn;
    lines.push(user_line(&text));
    match params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(t, TranscriptKind::User, text.clone()),
    ) {
        Ok(()) => {
            if let Ok((meta, _)) = params.session_store.load(&params.session_meta.id) {
                params.session_meta.last_user_preview = meta.last_user_preview;
                params.session_meta.turn_count = meta.turn_count;
                params.session_meta.updated_at = meta.updated_at;
            }
        }
        Err(e) => {
            lines.push(err(format!("会话写入失败（将无法 resume）：{e}")));
        }
    }
    lines.push(sys("组装中…"));

    // 多轮历史（排除本轮刚 append 的 user）+ auto compact 阈值
    let mut chat_history = Vec::new();
    if let Ok((_, events)) = params.session_store.load(&params.session_meta.id) {
        let tokens = estimate_transcript_tokens(&events);
        let budget = ((params.window_tokens as f64) * params.budget_ratio * 0.8) as usize;
        if tokens > budget {
            lines.push(sys(format!(
                "transcript 约 {tokens} tokens，超过预算 80%（{budget}），建议 /compact"
            )));
        }
        chat_history = transcript_to_chat_history(&events);
        drop_trailing_current_user(&mut chat_history, &text);
    }

    let cancel = Arc::new(AtomicBool::new(false));
    *ui_mode = UiMode::Generating {
        cancel: cancel.clone(),
        turn: t,
        user_text: text.clone(),
        phase: TurnPhase::Streaming,
    };

    let agent = if params.status.agent_thread == "worldbuild" {
        params.worldbuild_agent.clone()
    } else if params.status.agent_thread == "outline" {
        params.outline_agent.clone()
    } else if params.status.agent_thread == "body" {
        params.body_agent.clone()
    } else if params.status.agent_thread == "maintain" {
        params.maintain_agent.clone()
    } else if params.status.agent_thread == "character" {
        params.character_agent.clone()
    } else if params.status.agent_thread == "shuangdian" {
        params.shuangdian_agent.clone()
    } else if params.status.agent_thread == "editor" {
        params.editor_agent.clone()
    } else if params.status.agent_thread == "polish" {
        params.polish_agent.clone()
    } else if params.status.agent_thread == "drive" {
        params.drive_agent.clone()
    } else {
        params.agent.clone()
    };
    let assembler = params.assembler.clone();
    let (provider, sampling_override) = resolve_thread_provider(params);
    let tools = tools.clone();
    let tx = gen_tx.clone();
    let max_tool_rounds = params.max_tool_rounds;
    let assemble_req = AssembleRequest {
        project_instructions: params.instructions.combined.clone(),
        project_id: params.project_id.clone(),
        window_tokens: params.window_tokens,
        budget_ratio: params.budget_ratio,
        prev_chapters: params.prev_chapters,
        inject_full_world_delta: params.inject_full_world_delta,
        agent_id: params.status.agent_thread.clone(),
        chapter_no: None,
        outline_near: outline_near_for_thread(params),
    };
    // Drive：按运行时白名单与 agent tools 求交（正文 gen/revise=`db_query`+`reference_read`；AuditProse→body_audit 整章审）
    let tool_allowlist: Option<Vec<String>> =
        if params.status.agent_thread == "drive" {
            params.session_meta.drive.as_ref().map(|d| {
                d.allowed_tools()
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect()
            })
        } else {
            None
        };

    let is_main = params.status.agent_thread == "main"
        || params.status.agent_thread.is_empty()
        || params.status.agent_thread == "narrative";
    let collab_ctx = if is_main {
        Some(build_collab_spawn_context(
            params,
            gen_tx,
            cancel.clone(),
            chat_history.clone(),
        ))
    } else {
        None
    };

    tokio::spawn(async move {
        let chunk_tx = tx.clone();
        let phase_tx = tx.clone();
        let tool_tx = tx.clone();
        let elicit_tx = tx.clone();
        let prog_tx = tx.clone();
        let (prog_fwd, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
        UiProgressBridge::global().attach(prog_fwd);
        let prog_forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                if prog_tx.send(GenMsg::ExtractProgress(p)).is_err() {
                    break;
                }
            }
        });
        let allow_ref = tool_allowlist.as_deref();
        let sampling_ref = sampling_override.as_ref();
        let result = agent
            .run_turn(
                &text,
                &chat_history,
                assemble_req,
                assembler,
                provider,
                &tools,
                max_tool_rounds,
                Some(cancel),
                move |delta| {
                    let _ = chunk_tx.send(GenMsg::Chunk(delta.to_string()));
                },
                move |phase| {
                    let _ = phase_tx.send(GenMsg::Phase(phase));
                },
                move |summary| {
                    let _ = tool_tx.send(GenMsg::ToolSummary(summary.to_string()));
                },
                move |req| {
                    let tx = elicit_tx.clone();
                    Box::pin(async move {
                        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
                        if tx
                            .send(GenMsg::NeedUserInput {
                                request: req,
                                response_tx: resp_tx,
                            })
                            .is_err()
                        {
                            return None;
                        }
                        resp_rx.await.ok().flatten()
                    })
                },
                move |call| {
                    let ctx = collab_ctx.clone();
                    Box::pin(async move {
                        match ctx {
                            Some(c) => handle_collab_tool(&c, call).await,
                            None => xujing_agent::CollabToolResult {
                                summary: "协作委派仅 main 线程可用".into(),
                            },
                        }
                    })
                },
                true, // 用户当前线程可 elicit；协作子轮在 collab.rs 传 false
                allow_ref,
                sampling_ref,
            )
            .await;
        UiProgressBridge::global().clear();
        let _ = prog_forward.abort();
        let _ = tx.send(GenMsg::Done(result));
    });
}

/// 流式增量上屏：去掉「组装中」，追加到本轮 Narrative 行；若已形成完整【技法】块则提前分色。
/// 回合边界 = 最后一条 User 行或「Goal · 」标记行（Goal 续跑轮不推 User 行）。
pub(crate) fn current_turn_narrative_idx(lines: &[ChatLine]) -> Option<usize> {
    let last_user = lines.iter().rposition(|l| matches!(l.kind, LineKind::User))?;
    let boundary = lines
        .iter()
        .rposition(|l| matches!(l.kind, LineKind::System) && l.text.starts_with("Goal · "))
        .map_or(last_user, |g| g.max(last_user));
    lines
        .iter()
        .enumerate()
        .skip(boundary + 1)
        .rposition(|(_, l)| matches!(l.kind, LineKind::Narrative))
        .map(|rel| boundary + 1 + rel)
}

pub(crate) fn apply_narrative_chunk(lines: &mut Vec<ChatLine>, delta: &str) {
    if delta.is_empty() {
        return;
    }
    remove_assembling_lines(lines);
    if let Some(idx) = current_turn_narrative_idx(lines) {
        lines[idx].text.push_str(delta);
        lines[idx].rendered = None;
        try_split_craft_check_streaming_at(lines, idx);
        return;
    }
    lines.push(ChatLine::new(LineKind::Narrative, delta.to_string()));
    try_split_craft_check_streaming_at(lines, lines.len() - 1);
}

pub(crate) const CRAFT_CHECK_START: &str = "【技法】";
pub(crate) const CRAFT_CHECK_END: &str = "【技法结束】";

/// 将文本拆成 CraftCheck + Narrative（若无完整技法块则整段 Narrative）。
pub(crate) fn split_craft_check_narrative(text: &str) -> Vec<(LineKind, String)> {
    let trimmed = text.trim_start();
    let Some(start) = trimmed.find(CRAFT_CHECK_START) else {
        return vec![(LineKind::Narrative, text.to_string())];
    };
    // 仅当技法块在可见输出最前（允许前导空白）
    if start != 0 {
        return vec![(LineKind::Narrative, text.to_string())];
    }
    let after_start = &trimmed[CRAFT_CHECK_START.len()..];
    let Some(end_rel) = after_start.find(CRAFT_CHECK_END) else {
        return vec![(LineKind::Narrative, text.to_string())];
    };
    let craft_body = after_start[..end_rel].trim();
    let rest = after_start[end_rel + CRAFT_CHECK_END.len()..].trim_start();
    let mut out = Vec::new();
    let mut craft = String::from(CRAFT_CHECK_START);
    if !craft_body.is_empty() {
        craft.push('\n');
        craft.push_str(craft_body);
    }
    craft.push('\n');
    craft.push_str(CRAFT_CHECK_END);
    out.push((LineKind::CraftCheck, craft));
    if !rest.is_empty() {
        out.push((LineKind::Narrative, rest.to_string()));
    }
    out
}

/// 流式：指定 Narrative 已含完整【技法结束】时拆成 CraftCheck + Narrative。
pub(crate) fn try_split_craft_check_streaming_at(lines: &mut Vec<ChatLine>, idx: usize) {
    let Some(line) = lines.get(idx) else {
        return;
    };
    if !matches!(line.kind, LineKind::Narrative) {
        return;
    }
    if !line.text.contains(CRAFT_CHECK_END) {
        return;
    }
    let parts = split_craft_check_narrative(&line.text);
    if parts.len() < 2 && !matches!(parts.first().map(|p| &p.0), Some(LineKind::CraftCheck)) {
        return;
    }
    if parts.len() == 1 && matches!(parts[0].0, LineKind::Narrative) {
        return;
    }
    lines.remove(idx);
    for (i, (kind, text)) in parts.into_iter().enumerate() {
        lines.insert(idx + i, ChatLine::new(kind, text));
    }
}

/// 流式：末尾 Narrative 已含完整【技法结束】时拆成 CraftCheck + Narrative。
pub(crate) fn try_split_craft_check_streaming(lines: &mut Vec<ChatLine>) {
    let Some(idx) = lines
        .iter()
        .rposition(|l| matches!(l.kind, LineKind::Narrative))
    else {
        return;
    };
    try_split_craft_check_streaming_at(lines, idx);
}

/// Done 定稿：去掉本轮流式末尾的 Narrative/CraftCheck，再按定稿文本拆分写入。
pub(crate) fn finalize_narrative_with_craft_split(lines: &mut Vec<ChatLine>, narrative: &str) {
    while matches!(
        lines.last().map(|l| &l.kind),
        Some(LineKind::Narrative | LineKind::CraftCheck)
    ) {
        lines.pop();
    }
    for (kind, text) in split_craft_check_narrative(narrative) {
        lines.push(ChatLine::new(kind, text));
    }
}

pub(crate) fn remove_assembling_lines(lines: &mut Vec<ChatLine>) {
    lines.retain(|l| {
        !(matches!(l.kind, LineKind::System)
            && (l.text.contains("组装")
                || l.text.contains("状态提取中")
                || l.text.contains("工具调用中")))
    });
}

pub(crate) fn narrative_insert_index(lines: &[ChatLine]) -> Option<usize> {
    lines
        .iter()
        .rposition(|l| matches!(l.kind, LineKind::Narrative))
}

pub(crate) async fn handle_gen_done(
    result: Result<NarrativeTurnResult, String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    queue: &mut VecDeque<String>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    remove_assembling_lines(lines);

    let gen_turn = match ui_mode {
        UiMode::Generating { turn, .. } => *turn,
        _ => *turn,
    };
    *ui_mode = UiMode::Idle;

    match result {
        Ok(turn_result) => {
            let streamed_idx = narrative_insert_index(lines);

            // context / tools 插到流式 Narrative 之前
            let mut preface: Vec<ChatLine> = Vec::new();
            if turn_result.context_truncated {
                preface.push(sys(if turn_result.context_note.is_empty() {
                    "上下文已按 Token 预算裁剪。".into()
                } else {
                    turn_result.context_note.clone()
                }));
            }
            for s in &turn_result.tool_summaries {
                preface.push(ChatLine::new(LineKind::Tool, s.text.clone()));
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(gen_turn, TranscriptKind::ToolSummary, s.text.clone()),
                );
            }
            if !preface.is_empty() {
                let at = streamed_idx.unwrap_or(lines.len());
                for (i, line) in preface.into_iter().enumerate() {
                    lines.insert(at + i, line);
                }
            }

            // 定稿：拆【技法】块分色，其余 Narrative
            finalize_narrative_with_craft_split(lines, &turn_result.narrative);
            let _ = params.session_store.append(
                &params.session_meta.id,
                &TranscriptEvent::new(
                    gen_turn,
                    TranscriptKind::AssistantNarrative,
                    turn_result.narrative.clone(),
                ),
            );

            if turn_result.cancelled {
                cancel_collab_with_parent(params);
                lines.push(sys(
                    "已中断：正文保留为草稿 pending，默认不 commit。可用 /mode 后重新生成。",
                ));
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(gen_turn, TranscriptKind::System, "生成已中断，未 commit"),
                );
                drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                try_enter_collab_pending_gate(
                    params,
                    lines,
                    ui_mode,
                    gen_tx,
                    follow_bottom,
                    gen_turn,
                );
                return;
            }

            // Goal tools 可能已改状态；同步 meta，并记录审计迹象
            sync_meta_from_shared_goal(params);
            note_goal_audits_from_text(params, &turn_result.narrative, None);
            for s in &turn_result.tool_summaries {
                note_goal_audits_from_text(params, &s.text, s.tool.as_deref());
            }
            if params.session_meta.goal.is_some() {
                persist_goal(params);
            }

            record_usage(
                params,
                turn_result.prompt_tokens_est,
                turn_result.completion_tokens_est,
            );
            params.status.last_ctx_tokens = turn_result.prompt_tokens_est;

            let sb = *params.sandbox.lock().unwrap_or_else(|e| e.into_inner());
            let ap = *params.approval.lock().unwrap_or_else(|e| e.into_inner());
            let decision = decide_writeback_with_goal(
                sb,
                ap,
                WriteOpKind::SchemaSafe,
                goal_active(params),
                goal_confirm_of(params),
                params.goal_audit_fix_active.is_some(),
            );
            let mut pending = turn_result.pending;

            // Drive：未采纳轮丢弃误出拟写入，改走门闩
            if params.status.agent_thread == "drive" {
                let allow = params
                    .session_meta
                    .drive
                    .as_ref()
                    .map(|d| d.stage.allows_writeback())
                    .unwrap_or(false);
                if !allow {
                    if !pending.state_changes.changes.is_empty() {
                        lines.push(sys("Drive 未采纳轮已忽略拟写入。"));
                        pending.state_changes.changes.clear();
                    }
                }
            }

            // 草案阶段：丢弃误出的拟写入，收集草案后推进队列
            if params.editor_fix_phase == EditorFixPhase::Drafting
                && !params.editor_fix_queue.is_empty()
            {
                if !pending.state_changes.changes.is_empty() {
                    lines.push(sys("草案阶段已忽略拟写入（本轮不写库）。"));
                }
                let item = params.editor_fix_queue.front().cloned().unwrap();
                let draft = extract_fix_draft(&turn_result.narrative, 4000);
                params.editor_fix_drafts.push((item, draft));
                params.editor_fix_queue.pop_front();
                lines.push(sys("已收草案，继续下一条…"));
                if params.editor_fix_queue.is_empty() {
                    begin_editor_commit_review(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                } else {
                    begin_next_editor_fix(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                }
                return;
            }

            // 汇总/复审回合结束：丢弃误出拟写入，解析入库建议
            if matches!(
                params.editor_fix_phase,
                EditorFixPhase::Synthesizing | EditorFixPhase::Reviewing
            ) && params.status.agent_thread == "editor"
            {
                if !pending.state_changes.changes.is_empty() {
                    lines.push(sys("汇总/复审阶段已忽略拟写入。"));
                    pending.state_changes.changes.clear();
                }
                params.editor_fix_phase = EditorFixPhase::Reviewing;
                lines.push(sys("编辑汇总结束。"));
                maybe_enter_editor_commit_yes_no(
                    params,
                    ui_mode,
                    lines,
                    &turn_result.narrative,
                    &turn_result.tool_summaries,
                );
                drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                return;
            }

            // 统一写库轮：无有效变更则提示格式；保留草案便于重写
            if params.editor_fix_phase == EditorFixPhase::Writing
                && params.status.agent_thread == "editor"
                && pending.state_changes.changes.is_empty()
            {
                if has_complete_write_block(&turn_result.narrative) {
                    lines.push(sys(
                        "有拟写入块但未解析出变更（须 entity:/action: 与 schema 字段）。未写库。",
                    ));
                    for w in &pending.state_changes.warnings {
                        lines.push(sys(format!("⚠ {w}")));
                    }
                } else {
                    lines.push(sys(
                        "editor 统一写库轮无拟写入块，未写库。",
                    ));
                }
                params.editor_fix_queue.clear();
                params.editor_fix_phase = EditorFixPhase::Idle;
                lines.push(sys(
                    "草案已保留。可再说「重新统一写库」，或「重新出【入库建议】」。",
                ));
                drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                return;
            }

            // 非写库的 editor 轮：丢弃误出拟写入，走审计门闩
            if params.status.agent_thread == "editor"
                && params.editor_fix_phase != EditorFixPhase::Writing
                && !pending.state_changes.changes.is_empty()
            {
                lines.push(sys("审定轮已忽略拟写入（仅统一写库轮可入库）。"));
                pending.state_changes.changes.clear();
            }

            // 建设定/大纲/正文对话轮次无变更时跳过写回；主叙事仍可只落 outputs
            if pending.state_changes.changes.is_empty()
                && (params.status.agent_thread == "worldbuild"
                    || params.status.agent_thread == "outline"
                    || params.status.agent_thread == "body"
                    || params.status.agent_thread == "polish"
                    || params.status.agent_thread == "drive"
                    || params.status.agent_thread == "maintain"
                    || params.status.agent_thread == "character"
                    || params.status.agent_thread == "shuangdian"
                    || params.status.agent_thread == "editor")
            {
                // Goal 写项：空响应 / 拟写入未闭合 / 无拟写入 → 交付失败门闩
                if goal_active(params)
                    && params.goal_active_item_id.is_some()
                    && is_goal_write_delivery_thread(&params.status.agent_thread)
                {
                    let narrative = turn_result.narrative.as_str();
                    let (reason, hint): (&str, String) = if narrative.trim().is_empty() {
                        (
                            "空响应（无正文）",
                            "上一轮模型返回空内容。本轮须输出完整交付物与闭合的【本轮拟写入】…【拟写入结束】。".to_string(),
                        )
                    } else if has_incomplete_write_block(narrative) {
                        (
                            "拟写入未闭合（截断）",
                            "上一轮【本轮拟写入】未写到【拟写入结束】。须完整闭合块；宁可少写条目，禁止半截字段结束。".to_string(),
                        )
                    } else if !has_complete_write_block(narrative) {
                        (
                            "无完整拟写入块",
                            "上一轮未输出完整【本轮拟写入】…【拟写入结束】。本轮须直接写出并闭合，禁止只交讨论稿。".to_string(),
                        )
                    } else if let Some(iron_hint) = goal_delivery_iron_violations(narrative) {
                        ("正文铁律自检未通过", iron_hint)
                    } else {
                        // 有完整块但解析为空：走普通 tip，仍计交付失败
                        (
                            "拟写入未解析出变更",
                            "上一轮有拟写入块但未解析出可入库变更。请核对 entity/字段 schema，重新输出完整拟写入。".to_string(),
                        )
                    };
                    let paused = handle_goal_delivery_failure(
                        params,
                        lines,
                        gen_turn,
                        reason,
                        &hint,
                    );
                    if !paused {
                        // 仍给用户可见 tip
                        let tip = if params.status.agent_thread == "outline" {
                            "本轮无已确认大纲变更，未写库。"
                        } else if params.status.agent_thread == "body" {
                            "本轮无已确认正文/世界增量，未写库。"
                        } else {
                            "本轮无已确认设定变更，未写库。"
                        };
                        lines.push(sys(tip));
                    }
                    drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                    if !paused {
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
                    return;
                }
                let tip = if params.status.agent_thread == "outline" {
                    "本轮无已确认大纲变更，未写库。"
                } else if params.status.agent_thread == "body" {
                    "本轮无已确认正文/世界增量，未写库。"
                } else if params.status.agent_thread == "polish" {
                    "本轮无已确认润色正文，未写库。"
                } else if params.status.agent_thread == "drive" {
                    // Drive 非采纳轮：进门闩，不写库
                    if maybe_enter_drive_gate_after_turn(
                        params,
                        ui_mode,
                        lines,
                        &turn_result.narrative,
                        &turn_result.tool_summaries,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    ) {
                        drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                        return;
                    }
                    "本轮无已确认 Drive 写库，未写库。"
                } else if params.status.agent_thread == "maintain" {
                    "本轮无已确认维护变更，未写库。"
                } else if params.status.agent_thread == "character" {
                    "本轮无已确认人物/关系变更，未写库。"
                } else if params.status.agent_thread == "shuangdian" {
                    "本轮无已确认爽点变更，未写库。"
                } else if params.status.agent_thread == "editor" {
                    "编辑审定未写库。"
                } else {
                    "本轮无已确认设定变更，未写库。"
                };
                if params.status.agent_thread == "editor" {
                    // 优先认【入库建议】（再复审通过时 phase 可能已是 Idle）
                    let mut texts: Vec<&str> = vec![turn_result.narrative.as_str()];
                    for s in &turn_result.tool_summaries {
                        texts.push(s.text.as_str());
                    }
                    let has_advice = texts.iter().any(|t| parse_commit_advice(t).is_some());
                    if has_advice {
                        maybe_enter_editor_commit_yes_no(
                            params,
                            ui_mode,
                            lines,
                            &turn_result.narrative,
                            &turn_result.tool_summaries,
                        );
                    } else {
                        lines.push(sys(tip));
                        maybe_enter_editor_yes_no(
                            params,
                            ui_mode,
                            lines,
                            &turn_result.narrative,
                            &turn_result.tool_summaries,
                        );
                    }
                } else {
                    lines.push(sys(tip));
                }
                drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                return;
            }

            match decision {
                WritebackDecision::Auto => match do_commit(params, &mut pending, gen_turn) {
                    Ok(out) => {
                        lines.push(sys(out.msg));
                        let item_id = params.goal_active_item_id.clone();
                        if out.body_failed {
                            // 正文写库失败：不当作交付；计入交付失败（≤2 次后暂停）
                            if goal_active(params) && item_id.is_some() {
                                let paused = handle_goal_delivery_failure(
                                    params,
                                    lines,
                                    gen_turn,
                                    "正文写库失败（chapter_body 未入库）",
                                    "上一轮 chapter_body 未成功入库（正文过短/解析为空/缺 outline_chapter_id）。本轮须重写并闭合【本轮拟写入】…【拟写入结束】。",
                                );
                                if paused {
                                    drain_queue(
                                        queue,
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
                            }
                        } else if let Some(id) = item_id {
                            clear_goal_delivery_fail(params, &id);
                        }
                        if params.editor_fix_phase == EditorFixPhase::Writing {
                            lines.push(sys("editor 统一写库已完成。"));
                            clear_editor_fix_state(params);
                        }
                    }
                    Err(e) => lines.push(err(e)),
                },
                WritebackDecision::NeedConfirm => {
                    if let Some(id) = params.goal_active_item_id.clone() {
                        clear_goal_delivery_fail(params, &id);
                    }
                    let mut summaries = pending.change_summaries();
                    for w in &pending.state_changes.warnings {
                        summaries.push(format!("⚠ {w}"));
                    }
                    let diff = pending_diff_summary(&pending.narrative, &summaries);
                    lines.push(sys(diff));
                    let n = summaries.len();
                    let req = if goal_active(params) {
                        choice3_request(
                            "pending",
                            "写回",
                            &format!("确认将以上约 {n} 项变更写入数据库？"),
                            "提交(推荐)",
                            "确认入库",
                            "跳过本批继续",
                            "丢弃本次拟写入，继续 Goal",
                            "暂停 Goal",
                            "丢弃拟写入并暂停编排",
                        )
                    } else {
                        yes_no_request(
                            "pending",
                            "写回",
                            &format!("确认将以上约 {n} 项变更写入数据库？"),
                            "提交",
                            "确认入库",
                            "丢弃",
                            "放弃本次拟写入",
                        )
                    };
                    enter_or_llm_gate(
                        ui_mode,
                        lines,
                        params,
                        gen_tx,
                        follow_bottom,
                        req,
                        UserInputPurpose::PendingWriteback {
                            pending,
                            turn: gen_turn,
                            collab_task: None,
                        },
                    );
                    return; // 确认前不 drain queue
                }
                WritebackDecision::Forbidden => {
                    lines.push(err(
                        "写回被拒绝（沙箱 read-only）。可用 /mode workspace-write。",
                    ));
                }
            }
        }
        Err(e) => {
            let err_msg = e.to_string();
            lines.push(err(err_msg.clone()));
            if goal_active(params)
                && params.goal_active_item_id.is_some()
                && is_goal_write_delivery_thread(&params.status.agent_thread)
            {
                let paused = handle_goal_delivery_failure(
                    params,
                    lines,
                    gen_turn,
                    &format!("生成失败：{err_msg}"),
                    "上一轮生成失败。本轮须重新输出完整交付物与闭合的【本轮拟写入】…【拟写入结束】。",
                );
                drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                if !paused {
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
                return;
            }
        }
    }

    drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
    if matches!(ui_mode, UiMode::Idle) {
        try_enter_collab_pending_gate(params, lines, ui_mode, gen_tx, follow_bottom, gen_turn);
    }
    if matches!(ui_mode, UiMode::Idle) {
        maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
    }
}

pub(crate) fn drain_queue(
    queue: &mut VecDeque<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if !matches!(ui_mode, UiMode::Idle) {
        return;
    }
    if let Some(next) = queue.pop_front() {
        lines.push(sys(format!("执行队列：{next}")));
        start_generation(
            next,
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

pub(crate) async fn invoke_audit_tool(
    tools: Arc<ToolRegistry>,
    tool_name: &str,
    args: serde_json::Value,
) -> Result<(String, Option<i64>), String> {
    let tool = tools
        .get(tool_name)
        .ok_or_else(|| format!("未注册工具 {tool_name}"))?;
    match tool.invoke(args).await {
        Ok(res) => {
            let chapter_no = res.data.get("chapter_no").and_then(|v| v.as_i64());
            if let Some(report) = res.data.get("report").and_then(|v| v.as_str()) {
                if !report.trim().is_empty() {
                    return Ok((report.to_string(), chapter_no));
                }
            }
            if res.summary.trim().is_empty() {
                Err("审计工具返回空结果".into())
            } else {
                Ok((res.summary, chapter_no))
            }
        }
        Err(e) => Err(e.to_string()),
    }
}
