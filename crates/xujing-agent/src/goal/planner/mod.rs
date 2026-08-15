//! Goal 编排：计划 / 打勾 / 验收状态机；项执行映射到既有 Capability。

use xujing_core::{GoalItemStatus, GoalPhase, GoalPlanItem, ThreadGoal};

use crate::goal::capability::CapabilityId;
use crate::goal::nudge::NudgeDomain;
mod snapshot;
pub use snapshot::*;
mod audit_mode;
pub use audit_mode::*;
mod chapter_parse;
pub use chapter_parse::*;
mod step;
pub use step::*;
mod ready;
pub use ready::*;
mod execute;
pub use execute::*;
mod fallback;
pub use fallback::*;
#[cfg(test)]
mod tests {
    use super::*;
    use xujing_core::{GoalPhase, GoalStatus};

    fn base_goal() -> ThreadGoal {
        let mut g = ThreadGoal::new_active("连续写2章", 2, xujing_core::GoalConfirm::Unattended);
        g.status = GoalStatus::Active;
        g.phase = GoalPhase::Planning;
        g
    }

    fn pending_item(
        id: &str,
        title: &str,
        capability: &str,
        chapter_no: Option<i64>,
    ) -> GoalPlanItem {
        GoalPlanItem {
            id: id.into(),
            title: title.into(),
            capability: capability.into(),
            thread: None,
            chapter_no,
            extract_kind: None,
            extract_source: None,
            max_chapters: None,
            brief: None,
            status: GoalItemStatus::Pending,
            evidence: String::new(),
            judge_rounds: 0,
        }
    }

    #[test]
    fn planning_requests_plan() {
        let g = base_goal();
        let step = plan_next(&g, &DomainSnapshot::default());
        assert!(matches!(step, PlanStep::RunGoalPlan));
    }

    #[test]
    fn all_done_requests_verify() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        g.plan_version = 1;
        let mut item = pending_item("1", "写第1章", "body.set_chapter", Some(1));
        item.status = GoalItemStatus::Done;
        item.evidence = "ok".into();
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                max_verify_rounds: 5,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::RunGoalVerify));
    }

    #[test]
    fn pending_body_set_chapter() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第2章", "body.set_chapter", Some(2));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                current_chapter_has_body: true,
                chapters_with_body: vec![1],
                ..Default::default()
            },
        );
        assert!(matches!(
            step,
            PlanStep::SetChapterAndNudge {
                chapter_no: 2,
                ..
            }
        ));
    }

    #[test]
    fn judges_when_chapter_has_body() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第1章", "body.set_chapter", Some(1));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                current_chapter_has_body: true,
                chapters_with_body: vec![1],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "1"));
    }

    #[test]
    fn revision_keywords_match_rearrange_and_rewrite() {
        let mut g = ThreadGoal::new_active(
            "重新编排一下第三章的内容",
            -1,
            xujing_core::GoalConfirm::Assist,
        );
        let item = pending_item("2", "重编第三章正文", "body.set_chapter", Some(3));
        assert!(goal_wants_revision(&g, &item));
        g.objective = "随便写点".into();
        let plain = pending_item("1", "写第3章", "body.set_chapter", Some(3));
        assert!(!goal_wants_revision(&g, &plain));
        let rewrite_title = pending_item("1", "重新写第三章", "body.set_chapter", Some(3));
        assert!(goal_wants_revision(&g, &rewrite_title));
    }

    #[test]
    fn revise_body_existing_body_without_commit_still_nudges() {
        // 章已有旧正文但无本项写库 → 必须 SetChapterAndNudge，禁止秒进裁判跳过重写
        let mut g = ThreadGoal::new_active(
            "重新编排一下第三章的内容，让主角完成任务获得奖励达到小高潮",
            -1,
            xujing_core::GoalConfirm::Assist,
        );
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "重编第三章正文", "body.set_chapter", Some(3));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 3,
                current_chapter_has_body: true,
                chapters_with_body: vec![3],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SetChapterAndNudge {
                    chapter_no: 3,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn revise_body_nudge_and_commit_judges() {
        let mut g = ThreadGoal::new_active(
            "重写第三章",
            -1,
            xujing_core::GoalConfirm::Assist,
        );
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "重写第三章正文", "body.set_chapter", Some(3));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 3,
                current_chapter_has_body: true,
                chapters_with_body: vec![3],
                nudge_completed_item_ids: vec!["2".into()],
                committed_item_ids: vec!["2".into()],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "2"));
    }

    #[test]
    fn outline_audit_yellow_ready_judges() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        g.objective = "重新写前三章".into();
        let mut item = pending_item(
            "1",
            "审计现有提纲与黄金三章目标的差距",
            "outline.audit",
            None,
        );
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_audit_done: true,
                outline_audit_green: false,
                outline_audit_red: false,
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "1"));
    }

    #[test]
    fn outline_audit_red_dispatches_fix() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "大纲审计", "outline.audit", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_audit_done: true,
                outline_audit_red: true,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SwitchAndNudge {
                    domain: NudgeDomain::Outline,
                    audit_fix: true,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn outline_audit_red_exhausted_judges() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "大纲审计", "outline.audit", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_audit_done: true,
                outline_audit_red: true,
                audit_fix_rounds: vec![("1".into(), 2)],
                max_audit_fix_rounds: 2,
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "1"));
    }

    #[test]
    fn worldbuild_complete_without_audit_forces_audit() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: false,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                &step,
                PlanStep::ForceAudit {
                    tool_name,
                    ..
                } if tool_name == "worldbuild_audit"
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn worldbuild_audit_red_dispatches_fix() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: true,
                worldbuild_audit_red: true,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SwitchAndNudge {
                    domain: NudgeDomain::Worldbuild,
                    audit_fix: true,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn worldbuild_audit_yellow_judges() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: true,
                worldbuild_audit_red: false,
                worldbuild_audit_green: false,
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "2"));
    }

    #[test]
    fn body_audit_red_dispatches_fix() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("3", "审计第一章", "body.audit", Some(1));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                body_audited_chapters: vec![1],
                body_audit_lights: vec![(1, "red".into())],
                body_audit_done: true,
                body_audit_red: true,
                chapters_with_body: vec![1],
                current_chapter_no: 1,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SetChapterAndNudge {
                    chapter_no: 1,
                    audit_fix: true,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn body_audit_after_fix_cleared_reaudits() {
        // 修补写库后清旗：done=false → 再 ForceAudit
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("3", "审计第一章", "body.audit", Some(1));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                body_audited_chapters: vec![],
                body_audit_done: false,
                body_audit_red: false,
                audit_fix_rounds: vec![("3".into(), 1)],
                chapters_with_body: vec![1],
                current_chapter_no: 1,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                &step,
                PlanStep::ForceAudit {
                    tool_name,
                    chapter_no: Some(1),
                    ..
                } if tool_name == "body_audit"
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn outline_audit_not_ready_forces_audit() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "大纲审计", "outline.audit", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(&g, &DomainSnapshot::default());
        assert!(matches!(
            step,
            PlanStep::ForceAudit { tool_name, .. } if tool_name == "outline_audit"
        ));
    }

    #[test]
    fn judge_rounds_exhausted_halts() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "大纲审计", "outline.audit", None);
        item.thread = Some("outline".into());
        item.judge_rounds = 2;
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_audit_done: true,
                max_item_judge_rounds: 2,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::Halt { .. }));
    }

    #[test]
    fn outline_progress_judge_rounds_exhausted_halts_even_when_nudge_done() {
        // 回归：`outline.progress` 正常交付但写库被（假）红灯反复拦截时，
        // nudge 每次都会 done 并重新就绪；裁判轮次耗尽必须 Halt，禁止无限 JudgeItem。
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "扩展第一卷大纲", "outline.progress", None);
        item.thread = Some("outline".into());
        item.judge_rounds = 2;
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_required_complete: true,
                nudge_completed_item_ids: vec!["2".into()],
                max_item_judge_rounds: 2,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::Halt { .. }), "got {step:?}");
    }

    #[test]
    fn no_instant_complete_on_existing_body() {
        let mut g = ThreadGoal::new_active("随便", 1, xujing_core::GoalConfirm::Unattended);
        g.phase = GoalPhase::Planning;
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                outline_status: "frozen".into(),
                current_chapter_no: 1,
                current_chapter_has_body: true,
                chapters_with_body: vec![1],
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::RunGoalPlan));
    }

    #[test]
    fn drive_chapter_skips_when_body_exists() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第1章", "drive.chapter", Some(1));
        item.thread = Some("drive".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                current_chapter_has_body: true,
                chapters_with_body: vec![1],
                ..Default::default()
            },
        );
        assert!(matches!(
            step,
            PlanStep::MarkItemDone { evidence, .. } if evidence.contains("已有正文")
        ));
    }

    #[test]
    fn drive_chapter_nudges_when_no_body() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第1章", "drive.chapter", Some(1));
        item.thread = Some("drive".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                chapters_with_body: vec![],
                ..Default::default()
            },
        );
        assert!(matches!(
            step,
            PlanStep::SetChapterAndDriveNudge {
                chapter_no: 1,
                ..
            }
        ));
    }

    #[test]
    fn from_zero_ch1_without_style_anchor_halts() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第1章", "drive.chapter", Some(1));
        item.thread = Some("drive".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                chapters_with_body: vec![],
                style_anchor_missing: true,
                ..Default::default()
            },
        );
        assert!(
            matches!(step, PlanStep::Halt { ref reason } if reason.contains("文风锚")),
            "got {step:?}"
        );
    }

    #[test]
    fn continuation_ch2_skips_style_anchor_gate() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第2章", "drive.chapter", Some(2));
        item.thread = Some("drive".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 2,
                chapters_with_body: vec![1],
                style_anchor_missing: true,
                ..Default::default()
            },
        );
        assert!(
            matches!(step, PlanStep::SetChapterAndDriveNudge { chapter_no: 2, .. }),
            "got {step:?}"
        );
    }

    #[test]
    fn drive_chapter_force_reexec_still_nudges() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "写第1章", "drive.chapter", Some(1));
        item.thread = Some("drive".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                current_chapter_has_body: true,
                chapters_with_body: vec![1],
                force_reexec_item_ids: vec!["1".into()],
                ..Default::default()
            },
        );
        assert!(matches!(
            step,
            PlanStep::SetChapterAndDriveNudge {
                chapter_no: 1,
                ..
            }
        ));
    }

    #[test]
    fn revise_outline_does_not_auto_tick_delivery_line() {
        let mut g = ThreadGoal::new_active(
            "仿写一本类似的小说，先修改大纲和细纲",
            0,
            xujing_core::GoalConfirm::Unattended,
        );
        g.imitate_mode = true;
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("4", "修订大纲（情节、角色、设定）", "outline.progress", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_required_complete: true,
                outline_status: "reviewing".into(),
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SwitchAndNudge {
                    domain: NudgeDomain::Outline,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn revise_outline_nudge_only_does_not_judge() {
        // 讨论稿：仅 nudge_done、无 commit → 再 SwitchAndNudge，不进裁判
        let mut g = ThreadGoal::new_active(
            "修订前三章大纲",
            -1,
            xujing_core::GoalConfirm::Assist,
        );
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "依审计反馈修订前三章大纲", "outline.progress", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_status: "reviewing".into(),
                nudge_completed_item_ids: vec!["2".into()],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SwitchAndNudge {
                    domain: NudgeDomain::Outline,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn revise_outline_nudge_and_commit_judges() {
        let mut g = ThreadGoal::new_active(
            "修订前三章大纲",
            -1,
            xujing_core::GoalConfirm::Assist,
        );
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "依审计反馈修订前三章大纲", "outline.progress", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_status: "reviewing".into(),
                nudge_completed_item_ids: vec!["2".into()],
                committed_item_ids: vec!["2".into()],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(step, PlanStep::JudgeItem { id } if id == "2"));
    }

    #[test]
    fn skip_generative_outline_blocks_delivery_auto_tick() {
        let mut g = ThreadGoal::new_active("推进大纲", 0, xujing_core::GoalConfirm::Unattended);
        g.skip_generative_outline = true;
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "推进大纲", "outline.progress", None);
        item.thread = Some("outline".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                outline_required_complete: true,
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(matches!(
            step,
            PlanStep::SwitchAndNudge {
                domain: NudgeDomain::Outline,
                ..
            }
        ));
    }

    #[test]
    fn extract_run_halts() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        g.extract_source = Some("extractor/a.txt".into());
        let mut item = pending_item("1", "提取文风", "extract.run", None);
        item.extract_kind = Some("writing_style".into());
        item.extract_source = Some("extractor/a.txt".into());
        g.items = vec![item];
        let step = plan_next(&g, &DomainSnapshot::default());
        assert!(
            matches!(step, PlanStep::Halt { ref reason } if reason.contains("不再调用提取")),
            "got {step:?}"
        );
    }

    #[test]
    fn fallback_skips_extract_even_with_source() {
        let mut g = base_goal();
        g.extract_source = Some("extractor/a.txt".into());
        g.extract_queue = vec!["writing_style".into()];
        g.reverse_queue = vec!["character".into()];
        let items = fallback_items_from_heuristic(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                outline_status: "frozen".into(),
                ..Default::default()
            },
        );
        assert!(items.iter().all(|i| i.capability != "extract.run"));
    }

    #[test]
    fn revise_body_with_existing_body_nudges_not_instant_judge() {
        // 修订意图：章已有正文仍须先 SetChapterAndNudge；有 nudge∧commit 后才进 LLM 裁判。
        let mut g = ThreadGoal::new_active("修改第1章", 1, xujing_core::GoalConfirm::Unattended);
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("1", "修改第1章", "body.set_chapter", Some(1));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                current_chapter_no: 1,
                chapters_with_body: vec![1],
                max_item_judge_rounds: MAX_ITEM_JUDGE_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::SetChapterAndNudge {
                    chapter_no: 1,
                    ..
                }
            ),
            "got {step:?}"
        );
    }

    #[test]
    fn parse_chapter_nos_range_list_and_chinese() {
        assert_eq!(parse_chapter_nos_from_text("审计第4-6章爽点"), vec![4, 5, 6]);
        assert_eq!(parse_chapter_nos_from_text("复审第4～6章修订稿"), vec![4, 5, 6]);
        assert_eq!(parse_chapter_nos_from_text("审计第4、5、6章"), vec![4, 5, 6]);
        assert_eq!(parse_chapter_nos_from_text("4、5、6章内容"), vec![4, 5, 6]);
        assert_eq!(parse_chapter_no_from_text("修订第四章正文"), Some(4));
        assert_eq!(parse_chapter_no_from_text("审计第二章正文"), Some(2));
        assert_eq!(parse_chapter_no_from_text("审计第2章"), Some(2));
        assert_eq!(parse_chapter_no_from_text("# 第 2 章审计"), Some(2));
    }

    #[test]
    fn body_audit_targets_written_chapter_not_advanced_pointer() {
        let snap = DomainSnapshot {
            current_chapter_no: 11, // 指针已远超
            chapters_with_body: vec![1, 2, 10],
            ..Default::default()
        };
        // 中文「第二章」须解析为 2，不得回退到 latest=10
        let item = pending_item("4", "审计第二章正文", "body.audit", None);
        assert_eq!(snap.body_audit_target_chapter(&item), 2);
        assert_eq!(
            snap.body_audit_target_chapter(&pending_item(
                "1",
                "审计第4-6章爽点与文风",
                "body.audit",
                None
            )),
            4,
            "区间取首章"
        );

        let with_no = pending_item("5", "审计正文", "body.audit", Some(2));
        assert_eq!(snap.body_audit_target_chapter(&with_no), 2);

        let mut g = ThreadGoal::new_active("写审第2章", 2, xujing_core::GoalConfirm::Assist);
        g.phase = GoalPhase::Executing;
        g.items = vec![
            GoalPlanItem {
                status: GoalItemStatus::Done,
                evidence: "ok".into(),
                ..pending_item("3", "写第2章", "body.set_chapter", Some(2))
            },
            pending_item("4", "审计第2章", "body.audit", Some(2)),
        ];
        let snap2 = DomainSnapshot {
            current_chapter_no: 3,
            chapters_with_body: vec![1, 2],
            ..Default::default()
        };
        let step = plan_next(&g, &snap2);
        match step {
            PlanStep::ForceAudit {
                tool_name,
                chapter_no,
                ..
            } => {
                assert_eq!(tool_name, "body_audit");
                assert_eq!(chapter_no, Some(2));
            }
            other => panic!("expected ForceAudit ch2, got {other:?}"),
        }
    }

    #[test]
    fn chapter_body_audited_ignores_global_done_and_pointer() {
        // 回归：指针在 9 且全局 body_audit_done，但 audited 仅含 8 → 第9章未审
        let snap = DomainSnapshot {
            current_chapter_no: 9,
            body_audit_done: true,
            body_audited_chapters: vec![8],
            body_audit_lights: vec![(8, "yellow".into())],
            chapters_with_body: vec![8, 9],
            ..Default::default()
        };
        assert!(!snap.chapter_body_audited(9));
        assert!(snap.chapter_body_audited(8));

        let snap_ok = DomainSnapshot {
            current_chapter_no: 9,
            body_audit_done: true,
            body_audited_chapters: vec![8, 9],
            body_audit_lights: vec![(8, "yellow".into()), (9, "green".into())],
            ..Default::default()
        };
        assert!(snap_ok.chapter_body_audited(9));
    }

    #[test]
    fn body_audit_fix_only_for_that_chapter_red() {
        // 他章黄灯不影响本项：第9章未入 audited → ForceAudit，不因全局/他章灯色去修
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("9", "审计第9章", "body.audit", Some(9));
        item.thread = Some("body".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                body_audited_chapters: vec![8],
                body_audit_lights: vec![(8, "yellow".into())],
                body_audit_done: true,
                body_audit_red: false,
                chapters_with_body: vec![8, 9],
                current_chapter_no: 9,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step,
                PlanStep::ForceAudit {
                    chapter_no: Some(9),
                    ..
                }
            ),
            "got {step:?}"
        );

        // 本项章红灯 → 修补
        let step_fix = plan_next(
            &g,
            &DomainSnapshot {
                body_audited_chapters: vec![9],
                body_audit_lights: vec![(9, "red".into())],
                chapters_with_body: vec![9],
                current_chapter_no: 9,
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        assert!(
            matches!(
                step_fix,
                PlanStep::SetChapterAndNudge {
                    chapter_no: 9,
                    audit_fix: true,
                    ..
                }
            ),
            "got {step_fix:?}"
        );
    }

    #[test]
    fn infer_audit_mode_by_intent() {
        // 推进正文 → minimal
        assert_eq!(infer_audit_mode("连续写5章正文"), "minimal");
        assert_eq!(infer_audit_mode("开写前三章"), "minimal");
        assert_eq!(infer_audit_mode("写第3章并入库"), "minimal");
        assert_eq!(infer_audit_mode("推进正文到第十章"), "minimal");
        // 大纲/规划 → strict
        assert_eq!(infer_audit_mode("梳理前三章大纲"), "strict");
        assert_eq!(infer_audit_mode("重编大纲"), "strict");
        assert_eq!(infer_audit_mode("修订设定"), "strict");
        assert_eq!(infer_audit_mode("规划卷纲"), "strict");
        // 正文修订/重写（不涉大纲词）→ minimal：本 session 根因
        assert_eq!(infer_audit_mode("重新写一下1-3章"), "minimal");
        assert_eq!(infer_audit_mode("重写第三章"), "minimal");
        assert_eq!(infer_audit_mode("修改第2章正文"), "minimal");
        // 同时含大纲类词（编排/大纲）仍 strict
        assert_eq!(infer_audit_mode("重新编排第三章的内容"), "strict");
        assert_eq!(infer_audit_mode("重新编排第三章的大纲"), "strict");
        assert_eq!(infer_audit_mode("重写第三章并梳理大纲"), "strict");
        // 其它默认 strict
        assert_eq!(infer_audit_mode("随便写点"), "strict");
    }

    #[test]
    fn infer_audit_mode_creation_intents() {
        // 从零开书/创作/新书/建设定 → minimal（够开写即放行）
        assert_eq!(infer_audit_mode("从零写一本玄幻小说"), "minimal");
        assert_eq!(infer_audit_mode("开书：都市异能"), "minimal");
        assert_eq!(infer_audit_mode("创作一本悬疑"), "minimal");
        assert_eq!(infer_audit_mode("开新书"), "minimal");
        assert_eq!(infer_audit_mode("建设定"), "minimal");
        // 大纲/梳理/审计类仍 strict（即使含创作词）
        assert_eq!(infer_audit_mode("创作大纲"), "strict");
        assert_eq!(infer_audit_mode("修订设定"), "strict");
        assert_eq!(infer_audit_mode("梳理设定"), "strict");
    }

    #[test]
    fn effective_audit_mode_defaults_strict() {
        let snap = DomainSnapshot::default();
        assert_eq!(snap.effective_audit_mode(), "strict");
        let snap_min = DomainSnapshot {
            audit_mode: "minimal".into(),
            ..Default::default()
        };
        assert_eq!(snap_min.effective_audit_mode(), "minimal");
        let snap_other = DomainSnapshot {
            audit_mode: "bogus".into(),
            ..Default::default()
        };
        assert_eq!(snap_other.effective_audit_mode(), "strict");
    }

    #[test]
    fn force_audit_carries_audit_mode() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: false,
                audit_mode: "minimal".into(),
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        match step {
            PlanStep::ForceAudit { tool_name, mode, .. } => {
                assert_eq!(tool_name, "worldbuild_audit");
                assert_eq!(mode, "minimal");
            }
            other => panic!("expected ForceAudit, got {other:?}"),
        }
    }

    #[test]
    fn audit_fix_nudge_carries_audit_mode() {
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: true,
                worldbuild_audit_red: true,
                audit_mode: "minimal".into(),
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                ..Default::default()
            },
        );
        match step {
            PlanStep::SwitchAndNudge {
                audit_fix: true,
                mode,
                ..
            } => assert_eq!(mode, "minimal"),
            other => panic!("expected audit-fix SwitchAndNudge, got {other:?}"),
        }
    }

    #[test]
    fn audit_fix_stalled_skips_auto_nudge() {
        // 同一红项跨轮重复（stalled）→ 即使修补轮次未用尽也不再自动修补，直接 ForceAudit 转裁判
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: true,
                worldbuild_audit_red: true,
                audit_fix_rounds: vec![("2".into(), 1)],
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                audit_fix_stalled: true,
                ..Default::default()
            },
        );
        match step {
            PlanStep::ForceAudit { tool_name, .. } => {
                assert_eq!(tool_name, "worldbuild_audit");
            }
            other => panic!("expected ForceAudit (stalled), got {other:?}"),
        }
    }

    #[test]
    fn audit_fix_not_stalled_still_nudges() {
        // 未 stalled 且轮次未用尽 → 照常派修补轮
        let mut g = base_goal();
        g.phase = GoalPhase::Executing;
        let mut item = pending_item("2", "审计世界观", "worldbuild.audit", None);
        item.thread = Some("worldbuild".into());
        g.items = vec![item];
        let step = plan_next(
            &g,
            &DomainSnapshot {
                worldbuild_status: "complete".into(),
                worldbuild_audit_done: true,
                worldbuild_audit_red: true,
                audit_fix_rounds: vec![("2".into(), 1)],
                max_audit_fix_rounds: MAX_AUDIT_FIX_ROUNDS,
                audit_fix_stalled: false,
                ..Default::default()
            },
        );
        match step {
            PlanStep::SwitchAndNudge {
                audit_fix: true, ..
            } => {}
            other => panic!("expected audit-fix SwitchAndNudge (not stalled), got {other:?}"),
        }
    }
}
