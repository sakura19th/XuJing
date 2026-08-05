//! ready
use super::*;


pub fn plan_next(goal: &ThreadGoal, snap: &DomainSnapshot) -> PlanStep {
    if !goal.status.allows_continue() {
        return PlanStep::Stop;
    }

    match goal.phase {
        GoalPhase::Complete | GoalPhase::Blocked => PlanStep::Stop,
        GoalPhase::Planning => {
            if goal.items.is_empty() {
                PlanStep::RunGoalPlan
            } else {
                // 已有计划则进入执行
                plan_executing(goal, snap)
            }
        }
        GoalPhase::Executing => plan_executing(goal, snap),
        GoalPhase::Verifying => {
            // 验收进行中由 TUI 占用；若仍停在 verifying 且 Active，重新触发验收
            PlanStep::RunGoalVerify
        }
    }
}

pub(super) fn plan_executing(goal: &ThreadGoal, snap: &DomainSnapshot) -> PlanStep {
    if goal.items.is_empty() {
        return PlanStep::RunGoalPlan;
    }

    if let Some(item) = goal.first_pending_item() {
        if item_ready_to_judge(goal, item, snap) {
            let max_r = snap.max_item_judge_rounds.max(1);
            if item.judge_rounds >= max_r {
                return PlanStep::Halt {
                    reason: format!(
                        "计划项 {}「{}」LLM 裁判未通过已达 {} 次，请改目标/提纲或 /goal clear",
                        item.id, item.title, max_r
                    ),
                };
            }
            return PlanStep::JudgeItem {
                id: item.id.clone(),
            };
        }
        return execute_item(goal, item, snap);
    }

    // 全勾 → 验收
    let max_v = snap.max_verify_rounds.max(1);
    if goal.verify_rounds >= max_v {
        return PlanStep::Halt {
            reason: format!(
                "验收已达上限 {} 轮仍未 complete，请改目标或 /goal clear",
                max_v
            ),
        };
    }
    PlanStep::RunGoalVerify
}

/// 本项相关动作是否已发生（可交 LLM 裁判）；**不**要求审计绿灯。
pub fn item_ready_to_judge(
    goal: &ThreadGoal,
    item: &GoalPlanItem,
    snap: &DomainSnapshot,
) -> bool {
    if snap.force_reexec(&item.id) {
        return false;
    }
    let Some(cap) = CapabilityId::parse(&item.capability) else {
        return false;
    };
    let revise = goal_wants_revision(goal, item);
    match cap {
        CapabilityId::WorldbuildProgress | CapabilityId::WorldbuildAudit => {
            if matches!(cap, CapabilityId::WorldbuildAudit) {
                return snap.audit_ready_to_judge(
                    &item.id,
                    snap.worldbuild_audit_done,
                    snap.worldbuild_audit_red,
                );
            }
            // 修订建设定：须 nudge 且本项已成功写库，避免讨论稿空转进裁判
            if revise {
                return snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id);
            }
            let wb = snap.worldbuild_status.as_str();
            wb == "complete" || wb == "deferred"
        }
        CapabilityId::OutlineProgress => {
            if snap.outline_status == "frozen" {
                true
            } else if item.title.contains("冻结") {
                false
            } else if revise || goal.skip_generative_outline {
                // 修订/仿写：须 nudge∧commit，禁止「讨论稿」就进裁判
                snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id)
            } else {
                snap.outline_required_complete || snap.nudge_done_for(&item.id)
            }
        }
        CapabilityId::OutlineAudit => snap.audit_ready_to_judge(
            &item.id,
            snap.outline_audit_done,
            snap.outline_audit_red,
        ),
        CapabilityId::BodySetChapter | CapabilityId::WritingProgress => {
            // 修订/重编：须 nudge∧commit，禁止「章已有旧正文」秒进裁判跳过重写
            if revise {
                return snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id);
            }
            let ch = item.chapter_no.unwrap_or(snap.current_chapter_no.max(1));
            snap.chapter_has_body(ch)
        }
        CapabilityId::DriveChapter => {
            // Drive 闭环：必须 nudge∧commit；禁止「库里已有正文」秒勾
            snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id)
        }
        CapabilityId::BodyAudit => {
            let ch = snap.body_audit_target_chapter(item);
            let done = snap.chapter_body_audited(ch);
            snap.audit_ready_to_judge(&item.id, done, snap.chapter_body_audit_red(ch))
        }
        CapabilityId::ExtractRun => {
            let Some(kind) = item
                .extract_kind
                .as_deref()
                .or_else(|| goal.extract_queue.first().map(|s| s.as_str()))
            else {
                return false;
            };
            if item_is_reverse_extract(goal, item, kind) {
                goal.reverse_completed.iter().any(|k| k == kind)
            } else {
                goal.extract_completed.iter().any(|k| k == kind)
            }
        }
        CapabilityId::TurnNudge => {
            let thread = item.thread.as_deref().unwrap_or("main");
            match thread {
                "worldbuild" => {
                    if revise {
                        snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id)
                    } else {
                        let wb = snap.worldbuild_status.as_str();
                        wb == "complete" || wb == "deferred" || snap.nudge_done_for(&item.id)
                    }
                }
                "outline" => {
                    if snap.outline_status == "frozen" {
                        true
                    } else if item.title.contains("冻结") {
                        false
                    } else if revise || goal.skip_generative_outline {
                        snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id)
                    } else {
                        snap.outline_required_complete || snap.nudge_done_for(&item.id)
                    }
                }
                "body" | "polish" => {
                    let ch = item.chapter_no.unwrap_or(snap.current_chapter_no.max(1));
                    snap.chapter_has_body(ch) || snap.nudge_done_for(&item.id)
                }
                "drive" => snap.nudge_done_for(&item.id) && snap.commit_done_for(&item.id),
                _ => snap.nudge_done_for(&item.id),
            }
        }
        CapabilityId::MaintainScan | CapabilityId::MaintainAudit => snap.maintain_audit_done,
        CapabilityId::EditorAudit => snap.editor_audit_done,
        CapabilityId::ThreadSwitch => snap.nudge_done_for(&item.id),
        CapabilityId::GateWriteback => false, // 瞬时项走 execute → MarkItemDone
    }
}

/// 修订/重写/重编类意图关键词（目标或计划项标题命中即走修订就绪门闩）。
pub const REVISION_INTENT_KEYWORDS: &[&str] = &[
    "修订",
    "修改",
    "回改",
    "重写",
    "重编",
    "重新编排",
    "重新写",
    "仿写",
    "蓝本",
];

/// 目标或计划项标题含修订/仿写类意图时，禁止用「库里已有产物」秒勾。
pub fn goal_wants_revision(goal: &ThreadGoal, item: &GoalPlanItem) -> bool {
    if goal.imitate_mode {
        return true;
    }
    let hay = format!("{} {}", goal.objective, item.title);
    REVISION_INTENT_KEYWORDS
        .iter()
        .any(|k| hay.contains(k))
}

/// 计划项是逆向还是技法提取（二者 kind 名重叠）。
pub(super) fn item_is_reverse_extract(goal: &ThreadGoal, item: &GoalPlanItem, kind: &str) -> bool {
    if item.title.contains("逆向") {
        return true;
    }
    let in_reverse = goal.reverse_queue.iter().any(|k| k == kind)
        || goal.reverse_completed.iter().any(|k| k == kind);
    let still_in_extract_queue = goal.extract_queue.iter().any(|k| k == kind);
    in_reverse && !still_in_extract_queue
}
