//! execute
use super::*;


pub fn execute_item(goal: &ThreadGoal, item: &GoalPlanItem, snap: &DomainSnapshot) -> PlanStep {
    let Some(cap) = CapabilityId::parse(&item.capability) else {
        return PlanStep::Halt {
            reason: format!("计划项 {} 未知 capability {}", item.id, item.capability),
        };
    };
    let id = item.id.clone();
    match cap {
        CapabilityId::WorldbuildProgress => PlanStep::SwitchAndNudge {
            thread: "worldbuild".into(),
            domain: NudgeDomain::Worldbuild,
            item_id: id,
            audit_fix: false,
            mode: snap.effective_audit_mode().to_string(),
        },
        CapabilityId::WorldbuildAudit => {
            if !snap.worldbuild_audit_done {
                PlanStep::ForceAudit {
                    tool_name: "worldbuild_audit".into(),
                    thread: "worldbuild".into(),
                    item_id: id,
                    chapter_no: None,
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else if snap.worldbuild_audit_red && snap.audit_can_fix(&id) && !snap.audit_fix_stalled {
                PlanStep::SwitchAndNudge {
                    thread: "worldbuild".into(),
                    domain: NudgeDomain::Worldbuild,
                    item_id: id,
                    audit_fix: true,
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else {
                PlanStep::ForceAudit {
                    tool_name: "worldbuild_audit".into(),
                    thread: "worldbuild".into(),
                    item_id: id,
                    chapter_no: None,
                    mode: snap.effective_audit_mode().to_string(),
                }
            }
        }
        CapabilityId::OutlineProgress => {
            let revise = goal_wants_revision(goal, item);
            let domain = if item.title.contains("冻结")
                || (snap.outline_required_complete
                    && !revise
                    && !goal.skip_generative_outline)
            {
                NudgeDomain::OutlineFreeze
            } else {
                // 修订/仿写/蓝本：继续推进改写，勿因旧交付线跳到冻结
                NudgeDomain::Outline
            };
            PlanStep::SwitchAndNudge {
                thread: "outline".into(),
                domain,
                item_id: id,
                audit_fix: false,
                mode: snap.effective_audit_mode().to_string(),
            }
        }
        CapabilityId::OutlineAudit => {
            if !snap.outline_audit_done {
                PlanStep::ForceAudit {
                    tool_name: "outline_audit".into(),
                    thread: "outline".into(),
                    item_id: id,
                    chapter_no: None,
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else if snap.outline_audit_red && snap.audit_can_fix(&id) && !snap.audit_fix_stalled {
                PlanStep::SwitchAndNudge {
                    thread: "outline".into(),
                    domain: NudgeDomain::Outline,
                    item_id: id,
                    audit_fix: true,
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else {
                PlanStep::ForceAudit {
                    tool_name: "outline_audit".into(),
                    thread: "outline".into(),
                    item_id: id,
                    chapter_no: None,
                    mode: snap.effective_audit_mode().to_string(),
                }
            }
        }
        CapabilityId::BodySetChapter | CapabilityId::WritingProgress => {
            let ch = item
                .chapter_no
                .unwrap_or_else(|| snap.current_chapter_no.max(1));
            PlanStep::SetChapterAndNudge {
                chapter_no: ch,
                item_id: id,
                audit_fix: false,
                mode: snap.effective_audit_mode().to_string(),
            }
        }
        CapabilityId::DriveChapter => {
            let ch = item
                .chapter_no
                .unwrap_or_else(|| snap.current_chapter_no.max(1));
            // 幂等守卫：该章已有正文且用户未要求改稿/强执行 → 直接标记完成，阻断重派重复生成
            if snap.chapter_has_body(ch)
                && !goal_wants_revision(goal, item)
                && !snap.force_reexec(&item.id)
            {
                PlanStep::MarkItemDone {
                    id,
                    evidence: format!("第{ch}章已有正文，跳过"),
                }
            } else {
                PlanStep::SetChapterAndDriveNudge {
                    chapter_no: ch,
                    item_id: id,
                }
            }
        }
        CapabilityId::BodyAudit => {
            let ch = snap.body_audit_target_chapter(item);
            let audited = snap.chapter_body_audited(ch);
            if !audited {
                PlanStep::ForceAudit {
                    tool_name: "body_audit".into(),
                    thread: "body".into(),
                    item_id: id,
                    chapter_no: Some(ch),
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else if snap.chapter_body_audit_red(ch) && snap.audit_can_fix(&id) {
                PlanStep::SetChapterAndNudge {
                    chapter_no: ch,
                    item_id: id,
                    audit_fix: true,
                    mode: snap.effective_audit_mode().to_string(),
                }
            } else {
                PlanStep::ForceAudit {
                    tool_name: "body_audit".into(),
                    thread: "body".into(),
                    item_id: id,
                    chapter_no: Some(ch),
                    mode: snap.effective_audit_mode().to_string(),
                }
            }
        }
        CapabilityId::ExtractRun => PlanStep::Halt {
            reason: format!(
                "计划项 {}：Goal 不再调用提取/逆向。请人手 /extract run custom <文件> --brief \"意图\"（或 /extract reverse …）",
                item.id
            ),
        },
        CapabilityId::TurnNudge => {
            let thread = item
                .thread
                .clone()
                .unwrap_or_else(|| "main".into());
            let revise = goal_wants_revision(goal, item);
            let domain = match thread.as_str() {
                "worldbuild" => NudgeDomain::Worldbuild,
                "outline" if item.title.contains("冻结") => NudgeDomain::OutlineFreeze,
                "outline" => {
                    if snap.outline_required_complete
                        && !revise
                        && !goal.skip_generative_outline
                    {
                        NudgeDomain::OutlineFreeze
                    } else {
                        NudgeDomain::Outline
                    }
                }
                "body" | "polish" => {
                    let ch = item
                        .chapter_no
                        .unwrap_or_else(|| snap.current_chapter_no.max(1));
                    return PlanStep::SetChapterAndNudge {
                        chapter_no: ch,
                        item_id: id,
                        audit_fix: false,
                        mode: snap.effective_audit_mode().to_string(),
                    };
                }
                "drive" => {
                    let ch = item
                        .chapter_no
                        .unwrap_or_else(|| snap.current_chapter_no.max(1));
                    return PlanStep::SetChapterAndDriveNudge {
                        chapter_no: ch,
                        item_id: id,
                    };
                }
                _ => NudgeDomain::Outline,
            };
            PlanStep::SwitchAndNudge {
                thread,
                domain,
                item_id: id,
                audit_fix: false,
                mode: snap.effective_audit_mode().to_string(),
            }
        }
        CapabilityId::MaintainScan | CapabilityId::MaintainAudit => PlanStep::ForceAudit {
            tool_name: "maintain_audit".into(),
            thread: "maintain".into(),
            item_id: id,
            chapter_no: None,
            mode: snap.effective_audit_mode().to_string(),
        },
        CapabilityId::EditorAudit => PlanStep::ForceAudit {
            tool_name: "editor_audit".into(),
            thread: "editor".into(),
            item_id: id,
            chapter_no: None,
            mode: snap.effective_audit_mode().to_string(),
        },
        CapabilityId::ThreadSwitch => {
            let thread = item.thread.clone().unwrap_or_else(|| "main".into());
            PlanStep::SwitchAndNudge {
                thread,
                domain: NudgeDomain::Outline,
                item_id: id,
                audit_fix: false,
                mode: snap.effective_audit_mode().to_string(),
            }
        }
        CapabilityId::GateWriteback => PlanStep::MarkItemDone {
            id,
            evidence: "写库门闩由上层处理".into(),
        },
    }
}
