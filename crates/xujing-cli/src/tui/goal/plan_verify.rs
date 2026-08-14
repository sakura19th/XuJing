//! Goal 编排子模块。
use super::*;

pub(crate) fn start_goal_llm_turn(
    kind: GoalLlmKind,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(goal) = params.session_meta.goal.as_ref() else {
        return;
    };
    let summary = snapshot_summary_text(params);
    let max_items = params.goal_max_plan_items;
    let prompt = match &kind {
        GoalLlmKind::Plan => {
            lines.push(sys("Goal · 制定计划…"));
            render_goal_plan_prompt(&params.project_root, goal, &summary, max_items)
        }
        GoalLlmKind::Verify => {
            lines.push(sys("Goal · 主模型验收…"));
            render_goal_verify_prompt(&params.project_root, goal, &summary, max_items)
        }
        GoalLlmKind::ItemDone { item_id } => {
            let Some(item) = goal.items.iter().find(|i| i.id == *item_id) else {
                lines.push(err(format!("Goal · 找不到计划项 {item_id}")));
                return;
            };
            lines.push(sys(format!(
                "Goal · 判断计划项是否完成 [{}] {}…",
                item.id, item.title
            )));
            render_goal_item_done_prompt(
                &params.project_root,
                goal,
                item,
                &summary,
                params.goal_audit_memos.excerpt_for(&item.capability),
                &params.goal_last_commit_evidence,
                MAX_ITEM_JUDGE_ROUNDS,
                &audit_light_for_item(params, item),
                audit_fix_rounds_of(params, &item.id),
                params.goal_max_audit_fix_rounds.max(1),
                params.goal_auto_accept_audit_exhaust,
            )
        }
    };
    *follow_bottom = true;
    let cancel = Arc::new(AtomicBool::new(false));
    let label = match &kind {
        GoalLlmKind::Plan => "goal_plan",
        GoalLlmKind::Verify => "goal_verify",
        GoalLlmKind::ItemDone { .. } => "goal_item_done",
    };
    *ui_mode = UiMode::Auditing {
        tool: label.into(),
        cancel: cancel.clone(),
        tick: 0,
    };
    let provider = params
        .thread_providers
        .get("goal")
        .cloned()
        .unwrap_or_else(|| params.provider.clone());
    let goal_profile_name = params
        .llm_routing
        .get("goal")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(params.active_profile.as_str());
    let (model, temperature, extra_body) = params
        .llm_profiles
        .get(goal_profile_name)
        .map(|p| {
            (
                p.model.clone(),
                p.temperature,
                p.extra_body_json(),
            )
        })
        .unwrap_or_else(|| (params.status.model.clone(), None, None));
    let tx = gen_tx.clone();
    let kind_spawn = kind.clone();
    tokio::spawn(async move {
        if cancel.load(Ordering::SeqCst) {
            let _ = tx.send(GenMsg::GoalLlmDone {
                kind: kind_spawn,
                result: Err("已取消".into()),
            });
            return;
        }
        let req = LlmRequest {
            messages: vec![ChatMessage::user(prompt)],
            model,
            stream: false,
            tools: None,
            temperature,
            extra_body,
        };
        let result = match provider.complete(&req).await {
            Ok(r) => Ok(r.content),
            Err(e) => Err(e.to_string()),
        };
        let _ = tx.send(GenMsg::GoalLlmDone {
            kind: kind_spawn,
            result,
        });
    });
}

pub(crate) fn apply_goal_plan_result(
    raw: &str,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
) -> bool {
    let max_items = params.goal_max_plan_items as usize;
    let mut ready = false;
    match parse_goal_plan_json(raw, max_items) {
        Ok(plan) => {
            if let Some(g) = params.session_meta.goal.as_mut() {
                g.plan_version = g.plan_version.saturating_add(1).max(1);
                g.items = plan.items;
                g.audit_mode = plan.audit_mode.or_else(|| Some(infer_audit_mode(&g.objective)));
                g.sync_body_limit_from_items();
                g.phase = GoalPhase::Executing;
                g.last_gap.clear();
                lines.push(sys(format!(
                    "Goal · 计划 v{} 已就绪",
                    g.plan_version
                )));
                lines.push(sys(g.format_checklist()));
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(
                        *turn,
                        TranscriptKind::System,
                        format!("Goal plan v{}:\n{}", g.plan_version, g.format_checklist()),
                    ),
                );
                ready = !g.items.is_empty();
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
        }
        Err(e) => {
            lines.push(err(format!("Goal 计划解析失败：{e}")));
            // 启发式回退
            let snap = build_domain_snapshot(params);
            if let Some(g) = params.session_meta.goal.as_mut() {
                let items = fallback_items_from_heuristic(g, &snap);
                if items.is_empty() {
                    g.phase = GoalPhase::Blocked;
                    g.status = GoalStatus::Blocked;
                    g.block_reason = e;
                    lines.push(sys("Goal 暂停：计划无效。可 /goal resume。"));
                } else {
                    g.plan_version = g.plan_version.saturating_add(1).max(1);
                    g.items = items;
                    g.audit_mode = Some(infer_audit_mode(&g.objective));
                    g.sync_body_limit_from_items();
                    g.phase = GoalPhase::Executing;
                    lines.push(sys("Goal · 已用启发式回退计划："));
                    lines.push(sys(g.format_checklist()));
                    ready = true;
                }
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
        }
    }
    ready
}

/// Assist / Unattended 共用：计划就绪后门闩（用户卡或 LLM 代确认）。
pub(crate) fn enter_goal_plan_confirm(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let checklist = params
        .session_meta
        .goal
        .as_ref()
        .map(|g| g.format_checklist())
        .unwrap_or_default();
    lines.push(sys(format!(
        "请确认是否按下列计划执行：\n{checklist}"
    )));
    let req = choice3_request(
        "goal_plan",
        "计划",
        "Goal 计划已就绪，如何处理？",
        "按计划执行(推荐)",
        "开始按 checklist 编排",
        "重新制定计划",
        "清空当前项并重新请主模型规划",
        "取消 Goal",
        "清除本次 Goal，不执行",
    );
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        req,
        UserInputPurpose::GoalPlanConfirm,
    );
}

pub(crate) fn clear_goal_force_reexec(params: &mut RunParams, item_id: &str) {
    params
        .goal_force_reexec_item_ids
        .retain(|id| id != item_id);
}

pub(crate) fn audit_fix_rounds_of(params: &RunParams, item_id: &str) -> u32 {
    params
        .goal_audit_fix_rounds
        .iter()
        .find(|(id, _)| id == item_id)
        .map(|(_, r)| *r)
        .unwrap_or(0)
}

pub(crate) fn bump_audit_fix_rounds(params: &mut RunParams, item_id: &str) {
    if let Some((_, r)) = params
        .goal_audit_fix_rounds
        .iter_mut()
        .find(|(id, _)| id == item_id)
    {
        *r = r.saturating_add(1);
    } else {
        params
            .goal_audit_fix_rounds
            .push((item_id.to_string(), 1));
    }
}

pub(crate) fn upsert_goal_body_audit_light(params: &mut RunParams, chapter_no: i64, light: &str) {
    if chapter_no <= 0 {
        return;
    }
    if let Some((_, existing)) = params
        .goal_body_audit_lights
        .iter_mut()
        .find(|(ch, _)| *ch == chapter_no)
    {
        *existing = light.to_string();
    } else {
        params
            .goal_body_audit_lights
            .push((chapter_no, light.to_string()));
    }
}

pub(crate) fn clear_goal_body_audit_chapter(params: &mut RunParams, chapter_no: i64) {
    if chapter_no <= 0 {
        return;
    }
    params.goal_body_audited_chapters.retain(|n| *n != chapter_no);
    params.goal_body_audit_lights.retain(|(ch, _)| *ch != chapter_no);
}

/// 将全局/按章审计旗标解析为裁判用灯色字符串。
/// `body.audit` 只认 `body_audit_lights` 中该章记录；无记录 → `"none"`。
pub(crate) fn resolve_audit_light_for_item(
    capability: &str,
    worldbuild_done: bool,
    worldbuild_red: bool,
    worldbuild_green: bool,
    outline_done: bool,
    outline_red: bool,
    outline_green: bool,
    body_target_chapter: i64,
    body_audited_chapters: &[i64],
    body_audit_lights: &[(i64, String)],
) -> String {
    if capability == "worldbuild.audit" {
        return light_from_done_flags(worldbuild_done, worldbuild_red, worldbuild_green);
    }
    if capability == "outline.audit" {
        return light_from_done_flags(outline_done, outline_red, outline_green);
    }
    if capability == "body.audit" {
        if body_target_chapter <= 0
            || !body_audited_chapters.contains(&body_target_chapter)
        {
            return "none".into();
        }
        return body_audit_lights
            .iter()
            .find(|(ch, _)| *ch == body_target_chapter)
            .map(|(_, light)| light.clone())
            .unwrap_or_else(|| "none".into());
    }
    "none".into()
}

pub(crate) fn light_from_done_flags(done: bool, red: bool, green: bool) -> String {
    if !done {
        return "none".into();
    }
    if red {
        "red".into()
    } else if green {
        "green".into()
    } else {
        "yellow".into()
    }
}

pub(crate) fn audit_light_for_item(params: &RunParams, item: &GoalPlanItem) -> String {
    let snap = build_domain_snapshot(params);
    let body_ch = if item.capability == "body.audit" {
        snap.body_audit_target_chapter(item)
    } else {
        0
    };
    resolve_audit_light_for_item(
        item.capability.as_str(),
        params.goal_worldbuild_audit_done,
        params.goal_worldbuild_audit_red,
        params.goal_worldbuild_audit_green,
        params.goal_outline_audit_done,
        params.goal_outline_audit_red,
        params.goal_outline_audit_green,
        body_ch,
        &params.goal_body_audited_chapters,
        &params.goal_body_audit_lights,
    )
}

/// 审计修补写库成功后：清审计旗，下一轮 ForceAudit 复审。
pub(crate) fn clear_audit_flags_after_fix(params: &mut RunParams, item: &GoalPlanItem) {
    let cap = item.capability.as_str();
    if cap == "worldbuild.audit" {
        params.goal_worldbuild_audit_done = false;
        params.goal_worldbuild_audit_red = false;
        params.goal_worldbuild_audit_green = false;
    }
    if cap == "outline.audit" {
        params.goal_outline_audit_done = false;
        params.goal_outline_audit_red = false;
        params.goal_outline_audit_green = false;
    }
    if cap == "body.audit" {
        params.goal_body_audit_done = false;
        params.goal_body_audit_red = false;
        params.goal_body_audit_green = false;
        let snap = build_domain_snapshot(params);
        let ch = snap.body_audit_target_chapter(item);
        clear_goal_body_audit_chapter(params, ch);
    }
    params
        .goal_nudge_completed_item_ids
        .retain(|id| id != &item.id);
    params
        .goal_committed_item_ids
        .retain(|id| id != &item.id);
}

pub(crate) fn note_goal_nudge_item_done(params: &mut RunParams) {
    if let Some(id) = params.goal_active_item_id.take() {
        if !params.goal_nudge_completed_item_ids.iter().any(|x| x == &id) {
            params.goal_nudge_completed_item_ids.push(id);
        }
    }
}

pub(crate) fn clear_item_ready_flags_for_retry(params: &mut RunParams, item: &GoalPlanItem) {
    let cap = item.capability.as_str();
    if cap == "worldbuild.audit" {
        params.goal_worldbuild_audit_done = false;
        params.goal_worldbuild_audit_red = false;
        params.goal_worldbuild_audit_green = false;
    }
    if cap == "outline.audit" {
        params.goal_outline_audit_done = false;
        params.goal_outline_audit_red = false;
        params.goal_outline_audit_green = false;
    }
    if cap == "body.audit" {
        params.goal_body_audit_done = false;
        params.goal_body_audit_red = false;
        params.goal_body_audit_green = false;
        let snap = build_domain_snapshot(params);
        let ch = snap.body_audit_target_chapter(item);
        clear_goal_body_audit_chapter(params, ch);
    }
    if matches!(
        cap,
        "outline.progress" | "turn.nudge" | "thread.switch" | "worldbuild.progress"
    ) {
        params
            .goal_nudge_completed_item_ids
            .retain(|id| id != &item.id);
    }
    if !params
        .goal_force_reexec_item_ids
        .iter()
        .any(|id| id == &item.id)
    {
        params.goal_force_reexec_item_ids.push(item.id.clone());
    }
}

pub(crate) fn apply_goal_item_done_result(
    item_id: &str,
    raw: &str,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    match parse_goal_item_done_json(raw) {
        Ok(mut parsed) => {
            // 审计项硬覆盖：红灯 / 无总评不得 done；body.audit 未入 audited 列表视为 none
            if let Some(item) = params
                .session_meta
                .goal
                .as_ref()
                .and_then(|g| g.items.iter().find(|i| i.id == item_id))
                .cloned()
            {
                if is_goal_audit_capability(item.capability.as_str()) {
                    let mut light = audit_light_for_item(params, &item);
                    if item.capability == "body.audit" {
                        let snap = build_domain_snapshot(params);
                        let ch = snap.body_audit_target_chapter(&item);
                        if ch <= 0 || !params.goal_body_audited_chapters.contains(&ch) {
                            light = "none".into();
                        }
                    }
                    let can_fix = audit_fix_rounds_of(params, item_id)
                        < params.goal_max_audit_fix_rounds.max(1);
                    let unattended_style_only = item.capability == "body.audit"
                        && goal_unattended(params)
                        && audit_red_is_style_only(params.goal_audit_memos.report_for("body"));
                    if let Some(note) = override_audit_item_done_verdict(
                        &mut parsed.done,
                        &mut parsed.retry,
                        &light,
                        can_fix,
                        params.goal_auto_accept_audit_exhaust,
                        unattended_style_only,
                    ) {
                        lines.push(sys(format!("Goal · {note}")));
                        // 用尽默认采纳：证据与旁白对齐，勿沿用模型「应暂停」文案
                        if parsed.done && !can_fix && light == "red" {
                            let rounds = audit_fix_rounds_of(params, item_id);
                            let max = params.goal_max_audit_fix_rounds.max(1);
                            parsed.evidence = if unattended_style_only {
                                format!(
                                    "修补轮次已满 {rounds}/{max}，红灯仅文风类且 Goal 无人值守，默认采纳"
                                )
                            } else {
                                format!(
                                    "修补轮次已满 {rounds}/{max}，按配置 auto_accept_audit_exhaust 默认采纳"
                                )
                            };
                            parsed.reason = note.to_string();
                        }
                    }
                }
            }
            let reason = if parsed.reason.is_empty() {
                parsed.evidence.clone()
            } else {
                parsed.reason.clone()
            };
            let _ = params.session_store.append(
                &params.session_meta.id,
                &TranscriptEvent::new(
                    *turn,
                    TranscriptKind::System,
                    format!(
                        "Goal item_done [{item_id}] done={} retry={} · {reason}\n{}",
                        parsed.done, parsed.retry, raw
                    ),
                ),
            );
            if parsed.done {
                let evidence = if parsed.evidence.is_empty() {
                    reason
                } else {
                    parsed.evidence
                };
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.mark_item_done(item_id, &evidence);
                    g.phase = GoalPhase::Executing;
                    lines.push(sys(format!("Goal · 打勾 [{item_id}] {evidence}")));
                    lines.push(sys(g.format_checklist()));
                }
                clear_goal_force_reexec(params, item_id);
                clear_goal_delivery_fail(params, item_id);
                clear_goal_audit_invalid(params, item_id);
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
                return;
            }
            if !parsed.retry {
                lines.push(sys(format!(
                    "Goal 暂停推进：计划项 [{item_id}] 未完成且不宜自动重试。{}",
                    if reason.is_empty() {
                        String::new()
                    } else {
                        format!(" {reason}")
                    }
                )));
                pause_active_goal(params, lines, &format!("项 {item_id} 需用户介入"));
                return;
            }
            let rounds = if let Some(g) = params.session_meta.goal.as_mut() {
                g.bump_item_judge_rounds(item_id)
            } else {
                0
            };
            let item_cap = params
                .session_meta
                .goal
                .as_ref()
                .and_then(|g| g.items.iter().find(|i| i.id == item_id).cloned());
            if let Some(item) = item_cap.as_ref() {
                clear_item_ready_flags_for_retry(params, item);
            } else if !params
                .goal_force_reexec_item_ids
                .iter()
                .any(|id| id == item_id)
            {
                params.goal_force_reexec_item_ids.push(item_id.to_string());
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
            lines.push(sys(format!(
                "Goal · 计划项 [{item_id}] 未通过（第 {rounds}/{MAX_ITEM_JUDGE_ROUNDS} 次裁判），继续执行。{}",
                if reason.is_empty() {
                    String::new()
                } else {
                    format!(" {reason}")
                }
            )));
            maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
        }
        Err(e) => {
            lines.push(err(format!("Goal 项完成裁判解析失败：{e}")));
            if let Some(g) = params.session_meta.goal.as_mut() {
                g.phase = GoalPhase::Blocked;
                g.status = GoalStatus::Blocked;
                g.block_reason = e;
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
            lines.push(sys("Goal 暂停推进。可 /goal resume。"));
        }
    }
}

pub(crate) fn apply_goal_verify_result(
    raw: &str,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let max_items = params.goal_max_plan_items as usize;
    match parse_goal_verify_json(raw, max_items) {
        Ok(v) => match v.decision {
            GoalVerifyDecision::Complete => {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.status = GoalStatus::Complete;
                    g.phase = GoalPhase::Complete;
                    g.verify_rounds = g.verify_rounds.saturating_add(1);
                    lines.push(sys(format!(
                        "Goal 已完成：{}",
                        g.short_objective(48)
                    )));
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                let _ = params.session_store.append(
                    &params.session_meta.id,
                    &TranscriptEvent::new(*turn, TranscriptKind::System, "Goal complete"),
                );
            }
            GoalVerifyDecision::Continue => {
                let gap = v.gap.clone();
                lines.push(sys(format!(
                    "Goal 验收未通过：{}",
                    if gap.is_empty() {
                        "（未说明缺口）"
                    } else {
                        gap.as_str()
                    }
                )));
                if !v.new_items.is_empty() {
                    let preview: Vec<String> = v
                        .new_items
                        .iter()
                        .map(|i| format!("· [{}] {}", i.id, i.title))
                        .collect();
                    lines.push(sys(format!(
                        "建议新计划：\n{}",
                        preview.join("\n")
                    )));
                }
                let req = choice3_request(
                    "goal_verify",
                    "验收",
                    "验收未通过，如何处理？",
                    "按缺口重计划(推荐)",
                    "接受缺口并继续编排",
                    "暂停 Goal",
                    "稍后 /goal resume",
                    "结束 Goal",
                    "标记完成并停止编排",
                );
                enter_or_llm_gate(
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                    req,
                    UserInputPurpose::GoalVerifyContinue {
                        gap: v.gap,
                        new_items: v.new_items,
                    },
                );
            }
            GoalVerifyDecision::Blocked => {
                if let Some(g) = params.session_meta.goal.as_mut() {
                    g.status = GoalStatus::Blocked;
                    g.phase = GoalPhase::Blocked;
                    g.block_reason = v.gap.clone();
                    g.verify_rounds = g.verify_rounds.saturating_add(1);
                    lines.push(sys(format!(
                        "Goal 阻塞：{}",
                        if v.gap.is_empty() {
                            "需要用户介入"
                        } else {
                            v.gap.as_str()
                        }
                    )));
                }
                sync_shared_goal_from_meta(params);
                persist_goal(params);
            }
        },
        Err(e) => {
            lines.push(err(format!("Goal 验收解析失败：{e}")));
            if let Some(g) = params.session_meta.goal.as_mut() {
                g.phase = GoalPhase::Executing;
                // 解析失败不直接 complete；回到执行以便 resume
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
        }
    }
}
