//! Goal 运行时：从 objective 建 Goal、解析正文上限与仿写意图。

use xujing_core::{
    parse_goal_body_target, parse_goal_intent, GoalConfirm, GoalPhase, ParsedBodyTarget,
    ThreadGoal,
};

use crate::goal::planner::{plan_next, DomainSnapshot, PlanStep};

pub struct GoalRuntime;

impl GoalRuntime {
    pub fn next(goal: &ThreadGoal, snap: &DomainSnapshot) -> PlanStep {
        plan_next(goal, snap)
    }
}

pub fn build_goal_from_objective(objective: &str, current_chapter_no: i64) -> ThreadGoal {
    build_goal_from_objective_ex(
        objective,
        current_chapter_no,
        false,
        GoalConfirm::Unattended,
    )
}

pub fn build_goal_from_objective_ex(
    objective: &str,
    current_chapter_no: i64,
    current_chapter_has_body: bool,
    confirm: GoalConfirm,
) -> ThreadGoal {
    let intent = parse_goal_intent(objective);
    let target = if intent.extract_only {
        ParsedBodyTarget::OutlineOnly
    } else {
        parse_goal_body_target(objective)
    };
    let target = if intent.imitate_mode
        && !intent.extract_only
        && matches!(target, ParsedBodyTarget::OutlineOnly)
        && (objective.contains("章") || objective.contains("写"))
    {
        parse_goal_body_target(objective)
    } else if intent.imitate_mode
        && !intent.extract_only
        && matches!(target, ParsedBodyTarget::OutlineOnly)
    {
        // 仿写但未写明章数：跟计划，不默认锁 1 章
        ParsedBodyTarget::FollowPlan
    } else {
        target
    };

    let start = if current_chapter_no > 0 {
        current_chapter_no
    } else {
        1
    };
    let (limit, start_ch) = apply_body_target_ex(target, start, current_chapter_has_body);
    let mut g = ThreadGoal::new_active(objective.trim(), limit, confirm);
    g.phase = GoalPhase::Planning;
    g.plan_version = 0;
    g.verify_rounds = 0;
    g.items.clear();
    g.last_gap.clear();
    g.body_start_chapter = start_ch;
    // 路径/意图仍记入 meta 供旁白；队列清空——Goal 不再调度 extract/reverse。
    g.extract_source = intent.extract_source;
    g.extract_queue = Vec::new();
    g.want_reverse = intent.want_reverse;
    g.reverse_queue = Vec::new();
    g.extract_only = intent.extract_only;
    g.imitate_mode = intent.imitate_mode;
    g.max_chapters = intent.max_chapters;
    g.brief = intent.brief;
    g.outline_volumes_target = xujing_core::parse_goal_volumes_target(objective);
    g.crafts_ready = true;
    g.audit_mode = Some(crate::goal::planner::infer_audit_mode(objective));
    g
}

pub fn apply_body_target(target: ParsedBodyTarget, current_chapter_no: i64) -> (i64, i64) {
    apply_body_target_ex(target, current_chapter_no, false)
}

/// 相对章数：当前章已有正文时从下一章起算「再写 N 章」。
pub fn apply_body_target_ex(
    target: ParsedBodyTarget,
    current_chapter_no: i64,
    current_chapter_has_body: bool,
) -> (i64, i64) {
    let mut start = if current_chapter_no > 0 {
        current_chapter_no
    } else {
        1
    };
    match target {
        ParsedBodyTarget::OutlineOnly => (0, start),
        ParsedBodyTarget::FollowPlan => (-1, start),
        ParsedBodyTarget::AbsoluteLimit(n) => (n.max(1), start),
        ParsedBodyTarget::RelativeCount(n) => {
            let n = n.max(1);
            if current_chapter_has_body {
                start += 1;
            }
            (start + n - 1, start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_limit() {
        let (lim, start) = apply_body_target(ParsedBodyTarget::RelativeCount(2), 3);
        assert_eq!(start, 3);
        assert_eq!(lim, 4);
    }

    #[test]
    fn relative_skips_filled_chapter() {
        let (lim, start) = apply_body_target_ex(ParsedBodyTarget::RelativeCount(1), 3, true);
        assert_eq!(start, 4);
        assert_eq!(lim, 4);
    }

    #[test]
    fn follow_plan_limit() {
        let (lim, start) = apply_body_target(ParsedBodyTarget::FollowPlan, 1);
        assert_eq!(start, 1);
        assert_eq!(lim, -1);
    }

    #[test]
    fn first_three_chapters() {
        let g = build_goal_from_objective("写完前三章", 1);
        assert_eq!(g.body_chapter_limit, 3);
    }

    #[test]
    fn imitate_builds_queue() {
        let g = build_goal_from_objective("仿写 extractor/a.txt 写到第3章", 1);
        assert!(g.imitate_mode);
        assert_eq!(g.extract_source.as_deref(), Some("extractor/a.txt"));
        // Goal 不再调度提取：队列清空，技法门闩放开
        assert!(g.extract_queue.is_empty());
        assert!(g.reverse_queue.is_empty());
        assert!(g.want_reverse);
        assert_eq!(g.body_chapter_limit, 3);
        assert_eq!(g.phase, GoalPhase::Planning);
        assert!(g.items.is_empty());
        assert!(g.crafts_ready);
    }

    #[test]
    fn imitate_without_path_keeps_mode() {
        let g = build_goal_from_objective(
            "目前已有大纲为蓝本，仿写一本类似的小说，先修改大纲和细纲",
            1,
        );
        assert!(g.imitate_mode);
        assert!(g.extract_source.is_none());
        assert!(g.crafts_ready);
        assert!(g.want_reverse);
        assert_eq!(g.body_chapter_limit, -1);
    }
}
