//! Editor 审定流程：样式审计卡、草案收集、统一写库门闩。
use super::*;

pub(crate) fn enter_style_audit_card(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    pending: PendingCraftUpdate,
    profile: serde_json::Value,
    audit: StyleAuditReport,
    round: u32,
    sample_title: String,
    sample_text: String,
    run_dir: Option<PathBuf>,
) {
    use xujing_agent::{UserQuestion, UserQuestionOption};
    let req = if goal_active(params) {
        choice3_request(
            "style",
            "审计",
            &format!("文风/技法审计结果如何处理？（第 {round} 轮修订）"),
            "接受(推荐)",
            "进入技法人库确认",
            "再改一版",
            "按评分修订并重审",
            "丢弃并暂停",
            "丢弃结果并暂停 Goal",
        )
    } else {
        UserInputRequest {
            questions: vec![UserQuestion {
                id: "style".into(),
                header: "审计".into(),
                question: format!(
                    "文风/技法审计结果如何处理？（第 {round} 轮修订）"
                ),
                options: vec![
                    UserQuestionOption {
                        label: "接受".into(),
                        description: "进入技法人库确认".into(),
                    },
                    UserQuestionOption {
                        label: "再改一版".into(),
                        description: "按评分修订并重审".into(),
                    },
                ],
                is_other: true,
            }],
        }
    };
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        req,
        UserInputPurpose::StyleAudit {
            pending,
            profile,
            audit,
            round,
            sample_title,
            sample_text,
            run_dir,
        },
    );
}

pub(crate) fn maybe_enter_editor_yes_no(
    _params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
    tool_summaries: &[xujing_agent::ToolCallSummary],
) {
    let mut texts: Vec<&str> = vec![narrative];
    for s in tool_summaries {
        texts.push(s.text.as_str());
    }
    let routes = collect_fix_routes_from_texts(&texts);
    if routes.is_empty() {
        lines.push(sys(
            "未解析到【修复路由】条目。可再说审计要求，或 /editor audit。",
        ));
        return;
    }
    let mut preview = String::from("修复路由预览：\n");
    for (i, r) in routes.iter().enumerate() {
        preview.push_str(&format!(
            "{}. {} — {} — {}\n",
            i + 1,
            r.agent,
            r.issue,
            r.evidence
        ));
    }
    preview.push_str("请在下方卡片确认是否收集草案。");
    lines.push(sys(preview));
    let n = routes.len();
    enter_user_input(
        ui_mode,
        yes_no_request(
            "dispatch",
            "派修",
            &format!("是否按 {n} 条路由依次收集修改草案（本轮不写库）？"),
            "收集草案",
            "开始派各域 Agent 出【修改草案】",
            "合并要求",
            "稍后输入合并审计要求再审",
        ),
        UserInputPurpose::EditorDispatch { routes },
    );
}

pub(crate) fn clear_editor_fix_state(params: &mut RunParams) {
    params.editor_fix_queue.clear();
    params.editor_fix_routes.clear();
    params.editor_fix_drafts.clear();
    params.editor_fix_phase = EditorFixPhase::Idle;
}

pub(crate) fn maybe_enter_editor_commit_yes_no(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
    tool_summaries: &[xujing_agent::ToolCallSummary],
) {
    let mut texts: Vec<&str> = vec![narrative];
    for s in tool_summaries {
        texts.push(s.text.as_str());
    }
    let mut advice = None;
    for t in &texts {
        if let Some(a) = parse_commit_advice(t) {
            advice = Some(a);
            break;
        }
    }
    let Some((approved, reason)) = advice else {
        lines.push(sys(
            "未解析到【入库建议】。可再说审计要求，或 /editor audit。",
        ));
        clear_editor_fix_state(params);
        return;
    };
    if !approved {
        params.editor_fix_queue.clear();
        params.editor_fix_phase = EditorFixPhase::Idle;
        lines.push(sys(format!(
            "编辑判定不通过，不写库。理由：{reason}\n\
请按缺口修正后，再说「重新出【入库建议】」（禁止拟写入）；通过后会出现写库确认卡片。"
        )));
        return;
    }
    lines.push(sys(format!("入库建议：通过\n理由：{reason}")));
    enter_user_input(
        ui_mode,
        yes_no_request(
            "commit",
            "写库",
            "是否由 editor 统一输出拟写入并入库？",
            "统一写库",
            "一次输出全部【本轮拟写入】块，再确认 pending",
            "取消",
            "保留草案，不写库",
        ),
        UserInputPurpose::EditorCommitWrite { reason },
    );
}

pub(crate) async fn finish_user_input_cancel(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    queue: &mut VecDeque<String>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    input: &mut InputState,
) {
    let taken = std::mem::replace(ui_mode, UiMode::Idle);
    input.clear();
    let UiMode::AwaitingUserInput { purpose, .. } = taken else {
        return;
    };
    match purpose {
        UserInputPurpose::EditorToolElicit {
            response_tx,
            cancel,
            turn: t,
            user_text,
            phase,
        } => {
            lines.push(sys("已取消问答（工具将收到 cancelled）。"));
            let _ = response_tx.send(None);
            *ui_mode = UiMode::Generating {
                cancel,
                turn: t,
                user_text,
                phase,
            };
        }
        UserInputPurpose::EditorDispatch { .. } => {
            lines.push(sys("已取消派修门闩。"));
            clear_editor_fix_state(params);
        }
        UserInputPurpose::EditorCommitWrite { .. } => {
            lines.push(sys("已取消入库写库。"));
            clear_editor_fix_state(params);
        }
        UserInputPurpose::PendingWriteback {
            pending: _,
            turn: t,
            collab_task,
        } => {
            if let Some(name) = collab_task {
                params.collab_hub.clear_task_pending(&name);
                persist_collab_meta(params);
            }
            lines.push(sys("已丢弃 pending，未写入数据库。"));
            let _ = params.session_store.append(
                &params.session_meta.id,
                &TranscriptEvent::new(t, TranscriptKind::System, "用户丢弃 pending"),
            );
            if params.editor_fix_phase == EditorFixPhase::Writing {
                lines.push(sys("已取消 editor 统一写库。"));
                clear_editor_fix_state(params);
            }
            drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
        }
        UserInputPurpose::CraftConfirm { .. } => {
            lines.push(sys("已丢弃候选技法，未写入技法库。"));
            let _ = params.session_store.append(
                &params.session_meta.id,
                &TranscriptEvent::new(*turn, TranscriptKind::System, "用户丢弃技法候选"),
            );
        }
        UserInputPurpose::GlobalCraftConfirm { .. } => {
            lines.push(sys("已丢弃段落效果候选，未写入全局技法库。"));
        }
        UserInputPurpose::ExtractOverwrite {
            source_path,
            existing_title,
            ..
        } => {
            lines.push(sys(format!(
                "已取消提取（未覆盖「{existing_title}」· {source_path}）。"
            )));
        }
        UserInputPurpose::StyleAudit { .. } => {
            lines.push(sys("已丢弃文风提取与审计结果，未写入技法库。"));
        }
        UserInputPurpose::GoalPlanConfirm => {
            lines.push(sys("已取消计划确认（Goal 未推进）。可 /goal resume 或换目标。"));
            pause_active_goal(params, lines, "用户取消计划确认");
        }
        UserInputPurpose::GoalVerifyContinue { .. } => {
            lines.push(sys("已取消验收确认。"));
            pause_active_goal(params, lines, "用户取消验收确认");
        }
        UserInputPurpose::DriveBeatsGate | UserInputPurpose::DriveProseGate => {
            lines.push(sys("已取消 Drive 门闩。可用 /drive <章号> 重新开始。"));
        }
        UserInputPurpose::DriveClarifyGate => {
            lines.push(sys(
                "已取消效果确认卡片。可继续输入补充，或说「确认」后出细纲。",
            ));
            if let Some(d) = params.session_meta.drive.as_mut() {
                d.stage = DriveStage::WaitingClarify;
            }
            persist_drive_runtime(params);
        }
        UserInputPurpose::DriveRewriteConfirm => {
            lines.push(sys("已取消重写。原正文保持现状，Drive 未启动。"));
            params.session_meta.drive = None;
            persist_drive_runtime(params);
        }
        UserInputPurpose::DriveGateRestartConfirm => {
            lines.push(sys("已取消门闩重开确认。Drive 保持现状。"));
            params.session_meta.drive = None;
            persist_drive_runtime(params);
        }
    }
}

pub(crate) async fn finish_user_input_submit(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    queue: &mut VecDeque<String>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    input: &mut InputState,
) {
    let taken = std::mem::replace(ui_mode, UiMode::Idle);
    input.clear();
    let UiMode::AwaitingUserInput { overlay, purpose } = taken else {
        return;
    };
    let resp = overlay.build_response();
    lines.push(sys(format_response_summary(&overlay.request, &resp)));
    *follow_bottom = true;
    apply_user_input_response(
        purpose,
        resp,
        &overlay.request,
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

pub(crate) async fn apply_user_input_response(
    purpose: UserInputPurpose,
    resp: UserInputResponse,
    _request: &UserInputRequest,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    queue: &mut VecDeque<String>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    match purpose {
        UserInputPurpose::EditorToolElicit {
            response_tx,
            cancel,
            turn: t,
            user_text,
            phase,
        } => {
            let _ = response_tx.send(Some(resp));
            *ui_mode = UiMode::Generating {
                cancel,
                turn: t,
                user_text,
                phase,
            };
        }
        UserInputPurpose::EditorDispatch { routes } => {
            if resp.is_yes("dispatch") {
                if routes.is_empty() {
                    lines.push(sys("路由为空，无需派修。"));
                    clear_editor_fix_state(params);
                } else {
                    params.editor_fix_routes = routes.clone();
                    params.editor_fix_drafts.clear();
                    params.editor_fix_phase = EditorFixPhase::Drafting;
                    params.editor_fix_queue = routes.into();
                    lines.push(sys("开始按路由依次收集修改草案（本轮不写库）…"));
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
            } else {
                clear_editor_fix_state(params);
                *ui_mode = UiMode::AwaitingEditorBrief;
                lines.push(sys(
                    "请输入合并后的审计要求（下一句整段将重新取库审定）。",
                ));
            }
        }
        UserInputPurpose::EditorCommitWrite { reason } => {
            if resp.is_yes("commit") {
                if params.editor_fix_drafts.is_empty() && params.editor_fix_routes.is_empty()
                {
                    lines.push(sys("无草案可写库。"));
                    clear_editor_fix_state(params);
                } else {
                    lines.push(sys(format!(
                        "编辑判定可入库：{reason}\n由 editor 统一输出拟写入（一次确认入库）…"
                    )));
                    begin_editor_unified_write(
                        params,
                        ui_mode,
                        lines,
                        turn,
                        tools,
                        gen_tx,
                        follow_bottom,
                    );
                }
            } else {
                lines.push(sys("已拒绝入库写库。"));
                clear_editor_fix_state(params);
            }
        }
        UserInputPurpose::PendingWriteback {
            mut pending,
            turn: t,
            collab_task,
        } => {
            let label = resp.selected_label("pending").unwrap_or("");
            let skip = label.contains("跳过");
            let pause = label.contains("暂停");
            if resp.is_yes("pending") {
                match do_commit(params, &mut pending, t) {
                    Ok(out) => lines.push(sys(out.msg)),
                    Err(e) => lines.push(err(e)),
                }
                if params.editor_fix_phase == EditorFixPhase::Writing {
                    lines.push(sys("editor 统一写库已完成。"));
                    clear_editor_fix_state(params);
                }
            } else {
                lines.push(sys("已丢弃 pending，未写入数据库。"));
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(t, TranscriptKind::System, "用户丢弃 pending"),
                );
                if params.editor_fix_phase == EditorFixPhase::Writing {
                    lines.push(sys("已取消 editor 统一写库。"));
                    clear_editor_fix_state(params);
                }
                if pause {
                    pause_active_goal(params, lines, "用户在写库门闩暂停");
                }
            }
            if let Some(name) = collab_task {
                params.collab_hub.clear_task_pending(&name);
                persist_collab_meta(params);
            }
            drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            if !pause {
                // 提交或跳过本批：继续 Goal；暂停则不再续跑
                let _ = skip;
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            }
        }
        UserInputPurpose::CraftConfirm {
            mut pending,
            run_dir,
        } => {
            let label = resp.selected_label("craft").unwrap_or("");
            let pause = label.contains("暂停");
            if resp.is_yes("craft") {
                let kind = pending.kind;
                match do_commit_crafts(params, &mut pending) {
                    Ok(msg) => {
                        if let Some(ref dir) = run_dir {
                            let _ = mark_stage(dir, ExtractStage::Done);
                        }
                        lines.push(sys(msg));
                        if goal_active(params) {
                            mark_goal_extract_kind_done(params, kind);
                        }
                    }
                    Err(e) => lines.push(err(e)),
                }
            } else {
                lines.push(sys("已丢弃候选技法，未写入技法库。"));
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(*turn, TranscriptKind::System, "用户丢弃技法候选"),
                );
                if pause {
                    pause_active_goal(params, lines, "用户在技法人库门闩暂停");
                }
            }
            drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            if !pause {
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            }
        }
        UserInputPurpose::GlobalCraftConfirm {
            mut pending,
            run_dir,
        } => {
            if resp.is_yes("craft") {
                match do_commit_global_effects(&mut pending) {
                    Ok(msg) => {
                        if let Some(ref dir) = run_dir {
                            let _ = mark_stage(dir, ExtractStage::Done);
                        }
                        lines.push(sys(msg));
                    }
                    Err(e) => lines.push(err(e)),
                }
            } else {
                lines.push(sys("已丢弃段落效果候选，未写入全局技法库。"));
            }
            drain_queue(queue, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
        }
        UserInputPurpose::ExtractOverwrite {
            path,
            source_path,
            existing_title,
            kind,
            max_chunks,
            max_chapters,
            brief,
        } => {
            let label = resp.selected_label("overwrite").unwrap_or("");
            let skip = label.contains("跳过");
            let pause = label.contains("暂停");
            if resp.is_yes("overwrite") {
                lines.push(sys(format!(
                    "继续提取，完成后将覆盖「{existing_title}」（{source_path}·{}）。",
                    kind.label()
                )));
                start_craft_extract(
                    kind,
                    path,
                    max_chunks,
                    max_chapters,
                    brief,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
            } else if skip {
                lines.push(sys(format!(
                    "已跳过覆盖「{existing_title}」（{source_path}），继续 Goal。"
                )));
                if goal_active(params) {
                    mark_goal_extract_kind_done(params, kind);
                }
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            } else if pause {
                lines.push(sys(format!(
                    "已取消提取（未覆盖「{existing_title}」· {source_path}）。"
                )));
                pause_active_goal(params, lines, "用户在覆盖门闩暂停");
            } else {
                lines.push(sys(format!(
                    "已取消提取（未覆盖「{existing_title}」· {source_path}）。"
                )));
            }
        }
        UserInputPurpose::StyleAudit {
            pending,
            profile,
            audit,
            round,
            sample_title,
            sample_text,
            run_dir,
        } => {
            let label = resp.selected_label("style").unwrap_or("");
            let pause = label.contains("暂停") || label.contains("丢弃并暂停");
            if label.starts_with("接受") || resp.is_yes("style") {
                if let Some(ref dir) = run_dir {
                    let _ = mark_stage(dir, ExtractStage::Confirm);
                }
                let summary = craft_diff_summary(&pending);
                lines.push(sys("审计已通过，请确认是否写入技法库"));
                lines.push(sys(summary));
                let req = if goal_active(params) {
                    choice3_request(
                        "craft",
                        "技法",
                        "是否将候选技法写入技法库？",
                        "提交(推荐)",
                        "确认入库",
                        "丢弃候选",
                        "不写入技法库",
                        "暂停 Goal",
                        "丢弃候选并暂停编排",
                    )
                } else {
                    yes_no_request(
                        "craft",
                        "技法",
                        "是否将候选技法写入技法库？",
                        "提交",
                        "确认入库",
                        "取消",
                        "丢弃候选",
                    )
                };
                enter_or_llm_gate(
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                    req,
                    UserInputPurpose::CraftConfirm { pending, run_dir },
                );
            } else if label == "再改一版" {
                if round >= MAX_AUDIT_REVISE_ROUNDS {
                    lines.push(sys(format!(
                        "已达修订上限（{MAX_AUDIT_REVISE_ROUNDS} 轮）。可再选「接受」入库，或 Esc 丢弃。"
                    )));
                    enter_style_audit_card(
                        ui_mode,
                        lines,
                        params,
                        gen_tx,
                        follow_bottom,
                        pending,
                        profile,
                        audit,
                        round,
                        sample_title,
                        sample_text,
                        run_dir,
                    );
                } else {
                    spawn_style_revise(
                        params,
                        ui_mode,
                        lines,
                        gen_tx,
                        pending,
                        profile,
                        audit,
                        round + 1,
                        sample_title,
                        sample_text,
                        run_dir,
                    );
                }
            } else if pause {
                lines.push(sys("已丢弃文风提取与审计结果，未写入技法库。"));
                pause_active_goal(params, lines, "用户在审计门闩暂停");
            } else {
                lines.push(sys("已丢弃文风提取与审计结果，未写入技法库。"));
            }
        }
        UserInputPurpose::GoalPlanConfirm => {
            let label = resp.selected_label("goal_plan").unwrap_or("");
            if resp.is_yes("goal_plan") || label.contains("执行") {
                lines.push(sys("已确认计划，开始执行…"));
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            } else if label.contains("重新") {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.items.clear();
                    g.phase = GoalPhase::Planning;
                    g.last_gap.clear();
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                lines.push(sys("已清空计划，重新制定…"));
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            } else {
                params.session_meta.goal = None;
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                lines.push(sys("已取消并清除 Goal。"));
            }
        }
        UserInputPurpose::GoalVerifyContinue { gap, new_items } => {
            let label = resp.selected_label("goal_verify").unwrap_or("");
            if resp.is_yes("goal_verify") || label.contains("重计划") {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.verify_rounds = g.verify_rounds.saturating_add(1);
                    g.last_gap = gap;
                    if new_items.is_empty() {
                        g.items.clear();
                        g.phase = GoalPhase::Planning;
                        lines.push(sys("按缺口重新制定计划…"));
                    } else {
                        g.plan_version = g.plan_version.saturating_add(1);
                        g.items = new_items;
                        g.sync_body_limit_from_items();
                        g.phase = GoalPhase::Executing;
                        lines.push(sys(format!(
                            "已接受新计划 v{}",
                            g.plan_version
                        )));
                        lines.push(sys(g.format_checklist()));
                        if goal_active(params) {
                            sync_shared_goal_from_meta(params);
                            persist_goal(params);
                            enter_goal_plan_confirm(
                                ui_mode,
                                lines,
                                params,
                                gen_tx,
                                follow_bottom,
                            );
                            return;
                        }
                    }
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
            } else if label.contains("暂停") {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.verify_rounds = g.verify_rounds.saturating_add(1);
                    g.last_gap = gap;
                }
                pause_active_goal(params, lines, "用户在验收门闩暂停");
            } else {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.status = GoalStatus::Complete;
                    g.phase = GoalPhase::Complete;
                    g.verify_rounds = g.verify_rounds.saturating_add(1);
                    g.last_gap = gap;
                    lines.push(sys(format!(
                        "Goal 已结束：{}",
                        g.short_objective(48)
                    )));
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
            }
        }
        UserInputPurpose::DriveBeatsGate => {
            handle_drive_beats_gate(
                &resp,
                ui_mode,
                lines,
                params,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
        UserInputPurpose::DriveProseGate => {
            handle_drive_prose_gate(
                &resp,
                ui_mode,
                lines,
                params,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
        UserInputPurpose::DriveClarifyGate => {
            handle_drive_clarify_gate(
                &resp,
                ui_mode,
                lines,
                params,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
        UserInputPurpose::DriveRewriteConfirm => {
            handle_drive_rewrite_gate(
                &resp,
                ui_mode,
                lines,
                params,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
        UserInputPurpose::DriveGateRestartConfirm => {
            handle_drive_gate_restart_confirm(
                &resp,
                ui_mode,
                lines,
                params,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
    }
}

pub(crate) fn spawn_style_revise(
    params: &RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    pending: PendingCraftUpdate,
    profile: serde_json::Value,
    audit: StyleAuditReport,
    next_round: u32,
    sample_title: String,
    sample_text: String,
    run_dir: Option<PathBuf>,
) {
    let kind = pending.kind;
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let audit_llm = stage_llm_from_params(params, "extract_audit");
    let revise_llm = stage_llm_from_params(params, "extract_revise");
    let project_id = params.project_id.clone();
    let path = pending.source_path.clone();
    let craft_types = resolve_craft_types(&params.project_root);
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    lines.push(sys(format!(
        "审计 · 按评分修订并重审（第 {next_round}/{MAX_AUDIT_REVISE_ROUNDS} 轮）"
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    let style_ex = params.style_extractor.clone();
    let outline_ex = if matches!(kind, CraftExtractKind::WritingStyle) {
        None
    } else {
        Some(outline_extractor_for(params, kind))
    };
    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });
        let input = EvolutionInput {
            path: Some(path),
            project_id,
            craft_types,
            text_excerpt: None,
            model: chunk_llm.model.clone(),
            temperature: chunk_llm.temperature,
            extra_body: chunk_llm.extra_body.clone(),
            merge_llm: Some(merge_llm.clone()),
            audit_llm: Some(audit_llm.clone()),
            revise_llm: Some(revise_llm.clone()),
            chunk_tokens: None,
            overlap_tokens: None,
            prefer_chapter_boundary: Some(true),
            extract_unit: xujing_craft::ExtractUnitMode::Chapter,
            project_root: None,
            cancel: Some(cancel),
            progress: Some(prog_tx),
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        };
        let result = if let Some(ex) = outline_ex {
            ex.revise_and_reaudit(
                &input,
                profile,
                &audit,
                &sample_title,
                &sample_text,
                run_dir.as_deref(),
                next_round,
            )
            .await
        } else {
            style_ex
                .revise_and_reaudit(
                    &input,
                    profile,
                    &audit,
                    &sample_title,
                    &sample_text,
                    run_dir.as_deref(),
                    next_round,
                )
                .await
        }
        .map(|(profile, audit, pending)| {
            (
                pending,
                profile,
                audit,
                next_round,
                sample_title,
                sample_text,
                run_dir,
            )
        })
        .map_err(|e| e.to_string());
        drop(input);
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::StyleAuditRevised(result));
    });
}

pub(crate) fn begin_editor_synthesis(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if params.editor_fix_drafts.is_empty() {
        lines.push(sys("无草案可汇总，已结束派修。"));
        clear_editor_fix_state(params);
        return;
    }
    params.editor_fix_phase = EditorFixPhase::Synthesizing;
    params.status.agent_thread = "editor".into();
    params.session_force_main = false;
    persist_agent_thread(params);

    let mut task = String::from(
        "【编辑审定·汇总】下列是各 Agent 修改草案（尚未写库）。请你作为编辑：\n\
1. 输出【编辑汇总】…【编辑汇总结束】（消解冲突、给出推荐写入清单、标明可立即入库/须拍板项）。\n\
2. 凡阻塞拍板（互斥方案、未核实事实、红线裁决）必须调用 request_user_input（一次最多 8 题；推荐项 label 加「(推荐)」并放第一位）；禁止只在正文列 A/B。\n\
3. 若无阻塞项，或用户已通过卡片答完：输出【最终入库稿】…【最终入库稿结束】与【入库建议】通过|不通过 — <总理由>【入库建议结束】。\n\
禁止【本轮拟写入】。\n\n",
    );
    for (i, (item, draft)) in params.editor_fix_drafts.iter().enumerate() {
        task.push_str(&format!(
            "── 草案 {} · {} ──\n问题：{} — {}\n{}\n\n",
            i + 1,
            item.agent,
            item.issue,
            if item.evidence.is_empty() {
                "（见审定报告）"
            } else {
                item.evidence.as_str()
            },
            draft
        ));
    }
    lines.push(sys("草案已齐，editor 汇总中（可能弹出拍板卡片）…"));
    *follow_bottom = true;
    start_generation(
        task,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn begin_editor_commit_review(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    // 兼容旧入口：转为汇总轮
    begin_editor_synthesis(params, ui_mode, lines, turn, tools, gen_tx, follow_bottom);
}

pub(crate) fn begin_editor_unified_write(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if params.editor_fix_drafts.is_empty() {
        if !params.editor_fix_routes.is_empty() {
            // 草案被清过时，用路由合成占位，仍可统一写库
            params.editor_fix_drafts = params
                .editor_fix_routes
                .iter()
                .map(|r| {
                    let body = format!(
                        "（占位草案）请按审定问题最小修改并输出拟写入。\n问题：{}\n证据：{}",
                        r.issue,
                        if r.evidence.is_empty() {
                            "（见审定报告与对话上文）"
                        } else {
                            r.evidence.as_str()
                        }
                    );
                    (r.clone(), body)
                })
                .collect();
            lines.push(sys(
                "草案缓存为空，已用修复路由生成占位说明；请按对话上文完整输出拟写入。",
            ));
        } else {
            lines.push(sys("无草案且无路由可写库，已结束。请重新 /editor audit 派修。"));
            clear_editor_fix_state(params);
            return;
        }
    }
    params.editor_fix_phase = EditorFixPhase::Writing;
    params.editor_fix_queue.clear();
    params.status.agent_thread = "editor".into();
    params.session_force_main = false;
    persist_agent_thread(params);

    let mut task = String::from(
        "【编辑审定·统一写库】下列草案已通过入库建议。请**一次**输出全部需要的【本轮拟写入】块\
（可多块；每块建议加 domain: character|outline|body|worldbuild|maintain|shuangdian）。\n\
**硬格式**：每条目必须以 `entity:` 起头（多条目同块则多次 entity:）；缺省 `action: upsert`（delete/merge 须显式）。\
示例：`entity: lore_entry` + `action: upsert` + entry_type/title/content 等 schema 字段。\
**禁止**无 entity 的散文/「修订某某」Markdown 当写库体；勿只复述草案；勿扩大范围；勿自称已入库。\n\n",
    );
    for (i, (item, draft)) in params.editor_fix_drafts.iter().enumerate() {
        task.push_str(&format!(
            "── 草案 {} · 原路由 {} ──\n问题：{} — {}\n{}\n\n",
            i + 1,
            item.agent,
            item.issue,
            if item.evidence.is_empty() {
                "（见审定报告）"
            } else {
                item.evidence.as_str()
            },
            draft
        ));
    }
    lines.push(sys("editor 统一写库：请输出拟写入块…"));
    *follow_bottom = true;
    start_generation(
        task,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn begin_next_editor_fix(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(item) = params.editor_fix_queue.front().cloned() else {
        if params.editor_fix_phase == EditorFixPhase::Drafting {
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
            lines.push(sys("修复路由已全部处理完毕。"));
            clear_editor_fix_state(params);
        }
        return;
    };
    params.status.agent_thread = item.agent.clone();
    params.session_force_main = false;
    if item.agent == "body" {
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            let _ = repo.ensure_writing_state(&params.project_id);
        }
    }
    if item.agent == "outline" || item.agent == "shuangdian" {
        refresh_outline_status(params);
    }
    persist_agent_thread(params);

    let evidence = if item.evidence.is_empty() {
        "（见审定报告）"
    } else {
        item.evidence.as_str()
    };

    let task = format!(
        "【编辑审定派修·草案】请只处理下列问题；本轮禁止【本轮拟写入】与任何写库自称；\
请输出【修改草案】…【修改草案结束】（说明改什么、依据、预期效果）；勿扩大范围。\n- {} — {}\n",
        item.issue, evidence
    );
    lines.push(sys(format!(
        "草案 → {}：{}（不写库，收齐后 editor 复审）",
        item.agent, item.issue
    )));
    *follow_bottom = true;
    start_generation(
        task,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn last_assistant_body_excerpt(events: &[TranscriptEvent]) -> String {
    for ev in events.iter().rev() {
        if !matches!(ev.kind, TranscriptKind::AssistantNarrative) {
            continue;
        }
        let t = &ev.text;
        if let Some(start) = t.find("【正文】") {
            let rest = &t[start + "【正文】".len()..];
            if let Some(end) = rest.find("【正文结束】") {
                let body = rest[..end].trim();
                if body.chars().count() >= 40 {
                    return body.to_string();
                }
            }
        }
        if t.chars().count() >= 200 && !t.contains("【审计】") {
            return t.clone();
        }
    }
    String::new()
}

/// /write audit：与 body_audit 同规则推断章号（有草稿跟指针，无草稿重审已写章）。
pub(crate) fn resolve_write_audit_chapter_no(params: &RunParams, chapter_text: &str) -> Option<i64> {
    let conn = params.conn.lock().ok()?;
    let repo = ProjectRepo::new(&conn);
    resolve_body_audit_chapter_no(&repo, &params.project_id, None, chapter_text).ok()
}

