//! Goal 编排子模块。
use super::*;

pub(crate) fn build_domain_snapshot(params: &RunParams) -> DomainSnapshot {
    let mut snap = DomainSnapshot {
        worldbuild_status: params.status.worldbuild_status.clone(),
        outline_status: params.status.outline_status.clone(),
        outline_required_complete: false,
        worldbuild_audit_done: params.goal_worldbuild_audit_done,
        worldbuild_audit_red: params.goal_worldbuild_audit_red,
        worldbuild_audit_green: params.goal_worldbuild_audit_green,
        outline_audit_done: params.goal_outline_audit_done,
        outline_audit_red: params.goal_outline_audit_red,
        outline_audit_green: params.goal_outline_audit_green,
        current_chapter_no: 0,
        max_outline_chapter_no: 0,
        current_chapter_has_body: false,
        chapters_with_body: Vec::new(),
        body_audited_chapters: params.goal_body_audited_chapters.clone(),
        body_audit_lights: params.goal_body_audit_lights.clone(),
        body_audit_done: params.goal_body_audit_done,
        body_audit_red: params.goal_body_audit_red,
        body_audit_green: params.goal_body_audit_green,
        crafts_present: false,
        style_anchor_missing: false,
        maintain_audit_done: params.goal_maintain_audit_done,
        editor_audit_done: params.goal_editor_audit_done,
        max_plan_items: params.goal_max_plan_items,
        max_verify_rounds: params.goal_max_verify_rounds,
        nudge_completed_item_ids: params.goal_nudge_completed_item_ids.clone(),
        committed_item_ids: params.goal_committed_item_ids.clone(),
        force_reexec_item_ids: params.goal_force_reexec_item_ids.clone(),
        max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
        audit_fix_rounds: params.goal_audit_fix_rounds.clone(),
        max_audit_fix_rounds: params.goal_max_audit_fix_rounds,
        audit_fix_stalled: params.goal_audit_fix_stalled,
        audit_mode: params
            .session_meta
            .goal
            .as_ref()
            .and_then(|g| g.audit_mode.as_deref())
            .map(str::to_string)
            .unwrap_or_else(|| {
                infer_audit_mode(
                    params
                        .session_meta
                        .goal
                        .as_ref()
                        .map(|g| g.objective.as_str())
                        .unwrap_or(""),
                )
            }),
    };
    let Ok(conn) = params.conn.lock() else {
        return snap;
    };
    let repo = ProjectRepo::new(&conn);
    if let Ok(Some(wb)) = repo.get_worldbuild_state(&params.project_id) {
        snap.worldbuild_status = wb.status;
    }
    if let Ok(Some(ol)) = repo.get_outline_state(&params.project_id) {
        snap.outline_status = ol.status.clone();
        let (checklist, _) = xujing_db::load_outline_checklist(&params.project_root);
        if let Ok(prog) = xujing_db::evaluate_outline_checklist(&repo, &params.project_id, &checklist)
        {
            snap.outline_required_complete = prog.required_complete(&checklist);
            // Goal 目标卷数：须达到 max(checklist, target)
            if let Some(target) = params
                .session_meta
                .goal
                .as_ref()
                .and_then(|g| g.outline_volumes_target)
            {
                if let Some(doc_id) = ol.active_doc_id.as_deref() {
                    let vc = repo.count_outline_volumes(doc_id).unwrap_or(0) as i64;
                    if vc < target {
                        snap.outline_required_complete = false;
                    }
                } else if target > 0 {
                    snap.outline_required_complete = false;
                }
            }
        }
        if let Some(doc_id) = ol.active_doc_id.as_deref() {
            if let Ok(chs) = repo.list_outline_chapters(doc_id) {
                snap.max_outline_chapter_no =
                    chs.iter().map(|c| c.chapter_no).max().unwrap_or(0);
            }
        }
    }
    if let Ok(st) = repo.ensure_writing_state(&params.project_id) {
        snap.current_chapter_no = st.current_chapter_no;
        if let Some(doc_id) = st.active_doc_id.as_deref() {
            let max_scan = snap
                .max_outline_chapter_no
                .max(st.current_chapter_no)
                .max(1)
                + 5;
            for no in 1..=max_scan {
                if let Ok(Some(ch)) = repo.get_chapter_by_no(&params.project_id, doc_id, no) {
                    if !ch.body.trim().is_empty() {
                        snap.chapters_with_body.push(no);
                    }
                }
            }
            if let Ok(Some(ch)) =
                repo.get_chapter_by_no(&params.project_id, doc_id, st.current_chapter_no)
            {
                snap.current_chapter_has_body = !ch.body.trim().is_empty();
            }
        }
    }
    if let Some(source) = params
        .session_meta
        .goal
        .as_ref()
        .and_then(|g| g.extract_source.as_deref())
    {
        snap.crafts_present = crafts_present_for_source(&repo, &params.project_id, source);
    } else {
        snap.crafts_present = true;
    }
    // 从零开书文风锚就绪检查：style_reference.txt / 库内文风卡 / 题材种子 三者皆无 → 缺锚。
    snap.style_anchor_missing =
        style_anchor_missing(&repo, &params.project_id, &params.project_root);
    snap
}

/// 从零开书是否缺少具体文风锚（style_reference.txt 非空 OR 文风卡实质 OR 题材种子命中）。
pub(crate) fn style_anchor_missing(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    project_root: &std::path::Path,
) -> bool {
    if xujing_templates::load_style_reference(Some(project_root)).present {
        return false;
    }
    if let Ok(Some(row)) = repo.latest_craft_row(CraftExtractKind::WritingStyle, project_id) {
        let brief = xujing_db::craft_brief(&row.prompt_block, &row.one_liner);
        if !brief.trim().is_empty() || xujing_db::profile_json_substantial(&row.profile_json) {
            return false;
        }
    }
    if let Ok(lore) = repo.list_lore_entries(project_id, None, 200) {
        if let Some(premise) = lore.iter().find(|e| e.entry_type == "premise") {
            let text = format!("{} {}", premise.title, premise.content);
            if xujing_templates::style_seed_from_premise(Some(project_root), &text).is_some() {
                return false;
            }
        }
    }
    true
}

pub(crate) fn snapshot_summary_text(params: &RunParams) -> String {
    let snap = build_domain_snapshot(params);
    // 当前活动项 capability（写库门闩/裁判用；无则空）。
    let current_item_cap = params
        .session_meta
        .goal
        .as_ref()
        .and_then(|g| {
            params
                .goal_active_item_id
                .as_ref()
                .and_then(|id| g.items.iter().find(|i| i.id == *id))
        })
        .map(|i| i.capability.as_str())
        .unwrap_or("");
    format!(
        "worldbuild={} worldbuild_audit_done={} worldbuild_audit_red={} worldbuild_audit_green={} \
outline={} outline_required_complete={} outline_audit_done={} outline_audit_red={} \
outline_audit_green={} current_chapter={} has_body={} chapters_with_body={:?} body_audited={:?} \
body_audit_red={} body_audit_green={} max_outline_chapter={} crafts_present={} \
max_audit_fix_rounds={} audit_fix_rounds={:?} audit_fix_active={} current_item_cap={}",
        snap.worldbuild_status,
        snap.worldbuild_audit_done,
        snap.worldbuild_audit_red,
        snap.worldbuild_audit_green,
        snap.outline_status,
        snap.outline_required_complete,
        snap.outline_audit_done,
        snap.outline_audit_red,
        snap.outline_audit_green,
        snap.current_chapter_no,
        snap.current_chapter_has_body,
        snap.chapters_with_body,
        snap.body_audited_chapters,
        snap.body_audit_red,
        snap.body_audit_green,
        snap.max_outline_chapter_no,
        snap.crafts_present,
        snap.max_audit_fix_rounds,
        snap.audit_fix_rounds,
        params.goal_audit_fix_active.is_some(),
        current_item_cap
    )
}

/// 逆向卷纲蓝本 `volumes` 数组长度。
pub(crate) fn reverse_volumes_count(repo: &ProjectRepo<'_>, project_id: &str) -> Result<Option<i64>, String> {
    let Some(row) = repo
        .latest_reverse_payload(project_id, "outline_volume_chapter")
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let v: serde_json::Value =
        serde_json::from_str(&row.payload_json).map_err(|e| e.to_string())?;
    let n = v
        .get("volumes")
        .and_then(|x| x.as_array())
        .map(|a| a.len() as i64)
        .unwrap_or(0);
    if n > 0 {
        Ok(Some(n))
    } else {
        Ok(None)
    }
}

pub(crate) fn crafts_present_for_source(repo: &ProjectRepo<'_>, project_id: &str, source: &str) -> bool {
    let kinds = [
        CraftExtractKind::WritingStyle,
        CraftExtractKind::OutlineMaster,
        CraftExtractKind::OutlineVolumeChapter,
        CraftExtractKind::OutlineBeats,
        CraftExtractKind::Character,
        CraftExtractKind::Shuangdian,
    ];
    for kind in kinds {
        match repo.find_craft_by_source(kind, project_id, source) {
            Ok(Some(_)) => {}
            _ => return false,
        }
    }
    true
}

/// 从「真实工具名 / 叙事复述文本」解析审计域 kind。
/// 工具摘要：按工具名分域，杜绝跨域污染（三类审计模板共用【审计】起止标记，
/// 裸文本启发式会把别的域审计报告误当本域旗标——建设定红灯污染大纲红灯的根因）。
/// 叙事复述（tool=None）：只认明确域标记；**删除裸【审计】、【审计】+章、世界观+【审计】的跨域兜底**。
pub(crate) fn audit_kind_from_tool_and_text(
    tool: Option<&str>,
    text: &str,
) -> Option<&'static str> {
    match tool {
        Some("worldbuild_audit") => return Some("worldbuild_audit"),
        Some("outline_audit") => return Some("outline_audit"),
        Some("body_audit") => return Some("body_audit"),
        Some(_) => return None,
        None => {}
    }
    if text.contains("worldbuild_audit")
        || text.contains("建设定审计")
        || text.contains("设定一致性审计")
    {
        return Some("worldbuild_audit");
    }
    if text.contains("outline_audit") || text.contains("大纲审计") || text.contains("【大纲审计】")
    {
        return Some("outline_audit");
    }
    if text.contains("body_audit") || text.contains("正文审计") || text.contains("【正文审计】")
    {
        return Some("body_audit");
    }
    None
}

pub(crate) fn note_goal_audits_from_text(
    params: &mut RunParams,
    text: &str,
    tool: Option<&str>,
) {
    // 必须能解析出总评灯色才打勾；禁止仅因出现 outline_audit 字样就 done=true
    if audit_report_light(text).is_none() {
        return;
    }
    let Some(kind) = audit_kind_from_tool_and_text(tool, text) else {
        return;
    };
    let ch = if kind == "body_audit" {
        parse_chapter_no_from_text(text)
            .or_else(|| build_domain_snapshot(params).latest_chapter_with_body())
    } else {
        None
    };
    apply_audit_flags_from_report(params, kind, text, ch);
}

/// 从「跳过失败 <entity>/<action>: …」/「跳过过短 …」提示中提取 entity 前缀。
pub(crate) fn skip_hint_entity(hint: &str) -> Option<&str> {
    for marker in ["跳过失败 ", "跳过过短 ", "跳过未知动作 "] {
        if let Some(idx) = hint.find(marker) {
            let rest = &hint[idx + marker.len()..];
            let entity = rest
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            if !entity.is_empty() {
                return Some(entity);
            }
        }
    }
    None
}

/// skip 提示按域定向：大纲实体只进 Outline/OutlineFreeze，正文/状态实体只进 Body/Drive，
/// 其余（无法解析、卷纲等）保留给所有域。
pub(crate) fn skip_hint_matches_domain(hint: &str, domain: NudgeDomain) -> bool {
    let Some(entity) = skip_hint_entity(hint) else {
        return true;
    };
    let is_outline = entity.starts_with("outline_");
    let is_body_state = matches!(
        entity,
        "chapter_body"
            | "character_state"
            | "item_state"
            | "faction_state"
            | "relationship"
            | "event"
            | "item"
            | "scene"
            | "world_delta"
            | "shuangdian"
            | "writing_state"
    );
    match domain {
        NudgeDomain::Outline | NudgeDomain::OutlineFreeze => !is_body_state,
        NudgeDomain::Body | NudgeDomain::Drive => !is_outline,
        NudgeDomain::Worldbuild => !is_outline && !is_body_state,
        NudgeDomain::Maintain => true,
    }
}

pub(crate) fn start_goal_nudge_turn(
    text: String,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    domain: NudgeDomain,
) {
    *follow_bottom = true;
    *turn += 1;
    let t = *turn;
    let mut text = text;
    if !params.goal_last_commit_skip_hints.is_empty() {
        let hints: Vec<&str> = params
            .goal_last_commit_skip_hints
            .iter()
            .filter(|h| skip_hint_matches_domain(h, domain))
            .map(|s| s.as_str())
            .collect();
        if !hints.is_empty() {
            let joined = hints.join("\n· ");
            text.push_str(&format!(
                "\n\n【上轮写库未完全入库】下列变更被跳过，须补足字段（非空则各 ≥15 非空白字）后重新输出【本轮拟写入】：\n· {joined}"
            ));
        }
        params.goal_last_commit_skip_hints.clear();
    }
    if let Some(hint) = params.goal_delivery_fail_hint.take() {
        text.push_str(&format!("\n\n【上轮交付失败 · 须改正】{hint}"));
    }
    if let Some(hints) = params.goal_last_audit_yellow_hints.take() {
        text.push_str(&format!(
            "\n\n【上轮审计黄灯 · 改向建议（下笔时吸收，一次）】\n{hints}"
        ));
    }
    lines.push(sys(format!("Goal · {}", text.lines().next().unwrap_or("续跑"))));
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(t, TranscriptKind::GoalNudge, text.clone()),
    );
    lines.push(sys("组装中…"));

    // 派发轮：域 Agent 不带会话历史与总 Goal 上下文，仅本条任务指令 + 世界库组装。
    // GoalNudge 仍写入 transcript 供 UI/resume 可见。
    let chat_history = Vec::new();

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
                |_call| async {
                    xujing_agent::CollabToolResult {
                        summary: "协作编排未注入（请用 main 线程 spawn）".into(),
                    }
                },
                true,
                allow_ref,
                sampling_ref,
            )
            .await;
        UiProgressBridge::global().clear();
        let _ = prog_forward.abort();
        let _ = tx.send(GenMsg::Done(result));
    });
}
pub(crate) fn mark_goal_extract_kind_done(params: &mut RunParams, kind: CraftExtractKind) {
    let name = kind.as_str();
    if let Some(g) = params.session_meta.goal.as_mut() {
        if g.extract_queue.first().map(|s| s.as_str()) == Some(name) {
            g.extract_queue.remove(0);
        } else {
            g.extract_queue.retain(|k| k != name);
        }
        if !g.extract_completed.iter().any(|k| k == name) {
            g.extract_completed.push(name.to_string());
        }
    }
    sync_shared_goal_from_meta(params);
    persist_goal(params);
}

pub(crate) fn mark_goal_reverse_kind_done(params: &mut RunParams, kind: ReverseKind) {
    let name = kind.as_str();
    if let Some(g) = params.session_meta.goal.as_mut() {
        if g.reverse_queue.first().map(|s| s.as_str()) == Some(name) {
            g.reverse_queue.remove(0);
        } else {
            g.reverse_queue.retain(|k| k != name);
        }
        if !g.reverse_completed.iter().any(|k| k == name) {
            g.reverse_completed.push(name.to_string());
        }
        if g.reverse_queue.is_empty() {
            g.reverse_done = true;
            g.skip_generative_outline = true;
        }
    }
    sync_shared_goal_from_meta(params);
    persist_goal(params);
}

pub(crate) fn resolve_goal_source_path(params: &RunParams, source: &str) -> Result<std::path::PathBuf, String> {
    let direct = params.project_root.join(source);
    if direct.is_file() {
        return Ok(direct);
    }
    let extractor_root = extractor_root_of(params)?;
    resolve_extract_target(&extractor_root, source)
}

/// 逻辑不可能态自愈：审计旗标 `done=true` 但对应产物不存在 → 清除旗标，
/// 让规划层重新 ForceAudit。防跨域污染残留的假红灯卡死写库门闩
/// （如建设定红灯报告被误写为 outline 审计红灯，而库里根本没有大纲章节）。
/// 返回是否发生了自愈。
pub(crate) fn heal_impossible_audit_flags(params: &mut RunParams) -> bool {
    let snap = build_domain_snapshot(params);
    let mut changed = false;
    // outline：审计已打 done 但库中没有任何大纲章节，必然不可能（大纲审计至少需有章节）。
    if params.goal_outline_audit_done && snap.max_outline_chapter_no == 0 {
        params.goal_outline_audit_done = false;
        params.goal_outline_audit_red = false;
        params.goal_outline_audit_green = false;
        params.goal_audit_memos.outline_excerpt.clear();
        params.goal_audit_memos.outline_report.clear();
        changed = true;
    }
    // body：全局已审旗标置位但没有任何章被记录过审计，同样不可能。
    if params.goal_body_audit_done && params.goal_body_audited_chapters.is_empty() {
        params.goal_body_audit_done = false;
        params.goal_body_audit_red = false;
        params.goal_body_audit_green = false;
        changed = true;
    }
    if changed {
        persist_goal(params);
    }
    changed
}

/// Goal 空闲续跑：仅在 UiMode::Idle 且 Goal Active 时推进。
///
/// 使用迭代循环而非递归：`MarkItemDone`/`MarkCraftsReady` 分支会 `continue`
/// 直接重新求值下一步，避免恢复已完成 Goal 时连续递归导致的栈溢出风险。
pub(crate) fn maybe_continue_goal(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    loop {
        if !matches!(ui_mode, UiMode::Idle) {
            return;
        }
        // nudge 回合结束后记入 ready 门闩（修订模式依赖）；交付失败时跳过
        if params.goal_suppress_nudge_done {
            params.goal_suppress_nudge_done = false;
            // 保留 active_item_id，供 force_reexec 识别；派发时会重设
        } else {
            note_goal_nudge_item_done(params);
        }
        sync_meta_from_shared_goal(params);
        if !goal_active(params) {
            return;
        }
        let Some(goal) = params.session_meta.goal.clone() else {
            return;
        };

        refresh_worldbuild_status(params);
        refresh_outline_status(params);
        if heal_impossible_audit_flags(params) {
            lines.push(sys(
                "Goal · 检测到不可能的大纲/正文审计旗标（对应产物不存在），已清除污染旗标，重新审计。",
            ));
        }
        let snap = build_domain_snapshot(params);
        let step = GoalRuntime::next(&goal, &snap);
        match step {
            PlanStep::Stop => return,
            PlanStep::Halt { reason } => {
                pause_active_goal(params, lines, &reason);
                return;
            }
            PlanStep::RunGoalPlan => {
                start_goal_llm_turn(GoalLlmKind::Plan, ui_mode, lines, params, gen_tx, follow_bottom);
                return;
            }
            PlanStep::RunGoalVerify => {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.phase = GoalPhase::Verifying;
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                start_goal_llm_turn(
                    GoalLlmKind::Verify,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
                return;
            }
            PlanStep::MarkItemDone { id, evidence } => {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.mark_item_done(&id, &evidence);
                    g.phase = GoalPhase::Executing;
                    lines.push(sys(format!("Goal · 打勾 [{id}] {evidence}")));
                    lines.push(sys(g.format_checklist()));
                }
                clear_goal_force_reexec(params, &id);
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                continue;
            }
            PlanStep::JudgeItem { id } => {
                start_goal_llm_turn(
                    GoalLlmKind::ItemDone { item_id: id },
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
                return;
            }
            PlanStep::SwitchAndNudge {
                thread,
                domain,
                item_id,
                audit_fix,
                mode,
            } => {
                clear_goal_force_reexec(params, &item_id);
                let plan_item = goal.items.iter().find(|i| i.id == item_id).cloned();
                params.goal_active_item_id = Some(item_id.clone());
                if audit_fix {
                    params.goal_audit_fix_active = Some(item_id.clone());
                } else {
                    params.goal_audit_fix_active = None;
                }
                if params.status.agent_thread != thread {
                    params.status.agent_thread = thread.clone();
                    params.session_force_main = false;
                    persist_agent_thread(params);
                    lines.push(sys(format!("Goal · 进入 {thread}")));
                }
                let chapter = if matches!(domain, NudgeDomain::Body) {
                    Some(snap.current_chapter_no.max(1))
                } else {
                    None
                };
                let nudge = if audit_fix {
                    lines.push(sys("Goal · 审计红灯，自动派修补写库…"));
                    let current_body = chapter.and_then(|no| load_chapter_body_text(params, no));
                    let audit_cap = plan_item
                        .as_ref()
                        .map(|i| i.capability.as_str())
                        .unwrap_or("");
                    render_audit_fix_nudge(
                        &params.project_root,
                        &goal,
                        domain,
                        chapter,
                        plan_item.as_ref(),
                        params.goal_audit_memos.excerpt_for(audit_cap),
                        &mode,
                        current_body.as_deref(),
                    )
                } else {
                    render_domain_nudge(
                        &params.project_root,
                        &goal,
                        domain,
                        chapter,
                        plan_item.as_ref(),
                    )
                };
                start_goal_nudge_turn(
                    nudge,
                    ui_mode,
                    lines,
                    turn,
                    params,
                    tools,
                    gen_tx,
                    follow_bottom,
                    domain,
                );
                return;
            }
            PlanStep::ForceAudit {
                tool_name,
                thread,
                item_id,
                chapter_no,
                mode,
            } => {
                clear_goal_force_reexec(params, &item_id);
                params.goal_active_item_id = Some(item_id.clone());
                if params.status.agent_thread != thread {
                    params.status.agent_thread = thread;
                    params.session_force_main = false;
                    persist_agent_thread(params);
                }
                let plan_item = goal.items.iter().find(|i| i.id == item_id);
                let focus = plan_item
                    .map(goal_item_audit_focus)
                    .filter(|s| !s.is_empty());
                let explicit_chapter = chapter_no.filter(|n| *n > 0);
                lines.push(sys(format!(
                    "Goal · 强制执行 {tool_name}{}{}",
                    explicit_chapter
                        .map(|n| format!(" 第{n}章"))
                        .unwrap_or_default(),
                    focus
                        .as_ref()
                        .map(|f| format!(" · 聚焦：{}", truncate_user_preview(f)))
                        .unwrap_or_default()
                )));
                let mut args = serde_json::json!({});
                let audit_mode = if mode == "minimal" { "minimal" } else { "strict" };
                if tool_name == "body_audit" {
                    // Goal 已钉死章号：只读库内该章，勿注入会话里可能属于他章的草稿。
                    let (chapter_no, chapter_text) = if let Some(n) = explicit_chapter {
                        (Some(n), String::new())
                    } else {
                        let chapter_text = last_assistant_body_excerpt(&params.history_events);
                        let chapter_no = resolve_write_audit_chapter_no(params, &chapter_text)
                            .or_else(|| build_domain_snapshot(params).latest_chapter_with_body());
                        (chapter_no, chapter_text)
                    };
                    let mut map = serde_json::Map::new();
                    if !chapter_text.is_empty() {
                        map.insert(
                            "chapter_text".into(),
                            serde_json::Value::String(chapter_text),
                        );
                    }
                    if let Some(n) = chapter_no {
                        map.insert("chapter_no".into(), serde_json::json!(n));
                    }
                    if let Some(f) = focus.clone() {
                        map.insert("focus".into(), serde_json::Value::String(f));
                    }
                    map.insert("mode".into(), serde_json::json!(audit_mode));
                    args = serde_json::Value::Object(map);
                } else if let Some(f) = focus {
                    let key = if tool_name == "outline_audit" {
                        "scope_note"
                    } else {
                        "focus"
                    };
                    args = serde_json::json!({ key: f, "mode": audit_mode });
                } else {
                    args = serde_json::json!({ "mode": audit_mode });
                }
                start_slash_audit(
                    &tool_name,
                    args,
                    ui_mode,
                    lines,
                    tools,
                    gen_tx,
                    follow_bottom,
                );
                return;
            }
            PlanStep::SetChapterAndNudge {
                chapter_no,
                item_id,
                audit_fix,
                mode,
            } => {
                clear_goal_force_reexec(params, &item_id);
                if !audit_fix {
                    params.goal_body_audit_done = false;
                    params.goal_body_audit_red = false;
                }
                let plan_item = goal.items.iter().find(|i| i.id == item_id).cloned();
                match set_writing_chapter(params, chapter_no) {
                    Ok(msg) => {
                        params.goal_active_item_id = Some(item_id.clone());
                        if audit_fix {
                            params.goal_audit_fix_active = Some(item_id.clone());
                        } else {
                            params.goal_audit_fix_active = None;
                        }
                        params.status.agent_thread = "body".into();
                        params.session_force_main = false;
                        persist_agent_thread(params);
                        lines.push(sys(format!("Goal · {msg}")));
                        let nudge = if audit_fix {
                            lines.push(sys("Goal · 正文审计红灯，自动派修补写库…"));
                            let current_body = load_chapter_body_text(params, chapter_no);
                            render_audit_fix_nudge(
                                &params.project_root,
                                &goal,
                                NudgeDomain::Body,
                                Some(chapter_no),
                                plan_item.as_ref(),
                                params.goal_audit_memos.excerpt_for("body"),
                                &mode,
                                current_body.as_deref(),
                            )
                        } else {
                            render_domain_nudge(
                                &params.project_root,
                                &goal,
                                NudgeDomain::Body,
                                Some(chapter_no),
                                plan_item.as_ref(),
                            )
                        };
                        start_goal_nudge_turn(
                            nudge,
                            ui_mode,
                            lines,
                            turn,
                            params,
                            tools,
                            gen_tx,
                            follow_bottom,
                            NudgeDomain::Body,
                        );
                    }
                    Err(e) => lines.push(err(format!("Goal 设章失败：{e}"))),
                }
                return;
            }
            PlanStep::SetChapterAndDriveNudge {
                chapter_no,
                item_id,
            } => {
                clear_goal_force_reexec(params, &item_id);
                let plan_item = goal.items.iter().find(|i| i.id == item_id).cloned();
                let brief = plan_item
                    .as_ref()
                    .and_then(|i| i.brief.clone())
                    .unwrap_or_else(|| {
                        plan_item
                            .as_ref()
                            .map(|i| i.title.clone())
                            .unwrap_or_else(|| format!("写第{chapter_no}章"))
                    });
                match begin_drive_chapter(
                    params,
                    chapter_no,
                    &brief,
                    Some(item_id.clone()),
                    ui_mode,
                    lines,
                    turn,
                    tools,
                    gen_tx,
                    follow_bottom,
                ) {
                    Ok(crate::tui::BeginDriveChapterResult::Started) => {
                        params.goal_active_item_id = Some(item_id);
                        lines.push(sys(format!(
            "Goal · Drive 闭环第{chapter_no}章（效果确认→细纲→正文→采纳）"
                        )));
                    }
                    Ok(crate::tui::BeginDriveChapterResult::RemountedGate { prose_gate }) => {
                        params.goal_active_item_id = Some(item_id);
                        let gate = if prose_gate { "正文" } else { "细纲" };
                        lines.push(sys(format!(
                            "Goal · Drive 第{chapter_no}章已恢复{gate}门闩"
                        )));
                    }
                    Ok(crate::tui::BeginDriveChapterResult::WaitingConfirm) => {
                        params.goal_active_item_id = Some(item_id);
                    }
                    Err(e) => lines.push(err(format!("Goal Drive 设章失败：{e}"))),
                }
                return;
            }
            PlanStep::RunExtract {
                kind,
                source,
                item_id,
                max_chapters,
                brief,
            } => {
                clear_goal_force_reexec(params, &item_id);
                let Some(extract_kind) = CraftExtractKind::parse(&kind) else {
                    lines.push(err(format!("Goal · 未知提取 kind：{kind}")));
                    return;
                };
                let path = match resolve_goal_source_path(params, &source) {
                    Ok(p) => p,
                    Err(e) => {
                        lines.push(err(format!("Goal · 找不到参考小说：{e}")));
                        return;
                    }
                };
                lines.push(sys(format!(
                    "Goal · 提取 {} · {}",
                    extract_kind.label(),
                    source
                )));
                start_craft_extract(
                    extract_kind,
                    path,
                    None,
                    max_chapters.map(ExtractSlice::first),
                    brief,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
                return;
            }
            PlanStep::RunReverse {
                kind,
                source,
                item_id,
                max_chapters,
                brief,
            } => {
                clear_goal_force_reexec(params, &item_id);
                let Some(reverse_kind) = ReverseKind::parse(&kind) else {
                    lines.push(err(format!("Goal · 未知逆向 kind：{kind}")));
                    return;
                };
                let path = match resolve_goal_source_path(params, &source) {
                    Ok(p) => p,
                    Err(e) => {
                        lines.push(err(format!("Goal · 找不到参考小说：{e}")));
                        return;
                    }
                };
                lines.push(sys(format!(
                    "Goal · 逆向 {} · {}",
                    reverse_kind.label(),
                    source
                )));
                start_world_reverse_extract(
                    reverse_kind,
                    path,
                    None,
                    max_chapters.map(ExtractSlice::first),
                    brief,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
                return;
            }
            PlanStep::MarkCraftsReady => {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.crafts_ready = true;
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                lines.push(sys("Goal · 技法已齐，按仿写目标继续"));
                continue;
            }
        }
    }
}
