//! 渲染与展示：聊天行渲染、提取进度预览、Goal 坞、滚动与鼠标。
use super::*;

pub(crate) fn build_input_lines(
    text: &str,
    cursor: usize,
    ghost: &str,
    wrap_width: u16,
) -> Vec<Line<'static>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Normal,
        Ghost,
    }
    let chars: Vec<char> = text.chars().collect();
    let cur = cursor.min(chars.len());
    let mut seq: Vec<(char, Kind)> = chars[..cur]
        .iter()
        .map(|&c| (c, Kind::Normal))
        .collect();
    for c in ghost.chars() {
        seq.push((c, Kind::Ghost));
    }
    for &c in &chars[cur..] {
        seq.push((c, Kind::Normal));
    }

    let wrap_width = wrap_width.max(1);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let mut buf_kind = Kind::Normal;
    let mut col = 0u16;

    let flush_buf = |spans: &mut Vec<Span<'static>>, buf: &mut String, kind: Kind| {
        if buf.is_empty() {
            return;
        }
        let s = std::mem::take(buf);
        match kind {
            Kind::Ghost => spans.push(Span::styled(s, Style::default().fg(Color::DarkGray))),
            Kind::Normal => spans.push(Span::raw(s)),
        }
    };
    let push_line = |lines: &mut Vec<Line<'static>>, spans: &mut Vec<Span<'static>>| {
        if spans.is_empty() {
            lines.push(Line::from(""));
        } else {
            lines.push(Line::from(std::mem::take(spans)));
        }
    };

    for (ch, kind) in seq {
        if ch == '\n' {
            flush_buf(&mut spans, &mut buf, buf_kind);
            push_line(&mut lines, &mut spans);
            col = 0;
            continue;
        }
        let w = InputState::display_width(ch).max(1);
        if col.saturating_add(w) > wrap_width {
            flush_buf(&mut spans, &mut buf, buf_kind);
            push_line(&mut lines, &mut spans);
            col = 0;
        }
        if !buf.is_empty() && kind != buf_kind {
            flush_buf(&mut spans, &mut buf, buf_kind);
        }
        buf_kind = kind;
        buf.push(ch);
        col = col.saturating_add(w);
        if col >= wrap_width {
            flush_buf(&mut spans, &mut buf, buf_kind);
            push_line(&mut lines, &mut spans);
            col = 0;
        }
    }
    flush_buf(&mut spans, &mut buf, buf_kind);
    push_line(&mut lines, &mut spans);
    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}
pub(crate) fn chat_line_to_ratatui(l: &ChatLine, wrap_width: u16) -> Vec<Line<'static>> {
    match l.kind {
        LineKind::Narrative => markdown_view::markdown_to_lines(&l.text, wrap_width),
        LineKind::System => vec![Line::from(Span::styled(
            format!("· {}", l.text),
            Style::default().fg(Color::DarkGray),
        ))],
        LineKind::Tool => vec![Line::from(Span::styled(
            format!("› {}", l.text),
            Style::default().fg(Color::Cyan),
        ))],
        LineKind::User => vec![Line::from(Span::styled(
            format!("你: {}", l.text),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ))],
        LineKind::Error => vec![Line::from(Span::styled(
            format!("! {}", l.text),
            Style::default().fg(Color::Red),
        ))],
        LineKind::ExtractStage => vec![Line::from(Span::styled(
            format!("◆ {}", l.text),
            Style::default()
                .fg(extract_stage_color(&l.text))
                .add_modifier(Modifier::BOLD),
        ))],
        LineKind::ExtractPreview => vec![Line::from(Span::styled(
            format!("  {}", l.text),
            Style::default().fg(Color::Gray),
        ))],
        LineKind::CraftCheck => {
            // 按行渲染技法自检块，标题加粗
            l.text
                .lines()
                .map(|row| {
                    let is_marker = row.trim() == CRAFT_CHECK_START || row.trim() == CRAFT_CHECK_END;
                    Line::from(Span::styled(
                        format!("✦ {row}"),
                        if is_marker {
                            Style::default()
                                .fg(Color::Magenta)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::LightMagenta)
                        },
                    ))
                })
                .collect()
        }
    }
}

pub(crate) fn extract_stage_color(label: &str) -> Color {
    if label.starts_with("思维链") {
        Color::DarkGray
    } else if label.contains("Agent · 工具") || label.starts_with("工具 ·") {
        Color::Cyan
    } else if label.contains("Agent · 生成") {
        Color::Green
    } else if label.contains("Agent · 状态") || label.contains("状态提取") {
        Color::Magenta
    } else if label.contains("分析") || label.contains("拆分") || label.contains("切段") {
        Color::Cyan
    } else if label.contains("汇总") || label.contains("合并") {
        Color::Blue
    } else if label.contains("细纲") || label.contains("结构卡") || label.contains("仿写") || label.contains("抽样")
    {
        Color::Magenta
    } else if label.contains("评分") || label.contains("审计") || label.starts_with("审计 ·") {
        Color::Yellow
    } else if label.contains("修订") || label.contains("建议通过：是") {
        Color::Green
    } else if label.contains("思维链") {
        Color::DarkGray
    } else {
        Color::Cyan
    }
}

pub(crate) fn trunc_tool_summary_line(s: &str, max_chars: usize) -> String {
    let one_line = s.lines().next().unwrap_or(s).trim();
    let n = one_line.chars().count();
    if n <= max_chars {
        return one_line.to_string();
    }
    format!(
        "{}…（共{n}字，详见上方预览）",
        one_line.chars().take(max_chars.saturating_sub(1)).collect::<String>()
    )
}

pub(crate) fn push_audit_summary_lines(lines: &mut Vec<ChatLine>, summary: &str, suggest_pass: bool) {
    for raw in summary.lines() {
        let t = raw.trim_end();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('═') || t.starts_with('【') {
            lines.push(ChatLine::new(LineKind::ExtractStage, t.to_string()));
        } else if t.contains("建议通过") {
            lines.push(ChatLine::new(
                if suggest_pass {
                    LineKind::ExtractStage
                } else {
                    LineKind::Error
                },
                t.to_string(),
            ));
        } else {
            lines.push(ChatLine::new(LineKind::ExtractPreview, t.to_string()));
        }
    }
}

pub(crate) fn progress_stage_label(p: &ExtractProgress) -> Option<String> {
    Some(match p {
        ExtractProgress::Chunked {
            chapters,
            chunks,
            extract_unit,
        } => match extract_unit {
            Some(xujing_craft::ExtractUnitMode::Chapter) => {
                format!("提取 · 已按章拆分 {chapters} 章")
            }
            Some(xujing_craft::ExtractUnitMode::TokenChunk) => {
                format!("提取 · 已按 token 装箱 {chunks} 段")
            }
            None => {
                if *chapters == 0 {
                    format!("提取 · 已切分 {chunks} 段")
                } else if chapters == chunks {
                    format!("提取 · 已按章拆分 {chapters} 章 → {chunks} 段")
                } else {
                    format!("提取 · 已按章拆分 {chapters} 章 → 装箱 {chunks} 段")
                }
            }
        },
        ExtractProgress::Analyzing { index, total } => {
            format!("提取 · 分析 {index}/{total}")
        }
        ExtractProgress::Merging => "提取 · 汇总档案".into(),
        ExtractProgress::AuditingOutline => "审计 · 抽取细纲/抽样".into(),
        ExtractProgress::AuditingGenerate => "审计 · 生成/仿写".into(),
        ExtractProgress::AuditingScore => "审计 · 评分".into(),
        ExtractProgress::Revising => "审计 · 修订档案".into(),
        ExtractProgress::Stage { label } => label.clone(),
        ExtractProgress::LlmDelta { .. }
        | ExtractProgress::Thinking { .. }
        | ExtractProgress::ReasoningDelta { .. } => return None,
    })
}

pub(crate) fn thinking_dots(frame: u8) -> &'static str {
    match frame % 4 {
        0 => "·",
        1 => "··",
        2 => "···",
        _ => "····",
    }
}

pub(crate) fn refresh_thinking_line(lines: &mut Vec<ChatLine>, frame: u8) {
    let text = format!("【思维链输出中】{}", thinking_dots(frame));
    if let Some(last) = lines.last_mut() {
        if matches!(last.kind, LineKind::ExtractPreview)
            && last.text.starts_with("【思维链输出中】")
        {
            last.set_text(text);
            return;
        }
    }
    lines.retain(|l| {
        !(matches!(l.kind, LineKind::ExtractPreview) && l.text.starts_with("【思维链输出中】"))
    });
    lines.push(ChatLine::new(LineKind::ExtractPreview, text));
}

pub(crate) fn tick_extract_thinking(lines: &mut Vec<ChatLine>, preview: &mut Option<ExtractPreviewBuf>) {
    let Some(buf) = preview.as_mut() else {
        return;
    };
    if !buf.thinking || !buf.acc.is_empty() {
        return;
    }
    buf.think_frame = buf.think_frame.wrapping_add(1);
    refresh_thinking_line(lines, buf.think_frame);
}

pub(crate) fn apply_extract_progress(
    lines: &mut Vec<ChatLine>,
    preview: &mut Option<ExtractPreviewBuf>,
    thinking: &mut ThinkingPanel,
    progress: ExtractProgress,
) {
    match progress {
        ExtractProgress::ReasoningDelta { stage, text } => {
            let label = format!("思维链 · {stage}");
            ensure_extract_stage_header(lines, preview, &label, true);
            thinking.append(&text);
            if thinking.stream_to_chat {
                lines.retain(|l| {
                    !(matches!(l.kind, LineKind::ExtractPreview)
                        && l.text.starts_with("【思维链输出中】"))
                });
                if let Some(buf) = preview.as_mut() {
                    buf.thinking = false;
                    buf.stage = label;
                }
                refresh_extract_preview_lines(lines, &thinking.text);
            }
        }
        ExtractProgress::Thinking { stage } => {
            match preview.as_mut() {
                None => {
                    lines.push(ChatLine::new(LineKind::ExtractStage, stage.clone()));
                    *preview = Some(ExtractPreviewBuf {
                        stage,
                        acc: String::new(),
                        thinking: true,
                        think_frame: 0,
                    });
                }
                Some(buf) if buf.acc.is_empty() && thinking.stream_to_chat => {
                    buf.thinking = true;
                    if buf.stage != stage {
                        buf.stage = stage;
                    }
                }
                Some(_) => {}
            }
            if let Some(buf) = preview.as_ref() {
                if buf.thinking && buf.acc.is_empty() && thinking.text.is_empty() {
                    refresh_thinking_line(lines, buf.think_frame);
                }
            }
        }
        ExtractProgress::LlmDelta { stage, text } => {
            thinking.stop_chat_stream();
            // 从思维链尾窗切到正文：换阶段标题并清掉主区思维链预览
            if let Some(buf) = preview.as_ref() {
                if buf.stage.starts_with("思维链") && buf.acc.is_empty() {
                    lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
                    let dup = lines
                        .last()
                        .map(|l| matches!(l.kind, LineKind::ExtractStage) && l.text == stage)
                        .unwrap_or(false);
                    if !dup {
                        lines.push(ChatLine::new(LineKind::ExtractStage, stage.clone()));
                    }
                    *preview = Some(ExtractPreviewBuf {
                        stage: stage.clone(),
                        acc: String::new(),
                        thinking: false,
                        think_frame: 0,
                    });
                }
            }
            match preview.as_mut() {
                None => {
                    lines.push(ChatLine::new(LineKind::ExtractStage, stage.clone()));
                    *preview = Some(ExtractPreviewBuf {
                        stage: stage.clone(),
                        acc: String::new(),
                        thinking: false,
                        think_frame: 0,
                    });
                }
                Some(buf) if buf.stage != stage && !buf.acc.is_empty() => {
                    finalize_extract_preview_inner(lines, preview);
                    lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
                    lines.push(ChatLine::new(LineKind::ExtractStage, stage.clone()));
                    *preview = Some(ExtractPreviewBuf {
                        stage: stage.clone(),
                        acc: String::new(),
                        thinking: false,
                        think_frame: 0,
                    });
                }
                Some(buf) => {
                    buf.thinking = false;
                    buf.stage = stage;
                }
            }
            // 清掉思维链动效行；正文尾窗替换主区思维链尾窗
            lines.retain(|l| {
                !(matches!(l.kind, LineKind::ExtractPreview)
                    && l.text.starts_with("【思维链输出中】"))
            });
            if let Some(buf) = preview.as_mut() {
                buf.acc.push_str(&text);
                refresh_extract_preview_lines(lines, &buf.acc);
            }
        }
        other => {
            if let Some(label) = progress_stage_label(&other) {
                finalize_extract_preview_inner(lines, preview);
                lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
                thinking.clear();
                let dup = lines
                    .last()
                    .map(|l| matches!(l.kind, LineKind::ExtractStage) && l.text == label)
                    .unwrap_or(false);
                if !dup {
                    lines.push(ChatLine::new(LineKind::ExtractStage, label.clone()));
                }
                let waiting_llm = !matches!(other, ExtractProgress::Chunked { .. });
                *preview = Some(ExtractPreviewBuf {
                    stage: label,
                    acc: String::new(),
                    thinking: waiting_llm,
                    think_frame: 0,
                });
                if waiting_llm {
                    refresh_thinking_line(lines, 0);
                }
            }
        }
    }
}

pub(crate) fn ensure_extract_stage_header(
    lines: &mut Vec<ChatLine>,
    preview: &mut Option<ExtractPreviewBuf>,
    label: &str,
    for_reasoning: bool,
) {
    match preview.as_mut() {
        None => {
            lines.push(ChatLine::new(LineKind::ExtractStage, label.to_string()));
            *preview = Some(ExtractPreviewBuf {
                stage: label.to_string(),
                acc: String::new(),
                thinking: for_reasoning,
                think_frame: 0,
            });
        }
        Some(buf) if buf.stage != label => {
            if !buf.acc.is_empty() {
                finalize_extract_preview_inner(lines, preview);
            }
            lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
            let dup = lines
                .last()
                .map(|l| matches!(l.kind, LineKind::ExtractStage) && l.text == label)
                .unwrap_or(false);
            if !dup {
                lines.push(ChatLine::new(LineKind::ExtractStage, label.to_string()));
            }
            *preview = Some(ExtractPreviewBuf {
                stage: label.to_string(),
                acc: String::new(),
                thinking: for_reasoning,
                think_frame: 0,
            });
        }
        Some(_) => {}
    }
}

pub(crate) fn finalize_extract_preview(lines: &mut Vec<ChatLine>, preview: &mut Option<ExtractPreviewBuf>) {
    finalize_extract_preview_inner(lines, preview);
    *preview = None;
}

pub(crate) fn finalize_extract_preview_inner(lines: &mut Vec<ChatLine>, preview: &mut Option<ExtractPreviewBuf>) {
    let Some(buf) = preview.as_ref() else {
        return;
    };
    if buf.acc.trim().is_empty() {
        return;
    }
    let display = pretty_extract_tail(&buf.acc, 10);
    refresh_extract_preview_lines(lines, &display);
}

pub(crate) fn refresh_extract_preview_lines(lines: &mut Vec<ChatLine>, acc: &str) {
    lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
    for line in extract_tail_lines(acc, 10) {
        lines.push(ChatLine::new(LineKind::ExtractPreview, line));
    }
}

pub(crate) fn extract_tail_lines(text: &str, max_lines: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..]
        .iter()
        .map(|s| {
            let t = s.trim_end();
            if t.chars().count() > 120 {
                format!("{}…", t.chars().take(119).collect::<String>())
            } else {
                t.to_string()
            }
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// 若整段可解析为 JSON，pretty 后再取尾 10 行；否则原样取尾。
pub(crate) fn pretty_extract_tail(raw: &str, max_lines: usize) -> String {
    let trimmed = raw.trim();
    let pretty = if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| trimmed.to_string())
    } else {
        // 尝试从首个 { 或 [ 截到末尾再解析（模型偶发前后杂质）
        let start = trimmed.find(['{', '[']).unwrap_or(0);
        let slice = &trimmed[start..];
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(slice) {
            serde_json::to_string_pretty(&v).unwrap_or_else(|_| trimmed.to_string())
        } else {
            trimmed.to_string()
        }
    };
    extract_tail_lines(&pretty, max_lines).join("\n")
}
pub(crate) fn visible_chat_slice(row_prefix: &[usize], scroll: u16, inner_h: u16) -> (usize, usize, u16) {
    let chat_rows = row_prefix.last().copied().unwrap_or(0);
    let n_lines = row_prefix.len().saturating_sub(1);
    let target_start = scroll as usize;
    let target_end = (scroll as usize)
        .saturating_add(inner_h as usize)
        .min(chat_rows);
    let lo = row_prefix
        .partition_point(|&p| p <= target_start)
        .saturating_sub(1)
        .min(n_lines.saturating_sub(1));
    let hi = row_prefix
        .partition_point(|&p| p < target_end)
        .min(n_lines);
    let scroll_offset = target_start.saturating_sub(row_prefix[lo]) as u16;
    (lo, hi, scroll_offset)
}

pub(crate) fn chat_scroll_by(delta: i32, scroll: &mut u16, follow_bottom: &mut bool, max_scroll: u16) {
    if delta < 0 {
        *scroll = scroll.saturating_sub((-delta) as u16);
        *follow_bottom = false;
    } else if delta > 0 {
        *scroll = (*scroll)
            .saturating_add(delta as u16)
            .min(max_scroll);
        if *scroll >= max_scroll {
            *follow_bottom = true;
        }
    }
}

pub(crate) fn clamp_thinking_scroll(scroll: u16, max_scroll: u16) -> u16 {
    scroll.min(max_scroll)
}

pub(crate) fn thinking_panel_width(total_w: u16) -> u16 {
    if total_w < 28 {
        return 0;
    }
    let pct = ((total_w as u32) * 35 / 100) as u16;
    let w = pct.min(42).max(12);
    w.min(total_w.saturating_sub(16))
}

/// Goal 坞内容行数（不含边框）：标题隐含在 block title，坞内进度条 1 + 计划项最多 4。
pub(crate) const GOAL_DOCK_MAX_ITEMS: usize = 4;

pub(crate) fn goal_dock_height(goal: Option<&ThreadGoal>) -> u16 {
    let Some(g) = goal else {
        return 0;
    };
    // 边框 2 + 进度条 1 + 可见项（0..=4）
    let item_rows = if g.items.is_empty() {
        1u16 // 「尚无计划项」占一行
    } else {
        (g.items.len().min(GOAL_DOCK_MAX_ITEMS) as u16).max(1)
    };
    2 + 1 + item_rows
}

pub(crate) fn goal_dock_phase_color(phase: GoalPhase) -> Color {
    match phase {
        GoalPhase::Planning => Color::Cyan,
        GoalPhase::Executing => Color::Cyan,
        GoalPhase::Verifying => Color::Yellow,
        GoalPhase::Complete => Color::Green,
        GoalPhase::Blocked => Color::DarkGray,
    }
}

pub(crate) fn goal_dock_border_color(goal: &ThreadGoal) -> Color {
    match goal.status {
        GoalStatus::Paused => Color::DarkGray,
        GoalStatus::Blocked => Color::DarkGray,
        GoalStatus::Complete => Color::Green,
        GoalStatus::Active => goal_dock_phase_color(goal.phase),
    }
}

pub(crate) fn goal_dock_block_title(goal: &ThreadGoal) -> String {
    let ver = if goal.plan_version > 0 {
        format!(" v{}", goal.plan_version)
    } else {
        String::new()
    };
    format!(
        "Goal · {} · {}{}",
        goal.phase.as_str(),
        goal.short_objective(28),
        ver
    )
}

pub(crate) fn goal_dock_spinner(tick: u8) -> char {
    const FRAMES: [char; 8] = ['⣾', '⣽', '⣻', '⢿', '⡿', '⣟', '⣯', '⣷'];
    FRAMES[(tick as usize) % FRAMES.len()]
}

pub(crate) fn render_goal_dock_lines(goal: &ThreadGoal, tick: u8, width: u16) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let total = goal.items.len();
    let done = goal
        .items
        .iter()
        .filter(|i| matches!(i.status, GoalItemStatus::Done))
        .count();
    let bar_w = (width as usize).saturating_sub(10).clamp(8, 24);
    let filled = if total == 0 {
        0
    } else {
        (done * bar_w + total.saturating_sub(1)) / total
    };
    let mut bar = String::new();
    for i in 0..bar_w {
        if i < filled {
            bar.push('█');
        } else {
            bar.push('░');
        }
    }
    let bar_style = if total > 0 && done == total {
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Cyan)
    };
    out.push(Line::from(vec![
        Span::styled(
            format!("{done}/{total} "),
            Style::default().fg(Color::Gray),
        ),
        Span::styled(bar, bar_style),
    ]));

    if goal.items.is_empty() {
        let hint = match goal.phase {
            GoalPhase::Planning => "制定计划中…",
            GoalPhase::Verifying => "主模型验收中…",
            _ => "（尚无计划项）",
        };
        let spin = if matches!(goal.phase, GoalPhase::Planning | GoalPhase::Verifying) {
            format!("{} ", goal_dock_spinner(tick))
        } else {
            String::new()
        };
        out.push(Line::from(Span::styled(
            format!("{spin}{hint}"),
            Style::default().fg(Color::DarkGray),
        )));
        return out;
    }

    let current_pending = goal
        .items
        .iter()
        .position(|i| i.status.is_open());
    let max_body = GOAL_DOCK_MAX_ITEMS;
    let show_ellipsis = total > max_body;
    let take = if show_ellipsis {
        max_body.saturating_sub(1)
    } else {
        max_body
    };
    let start = if let Some(cur) = current_pending {
        cur.saturating_sub(take.saturating_sub(1) / 2)
            .min(total.saturating_sub(take))
    } else {
        total.saturating_sub(take)
    };
    let end = (start + take).min(total);
    let hidden_after = total.saturating_sub(end);
    let hidden_before = start;

    for (idx, item) in goal.items.iter().enumerate().skip(start).take(end - start) {
        let is_current = Some(idx) == current_pending;
        let (mark, style): (String, Style) = match item.status {
            GoalItemStatus::Done => (
                "✓".into(),
                Style::default().fg(Color::Green),
            ),
            GoalItemStatus::Skipped => (
                "-".into(),
                Style::default().fg(Color::DarkGray),
            ),
            GoalItemStatus::Failed => (
                "!".into(),
                Style::default().fg(Color::Red),
            ),
            GoalItemStatus::Pending if is_current => (
                goal_dock_spinner(tick).to_string(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            GoalItemStatus::Pending => (
                "○".into(),
                Style::default().fg(Color::DarkGray),
            ),
        };
        let prefix = if is_current { "› " } else { "  " };
        let title = truncate_chars(&item.title, (width as usize).saturating_sub(6).max(8));
        out.push(Line::from(vec![
            Span::styled(format!("{prefix}{mark} "), style),
            Span::styled(title, style),
        ]));
    }
    let hidden = hidden_before + hidden_after;
    if show_ellipsis && hidden > 0 {
        out.push(Line::from(Span::styled(
            format!("  … +{hidden}"),
            Style::default().fg(Color::DarkGray),
        )));
    }
    out
}

pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max <= 1 {
        return "…".into();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

pub(crate) fn thinking_scroll_by(delta: i32, panel: &mut ThinkingPanel, max_scroll: u16) {
    if delta < 0 {
        panel.scroll = panel.scroll.saturating_sub((-delta) as u16);
        panel.follow_bottom = false;
    } else if delta > 0 {
        panel.scroll = panel
            .scroll
            .saturating_add(delta as u16)
            .min(max_scroll);
        if panel.scroll >= max_scroll {
            panel.follow_bottom = true;
        }
    }
}

pub(crate) fn rect_contains(area: Rect, col: u16, row: u16) -> bool {
    area.width > 0
        && area.height > 0
        && col >= area.x
        && col < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

pub(crate) fn chat_scroll_to(target: u16, scroll: &mut u16, follow_bottom: &mut bool, max_scroll: u16) {
    *scroll = target.min(max_scroll);
    *follow_bottom = *scroll >= max_scroll;
}

pub(crate) fn scroll_from_track_y(y: u16, area: Rect, max_scroll: u16) -> u16 {
    let top = area.y.saturating_add(1);
    let track_h = area.height.saturating_sub(2).max(1);
    let rel = y.saturating_sub(top).min(track_h.saturating_sub(1));
    if max_scroll == 0 || track_h <= 1 {
        return 0;
    }
    ((rel as u32 * max_scroll as u32) / (track_h.saturating_sub(1) as u32)) as u16
}

pub(crate) fn scrollbar_track_hit(col: u16, row: u16, area: Rect) -> bool {
    if area.width == 0 || area.height < 3 {
        return false;
    }
    let track_col = area.x.saturating_add(area.width.saturating_sub(1));
    let top = area.y.saturating_add(1);
    let bottom = area.y.saturating_add(area.height.saturating_sub(2));
    col == track_col && row >= top && row <= bottom
}

pub(crate) fn handle_chat_mouse(
    kind: MouseEventKind,
    col: u16,
    row: u16,
    chat_area: Rect,
    max_scroll: u16,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    dragging: &mut bool,
) {
    match kind {
        MouseEventKind::ScrollUp => {
            chat_scroll_by(-1, scroll, follow_bottom, max_scroll);
        }
        MouseEventKind::ScrollDown => {
            chat_scroll_by(1, scroll, follow_bottom, max_scroll);
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if scrollbar_track_hit(col, row, chat_area) {
                *dragging = true;
                let target = scroll_from_track_y(row, chat_area, max_scroll);
                chat_scroll_to(target, scroll, follow_bottom, max_scroll);
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if *dragging {
                let target = scroll_from_track_y(row, chat_area, max_scroll);
                chat_scroll_to(target, scroll, follow_bottom, max_scroll);
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            *dragging = false;
        }
        _ => {}
    }
}

pub(crate) fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;
    Ok(())
}

