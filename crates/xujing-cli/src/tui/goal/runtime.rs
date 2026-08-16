//! Goal 编排子模块。
use super::*;

pub(crate) fn sync_shared_goal_from_meta(params: &RunParams) {
    if let Ok(mut g) = params.shared_goal.lock() {
        *g = params.session_meta.goal.clone();
    }
}

pub(crate) fn sync_meta_from_shared_goal(params: &mut RunParams) {
    if let Ok(g) = params.shared_goal.lock() {
        params.session_meta.goal = g.clone();
    }
}

/// 把 RunParams 上的 Goal 编排运行时写入 `ThreadGoal.runtime`（不落盘）。
pub(crate) fn sync_goal_runtime_into_meta(params: &mut RunParams) {
    let Some(goal) = params.session_meta.goal.as_mut() else {
        return;
    };
    goal.runtime = ThreadGoalRuntime {
        worldbuild_audit_done: params.goal_worldbuild_audit_done,
        worldbuild_audit_red: params.goal_worldbuild_audit_red,
        worldbuild_audit_green: params.goal_worldbuild_audit_green,
        outline_audit_done: params.goal_outline_audit_done,
        outline_audit_red: params.goal_outline_audit_red,
        outline_audit_green: params.goal_outline_audit_green,
        body_audit_done: params.goal_body_audit_done,
        body_audit_red: params.goal_body_audit_red,
        body_audit_green: params.goal_body_audit_green,
        body_audited_chapters: params.goal_body_audited_chapters.clone(),
        body_audit_lights: params.goal_body_audit_lights.clone(),
        maintain_audit_done: params.goal_maintain_audit_done,
        editor_audit_done: params.goal_editor_audit_done,
        last_commit_skip_hints: params.goal_last_commit_skip_hints.clone(),
        nudge_completed_item_ids: params.goal_nudge_completed_item_ids.clone(),
        force_reexec_item_ids: params.goal_force_reexec_item_ids.clone(),
        active_item_id: params.goal_active_item_id.clone(),
        audit_fix_active: params.goal_audit_fix_active.clone(),
        audit_fix_rounds: params.goal_audit_fix_rounds.clone(),
        committed_item_ids: params.goal_committed_item_ids.clone(),
        last_commit_evidence: params.goal_last_commit_evidence.clone(),
        audit_memos: params.goal_audit_memos.clone(),
        last_audit_yellow_hints: params.goal_last_audit_yellow_hints.clone(),
        delivery_fail_rounds: params.goal_delivery_fail_rounds.clone(),
        delivery_fail_hint: params.goal_delivery_fail_hint.clone(),
        audit_invalid_rounds: params.goal_audit_invalid_rounds.clone(),
        suppress_nudge_done: params.goal_suppress_nudge_done,
        audit_fix_stalled: params.goal_audit_fix_stalled,
    };
}

/// 从 `ThreadGoal.runtime` 恢复 RunParams（旧 meta 无 runtime 则为默认空）。
pub fn restore_goal_runtime_on_boot(params: &mut RunParams) {
    restore_goal_runtime_from_meta(params);
}

pub(crate) fn restore_goal_runtime_from_meta(params: &mut RunParams) {
    let Some(rt) = params.session_meta.goal.as_ref().map(|g| g.runtime.clone()) else {
        clear_all_goal_runtime_params(params);
        return;
    };
    params.goal_worldbuild_audit_done = rt.worldbuild_audit_done;
    params.goal_worldbuild_audit_red = rt.worldbuild_audit_red;
    params.goal_worldbuild_audit_green = rt.worldbuild_audit_green;
    params.goal_outline_audit_done = rt.outline_audit_done;
    params.goal_outline_audit_red = rt.outline_audit_red;
    params.goal_outline_audit_green = rt.outline_audit_green;
    params.goal_body_audit_done = rt.body_audit_done;
    params.goal_body_audit_red = rt.body_audit_red;
    params.goal_body_audit_green = rt.body_audit_green;
    params.goal_body_audited_chapters = rt.body_audited_chapters;
    params.goal_body_audit_lights = rt.body_audit_lights;
    params.goal_maintain_audit_done = rt.maintain_audit_done;
    params.goal_editor_audit_done = rt.editor_audit_done;
    params.goal_last_commit_skip_hints = rt.last_commit_skip_hints;
    params.goal_nudge_completed_item_ids = rt.nudge_completed_item_ids;
    params.goal_force_reexec_item_ids = rt.force_reexec_item_ids;
    params.goal_active_item_id = rt.active_item_id;
    params.goal_audit_fix_active = rt.audit_fix_active;
    params.goal_audit_fix_rounds = rt.audit_fix_rounds;
    params.goal_committed_item_ids = rt.committed_item_ids;
    params.goal_last_commit_evidence = rt.last_commit_evidence;
    params.goal_audit_memos = rt.audit_memos;
    params.goal_last_audit_yellow_hints = rt.last_audit_yellow_hints;
    params.goal_delivery_fail_rounds = rt.delivery_fail_rounds;
    params.goal_delivery_fail_hint = rt.delivery_fail_hint;
    params.goal_audit_invalid_rounds = rt.audit_invalid_rounds;
    params.goal_suppress_nudge_done = rt.suppress_nudge_done;
    params.goal_audit_fix_stalled = rt.audit_fix_stalled;
}

pub(crate) fn clear_all_goal_runtime_params(params: &mut RunParams) {
    params.goal_outline_audit_done = false;
    params.goal_outline_audit_red = false;
    params.goal_outline_audit_green = false;
    params.goal_worldbuild_audit_done = false;
    params.goal_worldbuild_audit_red = false;
    params.goal_worldbuild_audit_green = false;
    params.goal_body_audit_done = false;
    params.goal_body_audit_red = false;
    params.goal_body_audit_green = false;
    params.goal_body_audited_chapters.clear();
    params.goal_body_audit_lights.clear();
    params.goal_maintain_audit_done = false;
    params.goal_editor_audit_done = false;
    params.goal_last_commit_skip_hints.clear();
    params.goal_nudge_completed_item_ids.clear();
    params.goal_force_reexec_item_ids.clear();
    params.goal_committed_item_ids.clear();
    params.goal_active_item_id = None;
    params.goal_audit_fix_active = None;
    params.goal_audit_fix_rounds.clear();
    params.goal_audit_memos = GoalAuditMemos::default();
    params.goal_last_audit_yellow_hints = None;
    params.goal_last_commit_evidence.clear();
    params.goal_audit_fix_stalled = false;
    clear_goal_runtime_counters(params);
}

pub(crate) fn persist_goal(params: &mut RunParams) {
    sync_meta_from_shared_goal(params);
    sync_goal_runtime_into_meta(params);
    sync_shared_goal_from_meta(params);
    let _ = params.session_store.save_meta(&params.session_meta);
    // 项目级持久化：新开会话也能恢复当前 Goal
    if let Some(g) = params.session_meta.goal.as_ref() {
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            let _ = repo.set_project_goal(&params.project_id, g);
        }
    }
}

pub(crate) fn goal_active(params: &RunParams) -> bool {
    if !params.goal_enabled {
        return false;
    }
    params
        .session_meta
        .goal
        .as_ref()
        .is_some_and(|g| g.status.allows_continue())
}

/// 本次 Goal 的确认档；无 Goal 时回退配置默认。
pub(crate) fn goal_confirm_of(params: &RunParams) -> GoalConfirm {
    params
        .session_meta
        .goal
        .as_ref()
        .map(|g| g.confirm)
        .unwrap_or(params.goal_confirm)
}

/// Goal 无人值守：门闩由 LLM 代确认（非静默 Auto）。
pub(crate) fn goal_unattended(params: &RunParams) -> bool {
    goal_active(params) && matches!(goal_confirm_of(params), GoalConfirm::Unattended)
}

/// Goal 交互档：全部门闩弹卡片。
#[allow(dead_code)]
pub(crate) fn goal_assist(params: &RunParams) -> bool {
    goal_active(params) && matches!(goal_confirm_of(params), GoalConfirm::Assist)
}

pub(crate) fn pause_active_goal(params: &mut RunParams, lines: &mut Vec<ChatLine>, reason: &str) {
    if let Some(g) = params.session_meta.goal.as_mut() {
        g.status = GoalStatus::Paused;
        g.block_reason = reason.into();
    }
    sync_shared_goal_from_meta(params);
    persist_goal(params);
    lines.push(sys(format!(
        "Goal 已暂停：{reason}。请输入 `/goal resume`"
    )));
}

/// `/goal` / `/goal-auto` 控制子命令（非新目标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoalSlashControl {
    Status,
    Pause,
    Resume,
    Clear,
}

/// 识别 status|pause|resume|clear：整词相等，或首词为命令且后跟空白。
/// `resume 继续` → Resume；`resume写作`（无空格）→ None（当新目标）。
pub(crate) fn goal_slash_control(arg: &str) -> Option<GoalSlashControl> {
    let arg = arg.trim();
    if arg.is_empty() {
        return None;
    }
    let lower = arg.to_ascii_lowercase();
    let first = lower.split_whitespace().next().unwrap_or("");
    let is_cmd = |cmd: &str| -> bool {
        lower == cmd
            || (first == cmd
                && lower
                    .as_bytes()
                    .get(cmd.len())
                    .is_some_and(|b| b.is_ascii_whitespace()))
    };
    if is_cmd("status") {
        Some(GoalSlashControl::Status)
    } else if is_cmd("pause") {
        Some(GoalSlashControl::Pause)
    } else if is_cmd("resume") {
        Some(GoalSlashControl::Resume)
    } else if is_cmd("clear") {
        Some(GoalSlashControl::Clear)
    } else {
        None
    }
}

/// Goal 写项空响应 / 拟写入未闭合 / 无拟写入：自动重试上限。
pub(crate) const MAX_GOAL_DELIVERY_FAIL_ROUNDS: u32 = 2;

/// 从拟写入块中提取 `entity: chapter_body` 条目的 `body` 多行字段文本。
/// 找不到或过短（<40 字）返回 None。
pub(crate) fn extract_chapter_body_from_write_blocks(narrative: &str) -> Option<String> {
    for block in extract_all_write_blocks(narrative) {
        let mut current_entity = String::new();
        let mut body_started = false;
        let mut body_lines: Vec<&str> = Vec::new();
        for raw in block.lines() {
            if body_started {
                let trimmed = raw.trim();
                // 顶格且可解析为字段名 → 后续是 chapter_body 尾部字段，结束收集
                let indent = raw.len() - raw.trim_start().len();
                if indent == 0 {
                    if let Some((k, _)) = split_key_value(raw) {
                        if matches!(
                            k,
                            "entity"
                                | "status"
                                | "word_count"
                                | "audit_json"
                                | "writing_card_json"
                        ) {
                            break;
                        }
                    }
                }
                if !trimmed.is_empty() {
                    body_lines.push(trimmed);
                }
                continue;
            }
            if let Some((k, v)) = split_key_value(raw) {
                match k {
                    "entity" => current_entity = v.to_string(),
                    "body" if current_entity == "chapter_body" => body_started = true,
                    _ => {}
                }
            }
        }
        if body_started && !body_lines.is_empty() {
            let joined = body_lines.join("\n");
            if joined.trim().chars().count() >= 40 {
                return Some(joined);
            }
        }
    }
    None
}

/// Goal 写项正文铁律自检：完整拟写入中的 `chapter_body` 若命中
/// 先否后肯 / 短独段堆砌 / 比喻过密，返回打回提示（含违规摘录），否则 None。
pub(crate) fn goal_delivery_iron_violations(narrative: &str) -> Option<String> {
    let body = extract_chapter_body_from_write_blocks(narrative)?;
    let report = scan_iron_violations(&body);
    if report.passed() {
        return None;
    }
    let mut lines = Vec::new();
    lines.push("上一轮正文未通过确定性铁律自检（先否后肯 / 短独段堆砌 / 比喻过密 / 段末升华 / 三段排比），本轮须改正后再写库。".to_string());
    for v in report.violations.iter().take(8) {
        lines.push(format!("- [{}] {}", v.kind, v.excerpt));
    }
    lines.push("改正方向：先否后肯改陈述句；短独段并入前后句；比喻五段内至多一处；段末升华改落动作/未决；三段排比改自然陈述。".to_string());
    Some(lines.join("\n"))
}

/// 查询指定章正文文本（供审计修补轮注入旧稿作定点修改基底）。
pub(crate) fn load_chapter_body_text(params: &RunParams, chapter_no: i64) -> Option<String> {
    let conn = params.conn.lock().ok()?;
    let repo = ProjectRepo::new(&conn);
    let st = repo.ensure_writing_state(&params.project_id).ok()?;
    let doc_id = st.active_doc_id.as_deref()?;
    let ch = repo
        .get_chapter_by_no(&params.project_id, doc_id, chapter_no)
        .ok()??;
    let body = ch.body.trim();
    if body.is_empty() {
        None
    } else {
        Some(body.to_string())
    }
}
/// 审计报告缺固定总评行：ForceAudit 重审上限。
pub(crate) const MAX_GOAL_AUDIT_INVALID_ROUNDS: u32 = 2;

pub(crate) fn bump_goal_delivery_fail(params: &mut RunParams, item_id: &str) -> u32 {
    if let Some((_, r)) = params
        .goal_delivery_fail_rounds
        .iter_mut()
        .find(|(id, _)| id == item_id)
    {
        *r = r.saturating_add(1);
        *r
    } else {
        params
            .goal_delivery_fail_rounds
            .push((item_id.to_string(), 1));
        1
    }
}

pub(crate) fn clear_goal_delivery_fail(params: &mut RunParams, item_id: &str) {
    params
        .goal_delivery_fail_rounds
        .retain(|(id, _)| id != item_id);
}

pub(crate) fn bump_goal_audit_invalid(params: &mut RunParams, item_id: &str) -> u32 {
    if let Some((_, r)) = params
        .goal_audit_invalid_rounds
        .iter_mut()
        .find(|(id, _)| id == item_id)
    {
        *r = r.saturating_add(1);
        *r
    } else {
        params
            .goal_audit_invalid_rounds
            .push((item_id.to_string(), 1));
        1
    }
}

pub(crate) fn clear_goal_audit_invalid(params: &mut RunParams, item_id: &str) {
    params
        .goal_audit_invalid_rounds
        .retain(|(id, _)| id != item_id);
}

pub(crate) fn is_goal_write_delivery_thread(thread: &str) -> bool {
    matches!(thread, "worldbuild" | "outline" | "body")
}

pub(crate) fn is_goal_audit_capability(cap: &str) -> bool {
    matches!(
        cap,
        "worldbuild.audit" | "outline.audit" | "body.audit"
    )
}

/// 审计项裁判硬覆盖：红灯 / 无总评不得 done（用尽且 auto_accept、或无人值守仅文风红时例外采纳）。
/// 返回覆盖说明（若有）。
pub(crate) fn override_audit_item_done_verdict(
    done: &mut bool,
    retry: &mut bool,
    audit_light: &str,
    can_fix: bool,
    auto_accept: bool,
    unattended_style_only: bool,
) -> Option<&'static str> {
    match audit_light {
        "red" => {
            if can_fix {
                *done = false;
                *retry = true;
                Some("硬覆盖：总评红灯不得打勾，将自动修补再审")
            } else if auto_accept {
                *done = true;
                *retry = false;
                Some("硬覆盖：修补轮次已用尽，按配置 auto_accept_audit_exhaust 默认采纳")
            } else if unattended_style_only {
                *done = true;
                *retry = false;
                Some("硬覆盖：红灯仅为文风类且 Goal 无人值守，默认采纳（事实/世界一致性未红）")
            } else {
                *done = false;
                *retry = false;
                Some("硬覆盖：总评红灯且修补轮次已用尽，须用户介入")
            }
        }
        "none" => {
            *done = false;
            *retry = true;
            Some("硬覆盖：审计报告缺固定总评行，不得打勾")
        }
        _ => None,
    }
}

/// Goal 写项交付失败：计数、可见日志、禁 nudge_done；超限 pause。
/// 返回 true 表示已 pause（调用方勿再 continue）。
pub(crate) fn handle_goal_delivery_failure(
    params: &mut RunParams,
    lines: &mut Vec<ChatLine>,
    turn: u32,
    reason: &str,
    hint: &str,
) -> bool {
    let Some(item_id) = params.goal_active_item_id.clone() else {
        return false;
    };
    if !goal_active(params) {
        return false;
    }
    params.goal_suppress_nudge_done = true;
    let rounds = bump_goal_delivery_fail(params, &item_id);
    if rounds > MAX_GOAL_DELIVERY_FAIL_ROUNDS {
        // 超过上限：先暂停，再显示带超限信息的消息
        let msg = format!(
            "Goal · 交付失败（第 {rounds}/{MAX_GOAL_DELIVERY_FAIL_ROUNDS} 次，已超限暂停）[{item_id}]：{reason}"
        );
        lines.push(sys(msg.clone()));
        let _ = params.session_store.append(
            &params.session_meta.id,
            &TranscriptEvent::new(turn, TranscriptKind::System, msg),
        );
        pause_active_goal(
            params,
            lines,
            &format!("项 {item_id} 交付连续失败（{reason}）"),
        );
        return true;
    }
    let msg = format!(
        "Goal · 交付失败（第 {rounds}/{MAX_GOAL_DELIVERY_FAIL_ROUNDS} 次）[{item_id}]：{reason}"
    );
    lines.push(sys(msg.clone()));
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(turn, TranscriptKind::System, msg),
    );
    params.goal_delivery_fail_hint = Some(hint.to_string());
    if !params
        .goal_force_reexec_item_ids
        .iter()
        .any(|id| id == &item_id)
    {
        params.goal_force_reexec_item_ids.push(item_id);
    }
    false
}

/// ForceAudit 结束后：无总评则计 invalid；超限 pause。有总评则清零。
/// 返回 true 表示已 pause。
pub(crate) fn handle_goal_audit_report_outcome(
    params: &mut RunParams,
    lines: &mut Vec<ChatLine>,
    turn: u32,
    tool: &str,
    light_ok: bool,
) -> bool {
    if !goal_active(params) {
        return false;
    }
    let item_id = params
        .goal_active_item_id
        .clone()
        .or_else(|| {
            params
                .session_meta
                .goal
                .as_ref()
                .and_then(|g| g.first_pending_item().map(|i| i.id.clone()))
        });
    let Some(item_id) = item_id else {
        return false;
    };
    let is_audit_item = params
        .session_meta
        .goal
        .as_ref()
        .and_then(|g| g.items.iter().find(|i| i.id == item_id))
        .is_some_and(|i| is_goal_audit_capability(i.capability.as_str()));
    if !is_audit_item {
        return false;
    }
    if light_ok {
        clear_goal_audit_invalid(params, &item_id);
        return false;
    }
    let rounds = bump_goal_audit_invalid(params, &item_id);
    if rounds > MAX_GOAL_AUDIT_INVALID_ROUNDS {
        let msg = format!(
            "Goal · 审计报告缺固定总评行（第 {rounds}/{MAX_GOAL_AUDIT_INVALID_ROUNDS} 次，已超限暂停）[{item_id}] · {tool}"
        );
        lines.push(sys(msg.clone()));
        let _ = params.session_store.append(
            &params.session_meta.id,
            &TranscriptEvent::new(turn, TranscriptKind::System, msg),
        );
        pause_active_goal(
            params,
            lines,
            &format!("项 {item_id} 审计连续缺总评：红灯|黄灯|绿灯"),
        );
        return true;
    }
    let msg = format!(
        "Goal · 审计报告缺固定总评行（第 {rounds}/{MAX_GOAL_AUDIT_INVALID_ROUNDS} 次）[{item_id}] · {tool}"
    );
    lines.push(sys(msg.clone()));
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(turn, TranscriptKind::System, msg),
    );
    false
}

pub(crate) fn clear_goal_runtime_counters(params: &mut RunParams) {
    params.goal_delivery_fail_rounds.clear();
    params.goal_delivery_fail_hint = None;
    params.goal_audit_invalid_rounds.clear();
    params.goal_suppress_nudge_done = false;
}

/// `/goal resume`：重置阻止续跑的配额计数（保留审计红旗与世界库）。
pub(crate) fn reset_goal_continue_quotas(params: &mut RunParams) {
    reset_goal_continue_quotas_inner(
        &mut params.goal_audit_fix_rounds,
        &mut params.goal_delivery_fail_rounds,
        &mut params.goal_delivery_fail_hint,
        &mut params.goal_audit_invalid_rounds,
        &mut params.goal_suppress_nudge_done,
        &mut params.goal_audit_fix_stalled,
        params.session_meta.goal.as_mut(),
    );
}

pub(crate) fn reset_goal_continue_quotas_inner(
    audit_fix_rounds: &mut Vec<(String, u32)>,
    delivery_fail_rounds: &mut Vec<(String, u32)>,
    delivery_fail_hint: &mut Option<String>,
    audit_invalid_rounds: &mut Vec<(String, u32)>,
    suppress_nudge_done: &mut bool,
    audit_fix_stalled: &mut bool,
    goal: Option<&mut ThreadGoal>,
) {
    audit_fix_rounds.clear();
    delivery_fail_rounds.clear();
    *delivery_fail_hint = None;
    audit_invalid_rounds.clear();
    *suppress_nudge_done = false;
    *audit_fix_stalled = false;
    if let Some(g) = goal {
        for item in g.items.iter_mut() {
            if item.status.is_open() {
                item.judge_rounds = 0;
            }
        }
        if matches!(g.phase, GoalPhase::Verifying) {
            g.verify_rounds = 0;
        }
    }
}
