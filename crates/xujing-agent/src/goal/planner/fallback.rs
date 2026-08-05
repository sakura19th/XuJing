//! fallback
use super::*;


/// 启发式回退：无主模型计划时，按旧 wb→outline→body 生成最小 items（TUI 可选调用）。
pub fn fallback_items_from_heuristic(goal: &ThreadGoal, snap: &DomainSnapshot) -> Vec<GoalPlanItem> {
    let mut items = Vec::new();
    let mut n = 1u32;
    let push = |items: &mut Vec<GoalPlanItem>,
                n: &mut u32,
                title: &str,
                capability: &str,
                thread: Option<&str>,
                chapter_no: Option<i64>| {
        items.push(GoalPlanItem {
            id: format!("{n}"),
            title: title.into(),
            capability: capability.into(),
            thread: thread.map(|s| s.into()),
            chapter_no,
            extract_kind: None,
            extract_source: None,
            max_chapters: None,
            brief: None,
            status: GoalItemStatus::Pending,
            evidence: String::new(),
            judge_rounds: 0,
        });
        *n += 1;
    };

    // Goal 不再编排 extract/reverse；提取一律人手 /extract。

    let wb = snap.worldbuild_status.as_str();
    if !wb.is_empty() && wb != "complete" && wb != "deferred" {
        push(
            &mut items,
            &mut n,
            "推进建设定",
            "worldbuild.progress",
            Some("worldbuild"),
            None,
        );
    }
    if snap.outline_status != "frozen" {
        push(
            &mut items,
            &mut n,
            "推进大纲",
            "outline.progress",
            Some("outline"),
            None,
        );
        push(
            &mut items,
            &mut n,
            "大纲审计",
            "outline.audit",
            Some("outline"),
            None,
        );
        push(
            &mut items,
            &mut n,
            "冻结核",
            "outline.progress",
            Some("outline"),
            None,
        );
    }
    if goal.body_chapter_limit > 0 {
        let start = if snap.current_chapter_has_body {
            snap.current_chapter_no.max(1) + 1
        } else {
            snap.current_chapter_no.max(1)
        };
        let end = goal.body_chapter_limit.max(start);
        for ch in start..=end {
            if snap.max_outline_chapter_no > 0 && ch > snap.max_outline_chapter_no {
                break;
            }
            push(
                &mut items,
                &mut n,
                &format!("写第{ch}章"),
                "body.set_chapter",
                Some("body"),
                Some(ch),
            );
            push(
                &mut items,
                &mut n,
                &format!("审计第{ch}章"),
                "body.audit",
                Some("body"),
                Some(ch),
            );
        }
    } else if goal.body_chapter_limit < 0 && snap.max_outline_chapter_no > 0 {
        // FollowPlan：启发式回退时按大纲已有章号范围造写章项
        let start = if snap.current_chapter_has_body {
            snap.current_chapter_no.max(1) + 1
        } else {
            snap.current_chapter_no.max(1)
        };
        let end = snap.max_outline_chapter_no;
        for ch in start..=end {
            push(
                &mut items,
                &mut n,
                &format!("写第{ch}章"),
                "body.set_chapter",
                Some("body"),
                Some(ch),
            );
            push(
                &mut items,
                &mut n,
                &format!("审计第{ch}章"),
                "body.audit",
                Some("body"),
                Some(ch),
            );
        }
    }
    let max = snap.max_plan_items.max(1) as usize;
    items.truncate(max);
    items
}

