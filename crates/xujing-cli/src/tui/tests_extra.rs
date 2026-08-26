//! TUI 单元测试（不计大文件硬顶）。
use super::*;

#[cfg(test)]
mod craft_check_tests {
    use super::{split_craft_check_narrative, LineKind, CRAFT_CHECK_END, CRAFT_CHECK_START};

    #[test]
    fn split_extracts_leading_craft_block() {
        let raw = format!(
            "{CRAFT_CHECK_START}\n文风：已落实 — 冷峻\n抗AI：已落实 — 无套话\n{CRAFT_CHECK_END}\n\n【正文】\ntitle: 试\n---\n正文内容\n【正文结束】"
        );
        let parts = split_craft_check_narrative(&raw);
        assert_eq!(parts.len(), 2);
        assert!(matches!(parts[0].0, LineKind::CraftCheck));
        assert!(parts[0].1.contains("文风：已落实"));
        assert!(parts[0].1.contains(CRAFT_CHECK_END));
        assert!(matches!(parts[1].0, LineKind::Narrative));
        assert!(parts[1].1.contains("【正文】"));
        assert!(!parts[1].1.contains(CRAFT_CHECK_START));
    }

    #[test]
    fn split_keeps_whole_when_incomplete() {
        let raw = format!("{CRAFT_CHECK_START}\n文风：部分 — 写到一半");
        let parts = split_craft_check_narrative(&raw);
        assert_eq!(parts.len(), 1);
        assert!(matches!(parts[0].0, LineKind::Narrative));
    }

    #[test]
    fn split_ignores_craft_not_at_front() {
        let raw = format!("前言\n{CRAFT_CHECK_START}\nx\n{CRAFT_CHECK_END}\n后");
        let parts = split_craft_check_narrative(&raw);
        assert_eq!(parts.len(), 1);
        assert!(matches!(parts[0].0, LineKind::Narrative));
    }
}

#[cfg(test)]
mod thinking_panel_tests {
    use super::{
        clamp_thinking_scroll, thinking_panel_width, thinking_scroll_by, ThinkingPanel,
    };

    #[test]
    fn clamp_scroll_never_exceeds_max() {
        assert_eq!(clamp_thinking_scroll(0, 5), 0);
        assert_eq!(clamp_thinking_scroll(3, 5), 3);
        assert_eq!(clamp_thinking_scroll(9, 5), 5);
    }

    #[test]
    fn panel_width_capped_and_hidden_when_narrow() {
        assert_eq!(thinking_panel_width(20), 0);
        let w = thinking_panel_width(120);
        assert!(w <= 42);
        assert!(w >= 12);
        assert!(w <= 120 - 16);
    }

    #[test]
    fn scroll_by_untoggles_follow_until_bottom() {
        let mut panel = ThinkingPanel {
            follow_bottom: true,
            stream_to_chat: true,
            ..ThinkingPanel::default()
        };
        thinking_scroll_by(-2, &mut panel, 10);
        assert!(!panel.follow_bottom);
        assert_eq!(panel.scroll, 0);
        thinking_scroll_by(20, &mut panel, 10);
        assert!(panel.follow_bottom);
        assert_eq!(panel.scroll, 10);
    }
}

#[cfg(test)]
mod goal_dock_tests {
    use super::{goal_dock_height, render_goal_dock_lines, GOAL_DOCK_MAX_ITEMS};
    use xujing_core::{GoalConfirm, GoalItemStatus, GoalPlanItem, GoalStatus, ThreadGoal};

    fn sample_goal(n_items: usize) -> ThreadGoal {
        let mut g = ThreadGoal::new_active("连续写两章", 2, GoalConfirm::Unattended);
        g.status = GoalStatus::Active;
        for i in 0..n_items {
            g.items.push(GoalPlanItem {
                id: format!("{}", i + 1),
                title: format!("项{}", i + 1),
                capability: "body.set_chapter".into(),
                thread: Some("body".into()),
                chapter_no: Some((i + 1) as i64),
                extract_kind: None,
                extract_source: None,
                max_chapters: None,
                brief: None,
                status: if i == 0 {
                    GoalItemStatus::Done
                } else {
                    GoalItemStatus::Pending
                },
                evidence: String::new(),
                judge_rounds: 0,
            });
        }
        g
    }

    #[test]
    fn height_zero_without_goal() {
        assert_eq!(goal_dock_height(None), 0);
    }

    #[test]
    fn height_includes_border_bar_and_items() {
        let g = sample_goal(2);
        // 2 border + 1 bar + 2 items
        assert_eq!(goal_dock_height(Some(&g)), 5);
    }

    #[test]
    fn render_caps_visible_items() {
        let g = sample_goal(GOAL_DOCK_MAX_ITEMS + 3);
        let lines = render_goal_dock_lines(&g, 0, 40);
        // 1 progress + up to 4 body rows
        assert!(lines.len() <= 1 + GOAL_DOCK_MAX_ITEMS);
        assert!(lines.iter().any(|l| {
            l.spans
                .iter()
                .any(|s| s.content.contains('…') || s.content.contains('+'))
        }));
    }
}

#[cfg(test)]
mod audit_report_red_tests {
    use super::{
        audit_report_is_green, audit_report_is_red, audit_report_light, override_audit_item_done_verdict,
        AuditLight,
    };

    #[test]
    fn fixed_footer_red() {
        assert!(audit_report_is_red("…\n总评：红灯\n"));
        assert!(!audit_report_is_red("…\n总评：绿灯\n"));
        assert!(!audit_report_is_red("…\n总评：黄灯\n"));
        assert!(audit_report_is_green("…\n总评：绿灯\n"));
        assert!(!audit_report_is_green("…\n总评：黄灯\n"));
    }

    #[test]
    fn lamp_red_heuristic() {
        assert!(audit_report_is_red(
            "### [structure_layers] 结构完整性（lamp=red）\n**审计结果：不通过**\n"
        ));
    }

    #[test]
    fn fixed_green_wins_over_lamp_noise() {
        // 有固定总评绿灯时，不以中间 lamp=red 误判（以文末总评为准）
        let r = "### x（lamp=red）\n总评：绿灯\n";
        assert!(!audit_report_is_red(r));
        assert!(audit_report_is_green(r));
    }

    #[test]
    fn last_summary_wins_over_mid_noise() {
        // 文中噪声「总评：红灯」+ 文末「总评：绿灯」→ 取最后一条
        let r = "摘录讨论：总评：红灯 是旧说法\n总评：绿灯\n";
        assert!(!audit_report_is_red(r));
        assert!(audit_report_is_green(r));
        assert!(matches!(
            audit_report_light(r),
            Some(AuditLight::Green)
        ));
    }

    #[test]
    fn no_formal_footer_is_none() {
        assert!(audit_report_light("灯：🟢\nAI味红灯项很多").is_none());
        assert!(audit_report_light("### [x] 绿灯\n依据：…").is_none());
        assert!(matches!(
            audit_report_light("总评：黄灯\n"),
            Some(AuditLight::Yellow)
        ));
    }

    #[test]
    fn override_blocks_red_and_none() {
        let mut done = true;
        let mut retry = false;
        let n =
            override_audit_item_done_verdict(&mut done, &mut retry, "red", true, false, false);
        assert!(!done);
        assert!(retry);
        assert!(n.is_some());

        done = true;
        retry = false;
        let n =
            override_audit_item_done_verdict(&mut done, &mut retry, "none", true, false, false);
        assert!(!done);
        assert!(retry);
        assert!(n.is_some());

        done = true;
        retry = false;
        assert!(
            override_audit_item_done_verdict(&mut done, &mut retry, "yellow", true, false, false)
                .is_none()
        );
        assert!(done);
    }

    #[test]
    fn override_exhaust_pause_vs_auto_accept() {
        let mut done = true;
        let mut retry = true;
        let n =
            override_audit_item_done_verdict(&mut done, &mut retry, "red", false, false, false);
        assert!(!done);
        assert!(!retry);
        assert!(n.unwrap().contains("须用户介入"));

        done = false;
        retry = true;
        let n =
            override_audit_item_done_verdict(&mut done, &mut retry, "red", false, true, false);
        assert!(done);
        assert!(!retry);
        assert!(n.unwrap().contains("默认采纳"));

        // Unattended 且仅文风类红 → 采纳
        done = false;
        retry = true;
        let n =
            override_audit_item_done_verdict(&mut done, &mut retry, "red", false, false, true);
        assert!(done);
        assert!(!retry);
        assert!(n.unwrap().contains("文风类"));
    }
}

#[cfg(test)]
mod visible_chat_slice_tests {
    use super::visible_chat_slice;

    #[test]
    fn empty_lines_slice_is_empty() {
        assert_eq!(visible_chat_slice(&[0], 0, 10), (0, 0, 0));
    }

    #[test]
    fn start_of_chat_slices_from_first_line() {
        // 3 条聊天行，软折行数 2/3/4，前缀和 [0, 2, 5, 9]
        let prefix = [0, 2, 5, 9];
        assert_eq!(visible_chat_slice(&prefix, 0, 4), (0, 2, 0));
    }

    #[test]
    fn mid_chat_offsets_into_line() {
        let prefix = [0, 2, 5, 9];
        assert_eq!(visible_chat_slice(&prefix, 3, 4), (1, 3, 1));
    }

    #[test]
    fn bottom_aligned_renders_last_lines_only() {
        let prefix = [0, 2, 5, 9];
        assert_eq!(visible_chat_slice(&prefix, 5, 4), (2, 3, 0));
    }

    #[test]
    fn tall_viewport_slices_whole_chat() {
        let prefix = [0, 2, 5, 9];
        assert_eq!(visible_chat_slice(&prefix, 0, 20), (0, 3, 0));
    }

    #[test]
    fn overscroll_stays_in_bounds() {
        // 正常会被 clamp，但函数本身也必须安全
        let prefix = [0, 2, 5, 9];
        assert_eq!(visible_chat_slice(&prefix, 20, 4), (2, 3, 15));
    }
}

#[cfg(test)]
mod audit_waiting_tests {
    use super::{tick_audit_waiting, ChatLine, LineKind};

    fn waiting_count(lines: &[ChatLine]) -> usize {
        lines
            .iter()
            .filter(|l| {
                matches!(l.kind, LineKind::System)
                    && l.text.starts_with("正在执行 ")
                    && l.text.contains('…')
            })
            .count()
    }

    #[test]
    fn tick_updates_in_place_despite_preview_tail() {
        let mut lines = vec![
            ChatLine::new(LineKind::System, "正在执行 outline_audit…".into()),
            ChatLine::new(LineKind::ExtractPreview, "### 1. 绿灯".into()),
        ];
        tick_audit_waiting(&mut lines, "outline_audit", 0, None);
        tick_audit_waiting(&mut lines, "outline_audit", 2, None);
        assert_eq!(waiting_count(&lines), 1);
        assert!(lines.iter().any(|l| matches!(l.kind, LineKind::ExtractPreview)));
        assert!(lines
            .iter()
            .any(|l| l.text.contains("outline_audit") && l.text.contains("请稍候")));
    }

    #[test]
    fn tick_dedupes_proliferated_waiting_rows() {
        let mut lines = vec![
            ChatLine::new(
                LineKind::System,
                "正在执行 outline_audit… ⠋ 请稍候（Esc 取消等待）".into(),
            ),
            ChatLine::new(LineKind::ExtractPreview, "预览".into()),
            ChatLine::new(
                LineKind::System,
                "正在执行 outline_audit… ⠙ 请稍候（Esc 取消等待）".into(),
            ),
        ];
        tick_audit_waiting(&mut lines, "outline_audit", 4, None);
        assert_eq!(waiting_count(&lines), 1);
    }

    #[test]
    fn compact_stage_uses_single_activity_line() {
        use super::{tick_audit_waiting, LineKind};
        let mut lines = vec![ChatLine::new(
            LineKind::System,
            "正在执行 body_audit…".into(),
        )];
        tick_audit_waiting(&mut lines, "body_audit", 1, Some("审计 · 评分"));
        assert_eq!(
            lines
                .iter()
                .filter(|l| matches!(l.kind, LineKind::Thinking))
                .count(),
            1
        );
        assert!(!lines.iter().any(|l| {
            matches!(l.kind, LineKind::System)
                && l.text.starts_with("正在执行 ")
                && l.text.contains('…')
        }));
        assert!(lines
            .iter()
            .any(|l| l.text.contains("body_audit") && l.text.contains("审计 · 评分")));
    }
}

#[cfg(test)]
mod extract_strip_tests {
    use super::{
        parse_extract_run_args, parse_gc_run_args, strip_extract_max_chunks, strip_gc_slice_flags,
        GcRunTarget,
    };
    use xujing_craft::ExtractUnitMode;
    use xujing_core::CraftExtractKind;
    use xujing_craft::ExtractSlice;

    fn domain_of(t: GcRunTarget) -> CraftExtractKind {
        match t {
            GcRunTarget::Domain(k) => k,
            GcRunTarget::All => panic!("expected domain"),
        }
    }

    #[test]
    fn strips_chunks_chapters_brief() {
        let (rest, chunks, chapters, brief, imply) = strip_extract_max_chunks(
            "custom novel.txt --chapters=3 --chunks=2 --brief \"对话节奏\"",
        )
        .unwrap();
        assert_eq!(rest, "custom novel.txt");
        assert_eq!(chunks, Some(ExtractSlice::first(2)));
        assert_eq!(chapters, Some(ExtractSlice::first(3)));
        assert_eq!(brief.as_deref(), Some("对话节奏"));
        assert!(!imply);
    }

    #[test]
    fn brief_equals_form() {
        let (rest, _, chapters, brief, _) =
            strip_extract_max_chunks("file.txt --brief=人物弧光 --chapters=5").unwrap();
        assert_eq!(rest, "file.txt");
        assert_eq!(chapters, Some(ExtractSlice::first(5)));
        assert_eq!(brief.as_deref(), Some("人物弧光"));
    }

    #[test]
    fn custom_alias_implies_kind() {
        let (kind, file, _, _, brief) =
            parse_extract_run_args("novel.txt --custom=对话节奏").unwrap();
        assert_eq!(kind, CraftExtractKind::Custom);
        assert_eq!(file, "novel.txt");
        assert_eq!(brief.as_deref(), Some("对话节奏"));
    }

    #[test]
    fn brief_wins_over_custom() {
        let (_, _, _, brief, imply) =
            strip_extract_max_chunks("f.txt --custom=次要 --brief \"主要\"").unwrap();
        assert_eq!(brief.as_deref(), Some("主要"));
        assert!(imply);
    }

    #[test]
    fn paragraph_effect_kind_not_treated_as_filename() {
        let (kind, file, chunks, chapters, _) =
            parse_extract_run_args("paragraph_effect 我真不是邪神走狗.txt --chapters=1")
                .unwrap();
        assert_eq!(kind, CraftExtractKind::ParagraphEffect);
        assert_eq!(file, "我真不是邪神走狗.txt");
        assert_eq!(chapters, Some(ExtractSlice::first(1)));
        assert!(chunks.is_none());

        let (kind2, file2, _, _, _) = parse_extract_run_args("pe novel.txt").unwrap();
        assert_eq!(kind2, CraftExtractKind::ParagraphEffect);
        assert_eq!(file2, "novel.txt");

        let (kind3, file3, _, _, _) = parse_extract_run_args("段效 novel.txt").unwrap();
        assert_eq!(kind3, CraftExtractKind::ParagraphEffect);
        assert_eq!(file3, "novel.txt");
    }

    #[test]
    fn chapters_range_syntax() {
        let (rest, chunks, chapters, _, _) =
            strip_extract_max_chunks("pe novel.txt --chapters=2-5 --chunks=3-10").unwrap();
        assert_eq!(rest, "pe novel.txt");
        assert_eq!(chapters, Some(ExtractSlice::range(2, 5)));
        assert_eq!(chunks, Some(ExtractSlice::range(3, 10)));

        let (_, _, chapters2, _, _) =
            strip_extract_max_chunks("f.txt --chapters=2-").unwrap();
        assert_eq!(chapters2, Some(ExtractSlice::from_only(2)));

        assert!(strip_extract_max_chunks("f.txt --chapters=5-2").is_err());
        assert!(strip_extract_max_chunks("f.txt --chunks=0").is_err());
    }

    #[test]
    fn gc_chapter_vs_chunk_mode() {
        let (rest, mode, chunks, chapters) =
            strip_gc_slice_flags("pe novel.txt --chapter=2-5").unwrap();
        assert_eq!(rest, "pe novel.txt");
        assert_eq!(mode, Some(ExtractUnitMode::Chapter));
        assert_eq!(chapters, Some(ExtractSlice::range(2, 5)));
        assert!(chunks.is_none());

        let (rest2, mode2, chunks2, chapters2) =
            strip_gc_slice_flags("novel.txt --chunk").unwrap();
        assert_eq!(rest2, "novel.txt");
        assert_eq!(mode2, Some(ExtractUnitMode::TokenChunk));
        assert!(chunks2.is_none());
        assert!(chapters2.is_none());

        let (_, mode3, chunks3, _) =
            strip_gc_slice_flags("--chunks=3 --co book.txt").unwrap();
        assert_eq!(mode3, Some(ExtractUnitMode::TokenChunk));
        assert_eq!(chunks3, Some(ExtractSlice::first(3)));

        assert!(strip_gc_slice_flags("f.txt --chapter --chunk").is_err());

        let (target, file, unit, max_c, max_ch, focus, parallel) =
            parse_gc_run_args("pe book.txt --chapter=1").unwrap();
        assert_eq!(domain_of(target), CraftExtractKind::ParagraphEffect);
        assert_eq!(file, "book.txt");
        assert_eq!(unit, ExtractUnitMode::Chapter);
        assert_eq!(max_ch, Some(ExtractSlice::first(1)));
        assert!(max_c.is_none());
        assert!(focus.is_none());
        assert!(!parallel);

        // 中文文件名 + 裸 --chunk / --chunks（截图复现）
        let (k, f, u, c, ch, _, _) =
            parse_gc_run_args("wv 诡秘之主.txt --chunk").unwrap();
        assert_eq!(domain_of(k), CraftExtractKind::Worldview);
        assert_eq!(f, "诡秘之主.txt");
        assert_eq!(u, ExtractUnitMode::TokenChunk);
        assert!(c.is_none());
        assert!(ch.is_none());

        let (k2, f2, u2, _, _, _, _) =
            parse_gc_run_args("wv 诡秘之主.txt --chunks").unwrap();
        assert_eq!(domain_of(k2), CraftExtractKind::Worldview);
        assert_eq!(f2, "诡秘之主.txt");
        assert_eq!(u2, ExtractUnitMode::TokenChunk);

        let (k3, f3, u3, _, _, _, _) =
            parse_gc_run_args("wv 诡秘之主.txt--chunk").unwrap();
        assert_eq!(domain_of(k3), CraftExtractKind::Worldview);
        assert_eq!(f3, "诡秘之主.txt");
        assert_eq!(u3, ExtractUnitMode::TokenChunk);

        // 人物案例 + 聚焦角色
        let (k4, f4, u4, _, _, focus4, _) =
            parse_gc_run_args("cc 修仙.txt --character 张羽").unwrap();
        assert_eq!(domain_of(k4), CraftExtractKind::CharacterCase);
        assert_eq!(f4, "修仙.txt");
        assert_eq!(u4, ExtractUnitMode::Chapter);
        assert_eq!(focus4.as_deref(), Some("张羽"));

        let (k5, f5, _, _, _, focus5, _) =
            parse_gc_run_args("cc 修仙.txt --character=李四").unwrap();
        assert_eq!(domain_of(k5), CraftExtractKind::CharacterCase);
        assert_eq!(f5, "修仙.txt");
        assert_eq!(focus5.as_deref(), Some("李四"));

        // --character 与切片可并存
        let (k6, f6, u6, _, _, focus6, _) =
            parse_gc_run_args("cc 修仙.txt --character 王五 --chapters=1-3").unwrap();
        assert_eq!(domain_of(k6), CraftExtractKind::CharacterCase);
        assert_eq!(f6, "修仙.txt");
        assert_eq!(u6, ExtractUnitMode::Chapter);
        assert_eq!(focus6.as_deref(), Some("王五"));

        // 卷纲技法别名 vo / 卷纲
        let (k7, f7, u7, _, _, _, _) = parse_gc_run_args("vo 遮天.txt --chunk").unwrap();
        assert_eq!(domain_of(k7), CraftExtractKind::VolumeOutline);
        assert_eq!(f7, "遮天.txt");
        assert_eq!(u7, ExtractUnitMode::TokenChunk);

        let (k8, f8, _, _, _, _, _) = parse_gc_run_args("卷纲 遮天.txt").unwrap();
        assert_eq!(domain_of(k8), CraftExtractKind::VolumeOutline);
        assert_eq!(f8, "遮天.txt");

        // 文风技法 / 伏笔技法
        let (k9, f9, _, _, _, _, _) = parse_gc_run_args("ws 凡人.txt --chunk").unwrap();
        assert_eq!(domain_of(k9), CraftExtractKind::WritingStyleCase);
        assert_eq!(f9, "凡人.txt");

        let (k10, f10, _, _, _, _, _) = parse_gc_run_args("文风 凡人.txt").unwrap();
        assert_eq!(domain_of(k10), CraftExtractKind::WritingStyleCase);
        assert_eq!(f10, "凡人.txt");

        let (k11, f11, u11, _, _, _, _) = parse_gc_run_args("fh 遮天.txt --chapter").unwrap();
        assert_eq!(domain_of(k11), CraftExtractKind::Foreshadowing);
        assert_eq!(f11, "遮天.txt");
        assert_eq!(u11, ExtractUnitMode::Chapter);

        let (k12, f12, _, _, _, _, _) = parse_gc_run_args("伏笔 遮天.txt").unwrap();
        assert_eq!(domain_of(k12), CraftExtractKind::Foreshadowing);
        assert_eq!(f12, "遮天.txt");

        let (k13, f13, u13, _, _, _, _) = parse_gc_run_args("pl 遮天.txt --chunk").unwrap();
        assert_eq!(domain_of(k13), CraftExtractKind::PlotLoop);
        assert_eq!(f13, "遮天.txt");
        assert_eq!(u13, ExtractUnitMode::TokenChunk);

        let (k14, f14, _, _, _, _, _) = parse_gc_run_args("剧情循环 遮天.txt").unwrap();
        assert_eq!(domain_of(k14), CraftExtractKind::PlotLoop);
        assert_eq!(f14, "遮天.txt");

        // 全量：默认 chunk + 默认并行；--sequential 顺序
        let (t_all, f_all, u_all, _, _, _, p_all) =
            parse_gc_run_args("all 凡人.txt --parallel").unwrap();
        assert_eq!(t_all, GcRunTarget::All);
        assert_eq!(f_all, "凡人.txt");
        assert_eq!(u_all, ExtractUnitMode::TokenChunk);
        assert!(p_all);

        let (t_def, _, _, _, _, _, p_def) = parse_gc_run_args("all book.txt").unwrap();
        assert_eq!(t_def, GcRunTarget::All);
        assert!(p_def, "all 默认并行");

        let (t_all2, _, u_all2, _, _, _, p2) =
            parse_gc_run_args("全部 book.txt --chapter --sequential").unwrap();
        assert_eq!(t_all2, GcRunTarget::All);
        assert_eq!(u_all2, ExtractUnitMode::Chapter);
        assert!(!p2);
    }
}

#[cfg(test)]
mod goal_resume_quota_tests {
    use super::reset_goal_continue_quotas_inner;
    use xujing_core::{
        GoalConfirm, GoalItemStatus, GoalPhase, GoalPlanItem, GoalStatus, ThreadGoal,
    };

    fn sample_item(id: &str, status: GoalItemStatus, judge_rounds: u32) -> GoalPlanItem {
        GoalPlanItem {
            id: id.into(),
            title: format!("项{id}"),
            capability: "worldbuild.audit".into(),
            thread: Some("worldbuild".into()),
            chapter_no: None,
            extract_kind: None,
            extract_source: None,
            max_chapters: None,
            brief: None,
            status,
            evidence: String::new(),
            judge_rounds,
        }
    }

    #[test]
    fn reset_clears_fix_delivery_and_pending_judge_rounds() {
        let mut audit_fix = vec![("4".into(), 2u32)];
        let mut delivery = vec![("2".into(), 2u32)];
        let mut hint = Some("交付失败".into());
        let mut invalid = vec![("4".into(), 2u32)];
        let mut suppress = true;
        let mut stalled = true;
        let mut goal = ThreadGoal::new_active("测 resume 配额", 0, GoalConfirm::Unattended);
        goal.status = GoalStatus::Paused;
        goal.phase = GoalPhase::Executing;
        goal.items = vec![
            sample_item("1", GoalItemStatus::Done, 2),
            sample_item("4", GoalItemStatus::Pending, 2),
        ];

        reset_goal_continue_quotas_inner(
            &mut audit_fix,
            &mut delivery,
            &mut hint,
            &mut invalid,
            &mut suppress,
            &mut stalled,
            Some(&mut goal),
        );

        assert!(audit_fix.is_empty());
        assert!(delivery.is_empty());
        assert!(hint.is_none());
        assert!(invalid.is_empty());
        assert!(!suppress);
        assert!(!stalled);
        assert_eq!(goal.items[0].judge_rounds, 2, "已完成项裁判轮次不动");
        assert_eq!(goal.items[1].judge_rounds, 0, "未完成项裁判轮次清零");
        assert_eq!(goal.verify_rounds, 0);
    }

    #[test]
    fn reset_clears_verify_rounds_only_when_verifying() {
        let mut audit_fix = Vec::new();
        let mut delivery = Vec::new();
        let mut hint = None;
        let mut invalid = Vec::new();
        let mut suppress = false;
        let mut stalled = true;
        let mut goal = ThreadGoal::new_active("验收上限", 0, GoalConfirm::Unattended);
        goal.phase = GoalPhase::Verifying;
        goal.verify_rounds = 5;

        reset_goal_continue_quotas_inner(
            &mut audit_fix,
            &mut delivery,
            &mut hint,
            &mut invalid,
            &mut suppress,
            &mut stalled,
            Some(&mut goal),
        );
        assert_eq!(goal.verify_rounds, 0);
        assert!(!stalled, "resume 应清除修补未收敛旗");

        goal.phase = GoalPhase::Executing;
        goal.verify_rounds = 3;
        reset_goal_continue_quotas_inner(
            &mut audit_fix,
            &mut delivery,
            &mut hint,
            &mut invalid,
            &mut suppress,
            &mut stalled,
            Some(&mut goal),
        );
        assert_eq!(goal.verify_rounds, 3, "非 verifying 不清验收轮次");
    }
}

#[cfg(test)]
mod goal_slash_control_tests {
    use super::{goal_slash_control, GoalSlashControl};

    #[test]
    fn resume_with_trailing_continue_is_control() {
        assert_eq!(
            goal_slash_control("resume 继续"),
            Some(GoalSlashControl::Resume)
        );
        assert_eq!(
            goal_slash_control("RESUME"),
            Some(GoalSlashControl::Resume)
        );
        assert_eq!(
            goal_slash_control("resume"),
            Some(GoalSlashControl::Resume)
        );
        assert_eq!(
            goal_slash_control("pause 一下"),
            Some(GoalSlashControl::Pause)
        );
        assert_eq!(
            goal_slash_control("clear 全部"),
            Some(GoalSlashControl::Clear)
        );
        assert_eq!(
            goal_slash_control("status report"),
            Some(GoalSlashControl::Status)
        );
    }

    #[test]
    fn glued_or_real_objectives_are_not_control() {
        assert_eq!(goal_slash_control("resume写作"), None);
        assert_eq!(goal_slash_control("继续创作"), None);
        assert_eq!(goal_slash_control("审计第15章"), None);
        assert_eq!(goal_slash_control(""), None);
    }
}

#[cfg(test)]
mod body_audit_light_tests {
    use super::resolve_audit_light_for_item;

    #[test]
    fn body_audit_light_is_per_chapter() {
        let lights = vec![(8i64, "yellow".into()), (10i64, "green".into())];
        let audited = vec![8i64, 10];
        // 第9章未审 → none（即使全局语义上曾 done）
        assert_eq!(
            resolve_audit_light_for_item(
                "body.audit",
                false,
                false,
                false,
                false,
                false,
                false,
                9,
                &audited,
                &lights,
            ),
            "none"
        );
        assert_eq!(
            resolve_audit_light_for_item(
                "body.audit",
                false,
                false,
                false,
                false,
                false,
                false,
                8,
                &audited,
                &lights,
            ),
            "yellow"
        );
        assert_eq!(
            resolve_audit_light_for_item(
                "body.audit",
                false,
                false,
                false,
                false,
                false,
                false,
                10,
                &audited,
                &lights,
            ),
            "green"
        );
    }
}

#[cfg(test)]
mod goal_fix_tests {
    use super::{body_ai_smell_red, extract_audit_yellow_hints, skip_hint_matches_domain};
    use xujing_agent::NudgeDomain;

    #[test]
    fn ai_smell_segment_red_detected() {
        let report = "\
第 15 章审计
- [chapter_three] 章纲三要素兑现 / 灯色：绿
- [ai_smell] AI味/降AI率检测 · 灯色：红
  判定：未通过。套话超标。
- [reader_explain] 读者解释 / 灯色：黄";
        assert!(body_ai_smell_red(report));
    }

    #[test]
    fn ai_smell_segment_yellow_not_red() {
        let report = "\
- [ai_smell] AI味/降AI率检测 · 灯色：黄
  判定：局部可改浅。";
        assert!(!body_ai_smell_red(report));
    }

    #[test]
    fn ai_smell_absent_not_red() {
        let report = "- [reader_explain] 读者解释 / 灯色：绿";
        assert!(!body_ai_smell_red(report));
    }

    #[test]
    fn ai_smell_red_mid_utf8_boundary_no_panic() {
        // 旧实现 tail.len().min(600) 按字节截断，中文填充使 600 落在「奏」中间会 panic。
        // 「灯色：红」放在前缀内（字节 < 600），truncation 只伤填充区。
        let pad = "奏".repeat(250);
        let report = format!("- [ai_smell] 灯色：红\n{pad}");
        assert!(body_ai_smell_red(&report));
    }

    #[test]
    fn yellow_hints_extract_only_direction_lines() {
        let report = "\
1. 维名：xxx / 灯色：黄
   证据：摘录
   改向：把单字答并入完整口语句
2. 维名：yyy / 灯色：绿
   改向：保持即可";
        let hints = extract_audit_yellow_hints(report);
        assert!(hints.contains("把单字答并入完整口语句"), "hints: {hints}");
        assert!(hints.contains("保持即可"), "hints: {hints}");
        assert!(!hints.contains("灯色"), "不应包含判定行：{hints}");
    }

    #[test]
    fn yellow_hints_truncated_800() {
        let long = format!("改向：{}", "乙".repeat(1000));
        let hints = extract_audit_yellow_hints(&long);
        assert!(hints.chars().count() <= 800);
    }

    #[test]
    fn skip_hints_domain_filtering() {
        let outline_hint = "跳过失败 outline_beat/upsert: chapter_id 无效";
        let body_hint = "跳过失败 chapter_body/upsert: body 过短";
        assert!(skip_hint_matches_domain(outline_hint, NudgeDomain::Outline));
        assert!(!skip_hint_matches_domain(outline_hint, NudgeDomain::Body));
        assert!(!skip_hint_matches_domain(body_hint, NudgeDomain::Outline));
        assert!(skip_hint_matches_domain(body_hint, NudgeDomain::Body));
        // 维护域横跨所有实体类型，跳过提示全量注入
        assert!(skip_hint_matches_domain(outline_hint, NudgeDomain::Maintain));
        assert!(skip_hint_matches_domain(body_hint, NudgeDomain::Maintain));
        // 无法解析 entity 前缀的保留给所有域
        assert!(skip_hint_matches_domain(
            "跳过未知动作 x/upsert: ?",
            NudgeDomain::Body
        ));
    }
}

#[cfg(test)]
mod goal_delivery_iron_tests {
    use super::{extract_chapter_body_from_write_blocks, goal_delivery_iron_violations};

    fn write_block(entity_body: &str) -> String {
        format!(
            "前言\n【本轮拟写入】\nentity: chapter_body\nchapter_no: 1\nbody: |\n  {}\nstatus: accepted\nword_count: 100\n【拟写入结束】",
            entity_body.replace('\n', "\n  ")
        )
    }

    #[test]
    fn extract_body_skips_trailing_fields() {
        let body_text = "她推开门，风裹着雨丝扑在脸上。她没急着进门，站在门槛外把伞收拢，抖掉水珠。廊下的灯亮着，照出门口一双湿漉漉的脚印。";
        let narrative = write_block(body_text);
        let body = extract_chapter_body_from_write_blocks(&narrative)
            .expect("should extract chapter_body");
        assert!(body.contains("推开门"));
        assert!(body.contains("湿漉漉的脚印"));
        assert!(!body.contains("status: accepted"), "不应混入尾部字段：{body}");
        assert!(!body.contains("word_count"), "不应混入尾部字段：{body}");
    }

    #[test]
    fn extract_ignores_non_chapter_entities() {
        let narrative = "【本轮拟写入】\nentity: character_state\nname: 林澈\nmood: 紧张\n【拟写入结束】";
        assert!(extract_chapter_body_from_write_blocks(narrative).is_none());
    }

    #[test]
    fn extract_returns_none_when_too_short() {
        let narrative = "【本轮拟写入】\nentity: chapter_body\nbody: |\n  太短了\n【拟写入结束】";
        assert!(extract_chapter_body_from_write_blocks(narrative).is_none());
    }

    #[test]
    fn iron_scan_flags_negation_then_affirm() {
        let body = "他不是在犹豫，是在害怕。\n她不是要放弃，是要换条路。\n这不是运气，是实力。\n他不是去送死，是去接应。";
        let narrative = write_block(body);
        let hint = goal_delivery_iron_violations(&narrative).expect("应检出先否后肯");
        assert!(hint.contains("先否后肯"));
        assert!(hint.contains("铁律"));
    }

    #[test]
    fn iron_scan_passes_clean_body() {
        let body_text = "她走到窗边，雨声很大。他低头检查枪膛，金属碰撞声清脆。两人都没有再说话。窗外闪电亮过，把墙上的影子拖得很长。";
        let narrative = write_block(body_text);
        assert!(goal_delivery_iron_violations(&narrative).is_none());
    }

    #[test]
    fn iron_scan_ignores_missing_write_block() {
        assert!(goal_delivery_iron_violations("只有正文，没有拟写入块").is_none());
    }
}

#[cfg(test)]
mod audit_red_style_only_tests {
    use super::{audit_red_is_style_only, body_ai_smell_red};

    #[test]
    fn all_style_red_is_style_only() {
        let report = "\
第 1 章审计
- [ai_smell] 灯色：红
  证据：先否后肯 1 处
- [style_taboo] 灯色：红
  证据：段末升华
总评：红灯";
        assert!(audit_red_is_style_only(report));
    }

    #[test]
    fn fact_red_is_not_style_only() {
        let report = "\
第 1 章审计
- [ai_smell] 灯色：红
  证据：先否后肯 1 处
- [world_consistency] 灯色：红
  证据：正文停在握门把而状态写已开门
总评：红灯";
        assert!(!audit_red_is_style_only(report));
    }

    #[test]
    fn no_parseable_red_line_is_conservative_false() {
        // 无法定位判红清单项 → 保守 false，绝不放行
        assert!(!audit_red_is_style_only("AI味重，比喻多，总评：红灯"));
        assert!(!audit_red_is_style_only(""));
    }

    #[test]
    fn green_or_absent_style_red_is_false() {
        // 无文风类红灯项 → false（style_red 必须为 true）
        let report = "\
- [ai_smell] 灯色：黄
- [style_taboo] 灯色：绿
总评：黄灯";
        assert!(!audit_red_is_style_only(report));
    }

    #[test]
    fn style_only_mid_utf8_boundary_no_panic() {
        // 旧实现 tail_from+600 按字节截断，中文填充使 end 落在「奏」中间会 panic。
        // 「灯色：红」放在前缀内（相对 tail_from 的偏移 < 600），truncation 只伤填充区。
        let pad = "奏".repeat(250);
        let report = format!("- [ai_smell] 灯色：红\n{pad}\n总评：红灯");
        assert!(audit_red_is_style_only(&report));
    }

    #[test]
    fn last_item_yellow_does_not_swallow_footer_red() {
        // 末项黄 + 文末总评红：不得因吞入「总评：红灯」误判 style_only / ai_smell 红
        let report = "\
- [ai_smell] 灯色：黄
  判定：局部可改。
- [reader_explain] 灯色：绿
总评：红灯";
        assert!(!body_ai_smell_red(report));
        assert!(!audit_red_is_style_only(report));
    }

    #[test]
    fn no_force_red_phrase_not_ai_smell_red() {
        let report = "\
- [ai_smell] AI味/降AI率检测 · 灯色：黄
  判定：minimal 档不强制红灯，列出可改项即可。
总评：黄灯";
        assert!(!body_ai_smell_red(report));
    }

    #[test]
    fn continuity_fact_red_blocks_style_only() {
        let report = "\
- [chapter_continuity] 灯色：红
  证据：上章 ending_hook 未回应
- [ai_smell] 灯色：绿
总评：红灯";
        assert!(!audit_red_is_style_only(report));
    }

    #[test]
    fn ai_smell_chapter_open_red_is_style_only() {
        let report = "\
- [chapter_continuity] 灯色：绿
- [ai_smell] 灯色：红
  证据：章首裸时间「第二天。」
总评：红灯";
        assert!(audit_red_is_style_only(report));
        assert!(body_ai_smell_red(report));
    }
}

#[cfg(test)]
mod drive_audit_gate_tests {
    use super::{
        audit_report_from_tool_summaries, audit_yellow_has_boundary_issue, drive_beats_audit_ok,
        drive_prose_audit_ok,
    };
    use xujing_agent::ToolCallSummary;

    fn summary(text: &str) -> ToolCallSummary {
        ToolCallSummary {
            text: text.to_string(),
            tool: None,
        }
    }

    fn summary_with_tool(text: &str, tool: &str) -> ToolCallSummary {
        ToolCallSummary {
            text: text.to_string(),
            tool: Some(tool.to_string()),
        }
    }

    #[test]
    fn audit_ok_green_and_style_yellow_pass() {
        let green = "【审计】\n总评：绿灯\n【审计结束】";
        // 纯文风黄灯（无边界项）仍可通过
        let yellow = "【审计】\n总评：黄灯\n【审计结束】";
        assert!(drive_beats_audit_ok(green));
        assert!(drive_prose_audit_ok(green));
        assert!(drive_beats_audit_ok(yellow));
        assert!(drive_prose_audit_ok(yellow));
    }

    #[test]
    fn boundary_yellow_forces_fix() {
        // 各审计域实际清单里的保真/连续边界项（黄灯强制改稿）
        let cases = [
            // 细纲清单 fidelity
            "3) fidelity　判定：黄",
            // 全量清单 outline_fidelity
            "1) outline_fidelity　判定：黄",
            "6) chapter_continuity　判定：黄",
            "5) world_consistency　判定：黄",
        ];
        for item in cases {
            let report = format!(
                "【审计】\n【清单逐项】\n{item}\n   证据：x\n总评：黄灯\n【审计结束】"
            );
            assert!(
                audit_yellow_has_boundary_issue(&report),
                "expected boundary hit for {item}"
            );
        }
        let report = "\
【审计】\n\
【清单逐项】\n\
1) outline_fidelity　判定：黄\n\
   证据：味觉 40% 写成全失\n\
6) chapter_continuity　判定：绿\n\
   证据：ok\n\
总评：黄灯\n\
【审计结束】";
        assert!(!drive_prose_audit_ok(report));
        assert!(!drive_beats_audit_ok(report));
    }

    #[test]
    fn style_yellow_without_boundary_is_ok() {
        let report = "\
【审计】\n\
【清单逐项】\n\
1) outline_fidelity　判定：绿\n\
   证据：ok\n\
2) ai_smell　判定：黄\n\
   证据：对白密度\n\
总评：黄灯\n\
【审计结束】";
        assert!(!audit_yellow_has_boundary_issue(report));
        assert!(drive_prose_audit_ok(report));
    }

    #[test]
    fn audit_ok_red_fails() {
        let red = "【审计】\n总评：红灯\n红灯类别：文风类\n【审计结束】";
        assert!(!drive_beats_audit_ok(red));
        assert!(!drive_prose_audit_ok(red));
    }

    #[test]
    fn audit_ok_empty_or_unparsed_is_conservative_false() {
        // 无标准总评行（如仅「总判：红灯」的模型复述）→ 解析 None → 保守 false，不再误放行
        let recap = "【审计】\n总判：红灯，红灯类别为文风类；主线未断。\n本轮不输出新正文。";
        let raw = "【审计】\n红灯类别：文风类\n【审计结束】";
        assert!(!drive_beats_audit_ok(""));
        assert!(!drive_prose_audit_ok(""));
        assert!(!drive_beats_audit_ok(recap));
        assert!(!drive_prose_audit_ok(recap));
        assert!(!drive_beats_audit_ok(raw));
        assert!(!drive_prose_audit_ok(raw));
    }

    #[test]
    fn tool_summary_prefers_full_report_with_total_line() {
        let tool = "【审计】\n第 1 章审计\n- [ai_smell] 灯色：红\n总评：红灯\n【审计结束】";
        let recaps = vec![
            summary("【审计】\n总判：红灯，红灯类别为文风类。"),
            summary(tool),
            summary("某无关工具输出"),
        ];
        assert_eq!(
            audit_report_from_tool_summaries(&recaps),
            Some(tool.to_string())
        );
    }

    #[test]
    fn tool_summary_falls_back_to_any_audit_block() {
        let tool = "【审计】\n第 1 章审计\n红灯类别：文风类\n【审计结束】";
        let recaps = vec![summary(tool)];
        assert_eq!(
            audit_report_from_tool_summaries(&recaps),
            Some(tool.to_string())
        );
    }

    #[test]
    fn tool_summary_none_when_no_audit_block() {
        let recaps = vec![summary("无工具调用结果")];
        assert_eq!(audit_report_from_tool_summaries(&recaps), None);
    }

    #[test]
    fn tool_summary_ignores_non_audit_tool_text() {
        // 普通工具（非 *_audit）摘要即使含【审计】字样也不作为审计报告
        let noise = "【审计】db_query 结果片段";
        let recaps = vec![summary_with_tool(noise, "db_query")];
        assert_eq!(audit_report_from_tool_summaries(&recaps), None);
    }

    #[test]
    fn tool_summary_prefers_audit_tool_when_present() {
        let report = "【审计】\n总评：红灯\n【审计结束】";
        let recaps = vec![
            summary_with_tool("普通叙事。", "writing_progress"),
            summary_with_tool(report, "body_audit"),
        ];
        assert_eq!(
            audit_report_from_tool_summaries(&recaps),
            Some(report.to_string())
        );
    }
}

#[cfg(test)]
mod audit_kind_dispatch_tests {
    use super::audit_kind_from_tool_and_text;

    #[test]
    fn tool_name_is_authoritative() {
        // worldbuild 报告带「章」字样也不被 body 抢
        assert_eq!(
            audit_kind_from_tool_and_text(Some("worldbuild_audit"), "第 1 章审计\n总评：红灯"),
            Some("worldbuild_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(Some("outline_audit"), "世界观一致\n总评：红灯"),
            Some("outline_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(Some("body_audit"), "大纲对比\n总评：红灯"),
            Some("body_audit")
        );
    }

    #[test]
    fn other_tools_are_ignored() {
        assert_eq!(
            audit_kind_from_tool_and_text(Some("db_query"), "【审计】\n总评：红灯"),
            None
        );
        assert_eq!(
            audit_kind_from_tool_and_text(Some("worldbuild_progress"), "【审计】\n总评：红灯"),
            None
        );
    }

    #[test]
    fn bare_audit_marker_never_infers_domain() {
        // 叙事复述含裸【审计】但无明确域标记 → 不置任何旗标
        assert_eq!(audit_kind_from_tool_and_text(None, "【审计】\n总评：红灯"), None);
        // 【审计】+章 不再猜 body
        assert_eq!(
            audit_kind_from_tool_and_text(None, "第 3 章【审计】\n总评：红灯"),
            None
        );
        // 世界观+【审计】不再猜 worldbuild
        assert_eq!(
            audit_kind_from_tool_and_text(None, "世界观【审计】\n总评：红灯"),
            None
        );
    }

    #[test]
    fn narrative_explicit_domain_markers_still_work() {
        assert_eq!(
            audit_kind_from_tool_and_text(None, "建设定审计\n总评：红灯"),
            Some("worldbuild_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(None, "设定一致性审计\n总评：红灯"),
            Some("worldbuild_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(None, "大纲审计\n总评：红灯"),
            Some("outline_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(None, "【大纲审计】\n总评：红灯"),
            Some("outline_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(None, "正文审计\n总评：红灯"),
            Some("body_audit")
        );
        assert_eq!(
            audit_kind_from_tool_and_text(None, "【正文审计】\n总评：红灯"),
            Some("body_audit")
        );
    }
}

#[cfg(test)]
mod extract_preview_domain_tests {
    use super::{
        apply_extract_progress, extract_progress_domain_key, ChatLine, ExtractPreviewState,
        ThinkingPanel,
    };
    use xujing_craft::ExtractProgress;

    #[test]
    fn domain_key_skips_thinking_prefix() {
        assert_eq!(extract_progress_domain_key("pe · 段效 · 第1装箱分析"), "pe");
        assert_eq!(
            extract_progress_domain_key("思维链 · pe · 段效 · 第1装箱分析"),
            "pe"
        );
        assert_eq!(extract_progress_domain_key("段效 · 第1章分析"), "段效");
        assert_eq!(extract_progress_domain_key("思维链"), "思维链");
    }

    #[test]
    fn reasoning_delta_keeps_real_domain_and_does_not_steal_focus() {
        let mut lines = Vec::<ChatLine>::new();
        let mut preview = ExtractPreviewState::default();
        let mut thinking = ThinkingPanel::default();

        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::Stage {
                label: "pe · 段效 · 第1装箱分析".into(),
            },
            false,
        );
        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::ReasoningDelta {
                stage: "pe · 段效 · 第1装箱分析".into(),
                text: "pe想".into(),
            },
            false,
        );
        assert_eq!(preview.focus.as_deref(), Some("pe"));
        assert!(preview.by_domain.contains_key("pe"));
        assert!(!preview.by_domain.contains_key("思维链"));
        assert_eq!(thinking.domain_text("pe"), "pe想");
        assert!(!thinking.text.contains("──"));
        // 思维链正文不上主聊 ExtractPreview，仅状态行
        assert!(!lines.iter().any(|l| l.text.contains("pe想")));
        assert!(lines.iter().any(|l| matches!(l.kind, super::LineKind::Thinking)));

        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::ReasoningDelta {
                stage: "wv · 世界观 · 第1装箱分析".into(),
                text: "wv想".into(),
            },
            false,
        );
        assert_eq!(preview.focus.as_deref(), Some("pe"), "他域思维链不得抢焦点");
        assert!(preview.by_domain.contains_key("wv"));
        assert!(!preview.by_domain.contains_key("思维链"));
        assert_eq!(thinking.domain_text("wv"), "wv想");
        assert!(thinking.text.contains("── pe ──"));
        assert!(thinking.text.contains("── wv ──"));
        assert!(!lines.iter().any(|l| l.text.starts_with("【并行】") && l.text.contains("思维链:")));
    }

    #[test]
    fn compact_mode_single_status_no_preview_wall() {
        use super::{apply_extract_progress, clear_activity_status_line, LineKind};
        let mut lines = Vec::<ChatLine>::new();
        let mut preview = ExtractPreviewState::default();
        let mut thinking = ThinkingPanel::default();

        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::Stage {
                label: "Agent · 生成中".into(),
            },
            true,
        );
        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::LlmDelta {
                stage: "工具 · db_query".into(),
                text: "{\"rows\":[]}".into(),
            },
            true,
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| matches!(l.kind, LineKind::Thinking))
                .count(),
            1
        );
        assert!(!lines.iter().any(|l| matches!(l.kind, LineKind::ExtractPreview)));
        assert!(!lines.iter().any(|l| matches!(l.kind, LineKind::ExtractStage)));

        clear_activity_status_line(&mut lines);
        assert!(!lines.iter().any(|l| matches!(l.kind, LineKind::Thinking)));
    }

    #[test]
    fn non_compact_still_emits_extract_preview() {
        use super::{apply_extract_progress, LineKind};
        let mut lines = Vec::<ChatLine>::new();
        let mut preview = ExtractPreviewState::default();
        let mut thinking = ThinkingPanel::default();

        apply_extract_progress(
            &mut lines,
            &mut preview,
            &mut thinking,
            ExtractProgress::LlmDelta {
                stage: "pe · 段效".into(),
                text: "line1\nline2".into(),
            },
            false,
        );
        assert!(lines.iter().any(|l| matches!(l.kind, LineKind::ExtractPreview)));
    }
}

#[cfg(test)]
mod compact_generating_tests {
    use super::{
        apply_extract_progress, apply_narrative_chunk, current_turn_narrative_idx,
        extract_progress_compact, refresh_activity_status_line, ChatLine, ExtractPreviewState,
        LineKind, ThinkingPanel, TurnPhase, UiMode,
    };
    use xujing_craft::ExtractProgress;

    fn user(t: &str) -> ChatLine {
        ChatLine::new(LineKind::User, t.into())
    }

    #[test]
    fn phase_tool_and_chunks_single_narrative() {
        let mut lines = vec![user("问"), ChatLine::new(LineKind::Tool, "旧工具".into())];
        apply_extract_progress(
            &mut lines,
            &mut ExtractPreviewState::default(),
            &mut ThinkingPanel::default(),
            ExtractProgress::Stage {
                label: "Agent · 工具调用".into(),
            },
            true,
        );
        refresh_activity_status_line(&mut lines, "工具 · db_query");
        apply_narrative_chunk(&mut lines, "第一段");
        apply_narrative_chunk(&mut lines, "第二段");
        assert_eq!(
            lines
                .iter()
                .filter(|l| matches!(l.kind, LineKind::Narrative))
                .count(),
            1
        );
        assert_eq!(
            lines
                .iter()
                .find(|l| matches!(l.kind, LineKind::Narrative))
                .map(|l| l.text.as_str()),
            Some("第一段第二段")
        );
        assert_eq!(current_turn_narrative_idx(&lines), Some(3));
    }

    #[test]
    fn goal_nudge_turn_starts_new_narrative_block() {
        // Goal 自动续跑轮不推 User 行，只推「Goal · …」标记行：正文不得拼进上一轮 Narrative
        let mut lines = vec![
            user("第一问"),
            ChatLine::new(LineKind::Narrative, "第一轮旧正文".into()),
        ];
        lines.push(ChatLine::new(
            LineKind::System,
            "Goal · 续跑：写第2章".into(),
        ));
        apply_narrative_chunk(&mut lines, "新正文A");
        apply_narrative_chunk(&mut lines, "新正文B");
        let narratives: Vec<&str> = lines
            .iter()
            .filter(|l| matches!(l.kind, LineKind::Narrative))
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(narratives, vec!["第一轮旧正文", "新正文A新正文B"]);
        assert_eq!(current_turn_narrative_idx(&lines), Some(3));
    }

    #[test]
    fn tick_generating_not_rebuilt_after_streaming_starts() {
        use super::tick_generating_activity;
        let mut lines = vec![user("问")];
        let preview = ExtractPreviewState::default();
        apply_narrative_chunk(&mut lines, "正文已开始");
        tick_generating_activity(&mut lines, &preview, 3);
        assert!(
            !lines.iter().any(|l| matches!(l.kind, LineKind::Thinking)),
            "正文流式开始后 tick 不得在正文下方重建状态行"
        );
        // 无正文时仍正常维护状态行动效
        let mut lines2 = vec![user("问")];
        tick_generating_activity(&mut lines2, &preview, 3);
        assert!(lines2.iter().any(|l| matches!(l.kind, LineKind::Thinking)));
    }

    #[test]
    fn headless_never_compact() {
        // 无头按行增量打印，原地刷新会吞掉工具摘要/进度：紧凑单行仅限 TUI
        let gen = UiMode::Generating {
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            turn: 1,
            user_text: "问".into(),
            phase: TurnPhase::Streaming,
        };
        assert!(!extract_progress_compact(&gen, true));
        assert!(extract_progress_compact(&gen, false));
        assert!(!extract_progress_compact(&UiMode::Idle, false));
    }
}

#[cfg(test)]
mod jump_list_tests {
    use super::{
        chat_line_to_ratatui, collect_jump_turns, handle_jump_keys, is_assistant_block_start,
        jump_hit_from_state, jump_list_side_width, ChatLine, JumpListState, LineKind,
        JUMP_NARROW_THRESHOLD,
    };
    use crossterm::event::KeyCode;
    use ratatui::layout::Rect;

    fn user(t: &str) -> ChatLine {
        ChatLine::new(LineKind::User, t.into())
    }
    fn nar(t: &str) -> ChatLine {
        ChatLine::new(LineKind::Narrative, t.into())
    }
    fn sys(t: &str) -> ChatLine {
        ChatLine::new(LineKind::System, t.into())
    }

    #[test]
    fn collect_groups_user_and_following_reply() {
        let lines = vec![
            sys("hi"),
            user("第一问"),
            nar("答一"),
            nar("答一续"),
            user("第二问"),
            ChatLine::new(LineKind::CraftCheck, "技法".into()),
            nar("答二"),
            sys("尾"),
        ];
        let turns = collect_jump_turns(&lines);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].user_line_idx, 1);
        assert_eq!(turns[0].reply_line_idx, Some(2));
        assert_eq!(turns[1].user_line_idx, 4);
        assert_eq!(turns[1].reply_line_idx, Some(5));
    }

    #[test]
    fn hit_index_maps_row_with_scroll() {
        // jump_hit_from_state 依赖绘制帧写入的 visible_hits（见 visible_hits_map_screen_row_to_turn），
        // 此处验证列表区外的点击不命中
        let mut state = JumpListState::default();
        state.list_area = Rect {
            x: 0,
            y: 0,
            width: 20,
            height: 6,
        };
        state.inner_y = 1;
        state.visible_hits = vec![0];
        assert_eq!(jump_hit_from_state(&state, 1, 1), Some(0)); // 内区首行
        assert_eq!(jump_hit_from_state(&state, 1, 0), None); // 边框
        assert_eq!(jump_hit_from_state(&state, 30, 1), None); // 列表区外
    }

    #[test]
    fn visible_hits_map_screen_row_to_turn() {
        let mut state = JumpListState::default();
        state.list_area = Rect {
            x: 0,
            y: 2,
            width: 22,
            height: 8,
        };
        state.inner_y = 3; // 边框下一行
        state.visible_hits = vec![2, 3, 4]; // scroll 后可见
        // 点内区第 0 行 → turn 2
        assert_eq!(jump_hit_from_state(&state, 1, 3), Some(2));
        assert_eq!(jump_hit_from_state(&state, 1, 4), Some(3));
        assert_eq!(jump_hit_from_state(&state, 1, 5), Some(4));
        assert_eq!(jump_hit_from_state(&state, 1, 6), None);
        assert_eq!(jump_hit_from_state(&state, 1, 2), None); // 边框
    }

    #[test]
    fn truncate_display_width_cjk_fits_cols() {
        let s = super::truncate_display_width("一二三四五六七八九十", 8);
        // 每字 2 列，8 列最多 4 字或 3 字+…
        let w: u16 = s
            .chars()
            .map(|c| super::InputState::display_width(c).max(1))
            .sum();
        assert!(w <= 8, "got {s:?} width {w}");
        assert!(s.contains('…') || s.chars().count() <= 4);
    }

    #[test]
    fn cjk_preview_one_line_no_wrap_needed() {
        // 模拟窄列表内宽：mark 2 + 预览不得超过内宽
        let preview = super::truncate_display_width("这是一段很长的中文用户输入内容", 18);
        let label = format!("  {preview}");
        let w: u16 = label
            .chars()
            .map(|c| super::InputState::display_width(c).max(1))
            .sum();
        assert!(w <= 20, "label too wide: {w} {label:?}");
    }

    #[test]
    fn side_width_hidden_when_narrow_or_empty() {
        assert_eq!(jump_list_side_width(120, 0, false), 0);
        assert_eq!(jump_list_side_width(JUMP_NARROW_THRESHOLD - 1, 3, false), 0);
        assert!(jump_list_side_width(120, 3, false) > 0);
        assert_eq!(jump_list_side_width(JUMP_NARROW_THRESHOLD - 1, 3, true), 0); // 浮层不占侧栏
    }

    #[test]
    fn hover_unchanged_is_noop_redraw() {
        let mut state = JumpListState::default();
        state.turns = collect_jump_turns(&[user("a"), nar("b")]);
        state.list_area = Rect {
            x: 0,
            y: 0,
            width: 22,
            height: 10,
        };
        state.inner_y = 1;
        state.visible_hits = vec![0, 1];
        state.hover = Some(0);
        let (consumed, redraw) = super::handle_jump_mouse(
            &mut state,
            crossterm::event::MouseEventKind::Moved,
            1,
            1,
            &mut vec![user("a"), nar("b")],
            40,
            10,
            &mut 0,
            &mut true,
            0,
        );
        assert!(consumed);
        assert!(!redraw);
        assert_eq!(state.hover, Some(0));
    }

    #[test]
    fn assistant_block_start_only_first_of_run() {
        let lines = vec![user("q"), nar("a"), nar("b"), sys("s"), nar("c")];
        assert!(!is_assistant_block_start(&lines, 0));
        assert!(is_assistant_block_start(&lines, 1));
        assert!(!is_assistant_block_start(&lines, 2));
        assert!(is_assistant_block_start(&lines, 4));
    }

    #[test]
    fn user_render_wraps_hard_newline() {
        let line = user("第一行\n第二行");
        let rendered = chat_line_to_ratatui(&line, 40, false);
        let texts: Vec<String> = rendered
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect();
        assert!(texts.iter().any(|t| t.contains("▌ 你")));
        assert!(texts.iter().any(|t| t.contains("第一行")));
        assert!(texts.iter().any(|t| t.contains("第二行")));
    }

    #[test]
    fn expanded_overlay_claims_keys() {
        // 浮层展开（窄屏）时 ↑↓ Enter Esc 归列表；收起后不抢键
        let mut state = JumpListState::default();
        state.turns = collect_jump_turns(&[user("a"), nar("b"), user("c"), nar("d")]);
        state.expanded = true;
        let mut lines = vec![user("a"), nar("b"), user("c"), nar("d")];
        let mut scroll = 0u16;
        let mut follow = true;
        assert!(handle_jump_keys(
            &mut state,
            KeyCode::Enter,
            &mut lines,
            40,
            10,
            &mut scroll,
            &mut follow,
            0
        ));
        state.expanded = false;
        assert!(!handle_jump_keys(
            &mut state,
            KeyCode::Enter,
            &mut lines,
            40,
            10,
            &mut scroll,
            &mut follow,
            0
        ));
    }

    #[test]
    fn thinking_line_cleared_on_finalize() {
        use super::{finalize_extract_preview, ExtractPreviewState};
        let mut lines = vec![sys("开始"), ChatLine::new(LineKind::Thinking, "思考中 ·".into())];
        let mut preview = ExtractPreviewState::default();
        finalize_extract_preview(&mut lines, &mut preview);
        assert!(!lines.iter().any(|l| matches!(l.kind, LineKind::Thinking)));
    }
}
