//! 整帧绘制。
use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_frame(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    input: &mut InputState,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    last_chat_max_scroll: &mut u16,
    scrollbar_state: &mut ScrollbarState,
    last_chat_area: &mut Rect,
    last_thinking_area: &mut Rect,
    last_thinking_max_scroll: &mut u16,
    last_chat_inner_w: &mut u16,
    last_chat_inner_h: &mut u16,
    thinking_panel: &mut ThinkingPanel,
    jump_list: &mut JumpListState,
    goal_dock_tick: u8,
    generating: bool,
    confirming: bool,
    picking_session: bool,
    picking_rewind: bool,
    queue: &VecDeque<String>,
) -> Result<()> {
terminal.draw(|f| {
let session_popup_h = if let UiMode::PickingSession { sessions, .. } = &ui_mode {
    let visible = (sessions.len().min(8) as u16).max(1);
    visible.saturating_add(2)
} else if let UiMode::PickingRewind { items, .. } = &ui_mode {
    let visible = (items.len().min(8) as u16).max(1);
    visible.saturating_add(2)
} else if let UiMode::AwaitingUserInput { overlay, .. } = &ui_mode {
    overlay.preferred_height()
} else {
    0
};
let complete_popup_h = if session_popup_h > 0 {
    0
} else {
    input
        .popup
        .as_ref()
        .map(|p| {
            let visible = (p.items.len().min(5) as u16).max(1);
            visible.saturating_add(2)
        })
        .unwrap_or(0)
};
let popup_h = session_popup_h.max(complete_popup_h);
let wrap_w = f.area().width.saturating_sub(2).max(1);
let content_rows = input.wrapped_line_count(wrap_w).max(1);
let goal_h = goal_dock_height(params.session_meta.goal.as_ref());
// 留给聊天 Min(3) + 状态栏 1 + goal 坞；上限随终端增高但不超过 12
let reserved = 4u16.saturating_add(goal_h);
let max_h = f.area().height.saturating_sub(reserved).clamp(3, 12);
let input_h = (content_rows + 2).clamp(3, max_h);

let chunks = Layout::default()
    .direction(Direction::Vertical)
    .constraints([
        Constraint::Min(3),
        Constraint::Length(goal_h),
        Constraint::Length(popup_h),
        Constraint::Length(input_h),
        Constraint::Length(1),
    ])
    .split(f.area());

let _ = jump_refresh_turns(jump_list, lines);
let turn_n = jump_list.turns.len();
let jump_side_w = jump_list_side_width(chunks[0].width, turn_n, jump_list.expanded);
let panel_w = if thinking_panel.visible() {
    thinking_panel_width(chunks[0].width.saturating_sub(jump_side_w))
} else {
    0
};

let (jump_area, chat_area, thinking_area) = {
    let mut constraints = Vec::new();
    if jump_side_w > 0 {
        constraints.push(Constraint::Length(jump_side_w));
    }
    constraints.push(Constraint::Min(16));
    if panel_w > 0 {
        constraints.push(Constraint::Length(panel_w));
    }
    let row = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(chunks[0]);
    let mut idx = 0usize;
    let ja = if jump_side_w > 0 {
        let a = row[idx];
        idx += 1;
        a
    } else {
        Rect::default()
    };
    let ca = row[idx];
    idx += 1;
    let ta = if panel_w > 0 {
        row[idx]
    } else {
        Rect::default()
    };
    (ja, ca, ta)
};
*last_thinking_area = thinking_area;

if jump_side_w > 0 {
    // 侧栏常驻：浮层收起（防止窄屏展开后加宽终端，键盘仍被浮层抢走）
    jump_list.expanded = false;
    render_jump_list(f, jump_area, jump_list);
    jump_list.title_hit = Rect::default();
} else {
    jump_list.list_area = Rect::default();
    jump_list.visible_hits.clear();
    jump_list.inner_y = 0;
    let show_title = turn_n > 0;
    jump_list.title_hit = jump_title_hit_rect(chat_area, show_title);
}

let chat_inner_w = chat_area.width.saturating_sub(2).max(1);
let chat_inner_h = chat_area.height.saturating_sub(2).max(1);
*last_chat_inner_w = chat_inner_w;
*last_chat_inner_h = chat_inner_h;

// 渲染缓存 + 前缀和：每条行数（软折行）逐条缓存，与渲染同源
let block_starts: Vec<bool> = (0..lines.len())
    .map(|i| is_assistant_block_start(lines, i))
    .collect();
let mut row_prefix: Vec<usize> = Vec::with_capacity(lines.len() + 1);
row_prefix.push(0usize);
let mut chat_rows: usize = 0;
for (i, l) in lines.iter_mut().enumerate() {
    chat_rows = chat_rows
        .saturating_add(l.get_or_render(chat_inner_w, block_starts[i]).row_count as usize);
    row_prefix.push(chat_rows);
}
let max_scroll = chat_rows.saturating_sub(chat_inner_h as usize) as u16;
*last_chat_max_scroll = max_scroll;
*last_chat_area = chat_area;
if *follow_bottom {
    *scroll = max_scroll;
} else {
    *scroll = (*scroll).min(max_scroll);
}
*scrollbar_state = std::mem::take(scrollbar_state)
    .content_length(max_scroll as usize)
    .position((*scroll) as usize);

let jump_hint = jump_title_hint(turn_n, jump_side_w, jump_list.expanded);
let title: String = if picking_session {
    "虚静 · 选择会话 ↑↓ Enter确认 Esc取消".into()
} else if picking_rewind {
    "虚静 · 改口重发 ↑↓ Enter确认 Esc取消".into()
} else if confirming {
    "虚静 · 问答卡片 ↑↓选择 Enter确认 Tab备注 Esc取消".into()
} else if let UiMode::Extracting { .. } = &ui_mode {
    "虚静 · 文风提取中 (Esc取消)".into()
} else if let UiMode::Auditing { tool, .. } = &ui_mode {
    format!("虚静 · {tool} 运行中 (Esc取消等待)")
} else if let UiMode::GoalGateJudging { .. } = &ui_mode {
    "虚静 · Goal 代确认中 (Esc取消)".into()
} else if let UiMode::Generating { phase, .. } = &ui_mode {
    match phase {
        TurnPhase::Streaming => {
            "虚静 · 生成中 (Esc中断 / Enter纠偏 / Tab排队)".into()
        }
        TurnPhase::ToolCalling => {
            "虚静 · 工具调用中 (Esc中断 / Enter排队)".into()
        }
        TurnPhase::Extracting => {
            "虚静 · 状态提取中 (Esc中断 / Enter排队)".into()
        }
    }
} else if turn_n > 0 && jump_side_w == 0 {
    format!("回合 · 虚静 · Tab补全 ↑↓选择{jump_hint}")
} else {
    format!("虚静 · Tab补全 ↑↓选择{jump_hint}")
};
// 只裁剪可见 ChatLine 区间渲染，避免每帧全量软折行
let (lo, hi, scroll_offset) = visible_chat_slice(&row_prefix, *scroll, chat_inner_h);
let mut visible_text: Vec<Line> = Vec::new();
for l in &lines[lo..hi] {
    if let Some(c) = &l.rendered {
        visible_text.extend(c.lines.iter().cloned());
    }
}
f.render_widget(
    Paragraph::new(visible_text)
        .block(Block::default().borders(Borders::ALL).title(title))
        .wrap(Wrap { trim: false })
        .scroll((scroll_offset, 0)),
    chat_area,
);
f.render_stateful_widget(
    Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(Some("▲"))
        .end_symbol(Some("▼"))
        .thumb_symbol("█"),
    chat_area,
    scrollbar_state,
);

if panel_w > 0 && thinking_area.width > 0 {
    let think_inner_w = thinking_area.width.saturating_sub(2).max(1);
    let think_inner_h = thinking_area.height.saturating_sub(2).max(1);
    let think_rows = Paragraph::new(thinking_panel.text.as_str())
        .wrap(Wrap { trim: false })
        .line_count(think_inner_w) as u16;
    let think_max = think_rows.saturating_sub(think_inner_h);
    *last_thinking_max_scroll = think_max;
    if thinking_panel.follow_bottom {
        thinking_panel.scroll = think_max;
    } else {
        thinking_panel.scroll = clamp_thinking_scroll(thinking_panel.scroll, think_max);
    }
    f.render_widget(
        Paragraph::new(thinking_panel.text.as_str())
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("思维链 · 不入库")
                    .border_style(Style::default().fg(Color::Magenta)),
            )
            .style(
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::ITALIC),
            )
            .wrap(Wrap { trim: false })
            .scroll((thinking_panel.scroll, 0)),
        thinking_area,
    );
} else {
    *last_thinking_max_scroll = 0;
}

// 窄终端浮层列表 + 悬停缩略（盖在主区之上）
render_jump_overlay_list(f, chunks[0], jump_list);
render_jump_hover_preview(f, jump_list, lines, chunks[0]);

// Goal 进度固定坞（主窗下方）
if goal_h > 0 {
    if let Some(goal) = params.session_meta.goal.as_ref() {
        let dock_w = chunks[1].width.saturating_sub(2).max(1);
        let dock_lines = render_goal_dock_lines(goal, goal_dock_tick, dock_w);
        let border_fg = goal_dock_border_color(goal);
        f.render_widget(
            Paragraph::new(dock_lines)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(goal_dock_block_title(goal))
                        .border_style(Style::default().fg(border_fg)),
                )
                .wrap(Wrap { trim: false }),
            chunks[1],
        );
    }
}

// 会话选择 / 补全预览栏
if popup_h > 0 {
    if let UiMode::PickingSession {
        sessions,
        selected,
    } = &ui_mode
    {
        let mut popup_lines: Vec<Line> = Vec::new();
        let max_show = 8usize;
        let start = selected
            .saturating_sub(max_show.saturating_sub(1) / 2)
            .min(sessions.len().saturating_sub(max_show));
        for (i, m) in sessions.iter().enumerate().skip(start).take(max_show) {
            let is_sel = i == *selected;
            let mark = if is_sel { "› " } else { "  " };
            let style = if is_sel {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            let preview = if m.last_user_preview.is_empty() {
                "（无用户输入）"
            } else {
                m.last_user_preview.as_str()
            };
            let when = format_session_time(&m.updated_at);
            popup_lines.push(Line::from(Span::styled(
                format!("{mark}{preview} · turns={} · {when}", m.turn_count),
                style,
            )));
        }
        f.render_widget(
            Paragraph::new(popup_lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!("会话 ({}/{})", selected + 1, sessions.len())),
            ),
            chunks[2],
        );
    } else if let UiMode::PickingRewind { items, selected } = &ui_mode {
        let mut popup_lines: Vec<Line> = Vec::new();
        let max_show = 8usize;
        let start = selected
            .saturating_sub(max_show.saturating_sub(1) / 2)
            .min(items.len().saturating_sub(max_show));
        for (i, (turn, preview, _)) in items.iter().enumerate().skip(start).take(max_show)
        {
            let is_sel = i == *selected;
            let mark = if is_sel { "› " } else { "  " };
            let style = if is_sel {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            let text = if preview.is_empty() {
                "（空）"
            } else {
                preview.as_str()
            };
            popup_lines.push(Line::from(Span::styled(
                format!("{mark}turn {turn} · {text}"),
                style,
            )));
        }
        f.render_widget(
            Paragraph::new(popup_lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!("回退到 ({}/{})", selected + 1, items.len())),
            ),
            chunks[2],
        );
    } else if let UiMode::AwaitingUserInput { overlay, .. } = ui_mode {
        overlay.render(f, chunks[2]);
    } else if let Some(ref popup) = input.popup {
        let mut popup_lines: Vec<Line> = Vec::new();
        let max_show = 5usize;
        let start = popup
            .selected
            .saturating_sub(max_show.saturating_sub(1) / 2)
            .min(popup.items.len().saturating_sub(max_show));
        for (i, item) in popup.items.iter().enumerate().skip(start).take(max_show) {
            let selected = i == popup.selected;
            let mark = if selected { "› " } else { "  " };
            let style = if selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            let detail = if item.detail.is_empty() {
                String::new()
            } else {
                format!("  {}", item.detail)
            };
            popup_lines.push(Line::from(Span::styled(
                format!("{mark}{}{detail}", item.label),
                style,
            )));
        }
        f.render_widget(
            Paragraph::new(popup_lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!("补全 ({})", popup.items.len())),
            ),
            chunks[2],
        );
    }
}

let qn = queue.len();
let input_title: String = if confirming {
    "确认 [y/Enter] [n/Esc]".into()
} else if generating {
    format!("输入(队列{qn})")
} else {
    "输入".into()
};

// 输入行：正文 + ghost；按显示宽度预折行（勿用 WordWrapper，否则 `/goal ` 后整段中文被整词挤下行）
let ghost = input
    .popup
    .as_ref()
    .map(|p| p.ghost_suffix(&input.text))
    .unwrap_or_default();
let inner = chunks[3].inner(ratatui::layout::Margin {
    horizontal: 1,
    vertical: 1,
});
let input_lines = build_input_lines(&input.text, input.cursor, &ghost, inner.width);
f.render_widget(
    Paragraph::new(input_lines)
        .block(Block::default().borders(Borders::ALL).title(input_title)),
    chunks[3],
);

// 闪烁光标（列宽按 Unicode 显示宽度，CJK 为 2）
let (row, col) = input.cursor_row_col_wrapped(inner.width);
let cx = inner.x.saturating_add(col);
let cy = inner.y.saturating_add(row);
if input.blink_on
    && cx < inner.x.saturating_add(inner.width)
    && cy < inner.y.saturating_add(inner.height)
{
    f.set_cursor_position((cx, cy));
}

let budget = ((params.window_tokens as f64) * params.budget_ratio) as u32;
let wb_hint = if params.status.worldbuild_status == "complete" {
    String::new()
} else if params.status.worldbuild_progress.is_empty() {
    format!(" │ 设定未完成({})", params.status.worldbuild_status)
} else {
    format!(
        " │ 设定{} {}",
        params.status.worldbuild_status, params.status.worldbuild_progress
    )
};
let ol_hint = if params.status.agent_thread == "outline"
    || !params.status.outline_progress.is_empty()
{
    if params.status.outline_progress.is_empty() {
        format!(" │ 大纲({})", params.status.outline_status)
    } else {
        format!(
            " │ 大纲{} {}",
            params.status.outline_status, params.status.outline_progress
        )
    }
} else {
    String::new()
};
let goal_hint = params
    .session_meta
    .goal
    .as_ref()
    .filter(|g| !g.status.is_terminal())
    .map(|g| {
        format!(
            " │ goal:{} {}",
            g.status.as_str(),
            g.short_objective(16)
        )
    })
    .unwrap_or_default();
let bar = format!(
    " {name} │ {sess} │ {agent} │ {profile}:{provider}/{model} │ {sandbox} × {approval} │ ctx≈{ctx}/{budget}{wb}{ol}{goal} │ DB{db} ",
    name = params.status.project_name,
    sess = params.status.session_short,
    agent = params.status.agent_thread,
    profile = params.status.profile,
    provider = params.status.provider,
    model = params.status.model,
    sandbox = params.status.sandbox,
    approval = params.status.approval,
    ctx = params.status.last_ctx_tokens,
    wb = wb_hint,
    ol = ol_hint,
    goal = goal_hint,
    db = if params.status.db_ok { "✓" } else { "!" },
);
f.render_widget(
    Paragraph::new(bar).style(Style::default().bg(Color::DarkGray).fg(Color::White)),
    chunks[4],
);
})?;
    Ok(())
}
