//! 本会话回合列表：悬停缩略、点击跳转（只滚不改历史）。
use super::*;

/// 一轮：用户输入 + 紧随的回复块。
#[derive(Debug, Clone)]
pub(crate) struct JumpTurn {
    /// 用户 `ChatLine` 下标。
    pub user_line_idx: usize,
    /// 回复块首行（CraftCheck / Narrative）；无则仅用户。
    pub reply_line_idx: Option<usize>,
    pub user_preview: String,
    #[allow(dead_code)] // 列表行目前只展示用户预览；缩略浮层读原文
    pub reply_preview: String,
}

/// 左侧回合列表交互态（随主循环存活）。
#[derive(Debug, Default)]
pub(crate) struct JumpListState {
    pub turns: Vec<JumpTurn>,
    /// 列表内部滚动（行下标起点）。
    pub scroll: u16,
    /// 鼠标悬停的回合下标。
    pub hover: Option<usize>,
    /// 键盘选中（浮层展开时）；与 hover 独立。
    pub selected: Option<usize>,
    /// 窄终端：列表收起，点标题「回合」临时展开为浮层。
    pub expanded: bool,
    /// 上一帧列表绘制区（含边框）。
    pub list_area: Rect,
    /// 内区首行屏幕 y（与 visible_hits 对齐）。
    pub inner_y: u16,
    /// 本帧内区可见行 → `turns` 下标（一行一回合，防折行错位）。
    pub visible_hits: Vec<usize>,
    /// 聊框标题「回合」可点热区（列表收起时）。
    pub title_hit: Rect,
    /// 是否已开 all-motion（Unix 1003）。
    pub motion_enabled: bool,
}

pub(crate) const JUMP_LIST_WIDTH: u16 = 22;
pub(crate) const JUMP_NARROW_THRESHOLD: u16 = 80;
pub(crate) const JUMP_PREVIEW_W: u16 = 36;
pub(crate) const JUMP_PREVIEW_H: u16 = 10;

fn is_reply_kind(k: &LineKind) -> bool {
    matches!(k, LineKind::Narrative | LineKind::CraftCheck)
}

/// 从聊天行收集回合锚点（用户 + 紧随回复）。
pub(crate) fn collect_jump_turns(lines: &[ChatLine]) -> Vec<JumpTurn> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        if !matches!(lines[i].kind, LineKind::User) {
            i += 1;
            continue;
        }
        let user_line_idx = i;
        let user_preview = truncate_display_width(lines[i].text.trim(), 16);
        i += 1;
        let mut reply_line_idx = None;
        let mut reply_preview = String::new();
        while i < lines.len() && is_reply_kind(&lines[i].kind) {
            if reply_line_idx.is_none() {
                reply_line_idx = Some(i);
                reply_preview = truncate_display_width(lines[i].text.trim(), 24);
            }
            i += 1;
        }
        out.push(JumpTurn {
            user_line_idx,
            reply_line_idx,
            user_preview: if user_preview.is_empty() {
                "（空）".into()
            } else {
                user_preview
            },
            reply_preview,
        });
    }
    out
}

/// 左侧列表占用宽度；0 = 不画侧栏（窄终端用浮层，或无回合）。
pub(crate) fn jump_list_side_width(total_w: u16, turn_count: usize, _expanded: bool) -> u16 {
    if turn_count == 0 {
        return 0;
    }
    // 窄屏始终浮层展开，不占侧栏
    if total_w < JUMP_NARROW_THRESHOLD {
        return 0;
    }
    if total_w < JUMP_LIST_WIDTH.saturating_add(20) {
        return 0;
    }
    JUMP_LIST_WIDTH.min(total_w.saturating_sub(16))
}

/// 窄终端且有回合时，聊框标题可显示「回合」入口。
pub(crate) fn jump_title_hint(turn_count: usize, side_w: u16, expanded: bool) -> &'static str {
    if turn_count == 0 {
        return "";
    }
    if side_w > 0 {
        return " · 左侧悬停预览/点击跳转";
    }
    if expanded {
        " · Esc收起回合列表"
    } else {
        " · 点「回合」打开列表"
    }
}

/// 将 `line_idx` 顶对齐到视口。
pub(crate) fn scroll_chat_to_line(
    row_prefix: &[usize],
    line_idx: usize,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    max_scroll: u16,
) {
    if line_idx >= row_prefix.len().saturating_sub(1) {
        return;
    }
    let target = row_prefix[line_idx].min(max_scroll as usize) as u16;
    chat_scroll_to(target, scroll, follow_bottom, max_scroll);
}

/// 列表内可见行数（不含边框）。
pub(crate) fn jump_list_inner_h(area: Rect) -> u16 {
    area.height.saturating_sub(2).max(1)
}

/// 按终端显示列宽截断（CJK=2），保证列表一行一项不折行。
pub(crate) fn truncate_display_width(s: &str, max_cols: u16) -> String {
    let max = max_cols.max(1) as usize;
    let mut out = String::new();
    let mut cols = 0usize;
    for ch in s.chars() {
        let w = InputState::display_width(ch).max(1) as usize;
        if cols.saturating_add(w) <= max {
            out.push(ch);
            cols = cols.saturating_add(w);
            continue;
        }
        // 装不下当前字：回退腾出 1 列放「…」
        while !out.is_empty() && cols.saturating_add(1) > max {
            if let Some(last) = out.chars().last() {
                let lw = InputState::display_width(last).max(1) as usize;
                out.pop();
                cols = cols.saturating_sub(lw);
            } else {
                break;
            }
        }
        if cols.saturating_add(1) <= max {
            out.push('…');
        }
        break;
    }
    out
}

/// 鼠标 y → 回合下标（相对 list_area 内区；优先用本帧 visible_hits）。
pub(crate) fn jump_hit_from_state(state: &JumpListState, col: u16, row: u16) -> Option<usize> {
    if state.list_area.width == 0 || state.visible_hits.is_empty() {
        return None;
    }
    if !rect_contains(state.list_area, col, row) {
        return None;
    }
    let inner_y = if state.inner_y >= state.list_area.y && state.inner_y > 0 {
        state.inner_y
    } else {
        state.list_area.y.saturating_add(1)
    };
    if row < inner_y {
        return None;
    }
    let rel = row.saturating_sub(inner_y) as usize;
    state.visible_hits.get(rel).copied()
}

pub(crate) fn jump_list_scroll_by(state: &mut JumpListState, delta: i32) {
    let n = state.turns.len();
    if n == 0 {
        state.scroll = 0;
        return;
    }
    let inner = jump_list_inner_h(state.list_area) as usize;
    let max_scroll = n.saturating_sub(inner.max(1));
    if delta < 0 {
        state.scroll = state.scroll.saturating_sub((-delta) as u16);
    } else if delta > 0 {
        state.scroll = state
            .scroll
            .saturating_add(delta as u16)
            .min(max_scroll as u16);
    }
}

pub(crate) fn jump_ensure_selected_visible(state: &mut JumpListState) {
    let Some(sel) = state.selected else {
        return;
    };
    let inner = jump_list_inner_h(state.list_area) as usize;
    if inner == 0 {
        return;
    }
    let start = state.scroll as usize;
    let end = start.saturating_add(inner);
    if sel < start {
        state.scroll = sel as u16;
    } else if sel >= end {
        state.scroll = sel.saturating_add(1).saturating_sub(inner) as u16;
    }
}

/// 刷新回合列表；悬停失效则清空。返回悬停是否变化（需重绘）。
pub(crate) fn jump_refresh_turns(state: &mut JumpListState, lines: &[ChatLine]) -> bool {
    state.turns = collect_jump_turns(lines);
    let n = state.turns.len();
    let mut changed = false;
    if let Some(h) = state.hover {
        if h >= n {
            state.hover = None;
            changed = true;
        }
    }
    if let Some(s) = state.selected {
        if s >= n {
            state.selected = if n == 0 { None } else { Some(n - 1) };
            changed = true;
        }
    }
    let inner = jump_list_inner_h(state.list_area) as usize;
    let max_scroll = n.saturating_sub(inner.max(1));
    if state.scroll as usize > max_scroll {
        state.scroll = max_scroll as u16;
        changed = true;
    }
    changed
}

/// 处理列表区鼠标；返回是否消费事件、是否需要重绘。
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_jump_mouse(
    state: &mut JumpListState,
    kind: MouseEventKind,
    col: u16,
    row: u16,
    lines: &mut [ChatLine],
    chat_inner_w: u16,
    chat_inner_h: u16,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    last_chat_max_scroll: u16,
) -> (bool, bool) {
    // 标题「回合」热区：展开浮层
    if matches!(kind, MouseEventKind::Down(MouseButton::Left))
        && state.title_hit.width > 0
        && rect_contains(state.title_hit, col, row)
    {
        state.expanded = !state.expanded;
        if state.expanded && state.selected.is_none() && !state.turns.is_empty() {
            state.selected = Some(state.turns.len().saturating_sub(1));
        }
        return (true, true);
    }

    let on_list = state.list_area.width > 0 && rect_contains(state.list_area, col, row);
    if !on_list {
        if state.hover.take().is_some() {
            return (false, true);
        }
        return (false, false);
    }

    match kind {
        MouseEventKind::ScrollUp => {
            jump_list_scroll_by(state, -1);
            (true, true)
        }
        MouseEventKind::ScrollDown => {
            jump_list_scroll_by(state, 1);
            (true, true)
        }
        MouseEventKind::Moved => {
            let hit = jump_hit_from_state(state, col, row);
            if state.hover != hit {
                state.hover = hit;
                (true, true)
            } else {
                (true, false)
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(idx) = jump_hit_from_state(state, col, row) {
                state.hover = Some(idx);
                state.selected = Some(idx);
                jump_to_turn(
                    state,
                    idx,
                    lines,
                    chat_inner_w,
                    chat_inner_h,
                    scroll,
                    follow_bottom,
                    last_chat_max_scroll,
                );
                (true, true)
            } else {
                (true, false)
            }
        }
        _ => (true, false),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn jump_to_turn(
    state: &JumpListState,
    idx: usize,
    lines: &mut [ChatLine],
    chat_inner_w: u16,
    chat_inner_h: u16,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    _last_chat_max_scroll: u16,
) {
    let Some(turn) = state.turns.get(idx) else {
        return;
    };
    let line_idx = turn.user_line_idx;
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
    scroll_chat_to_line(&row_prefix, line_idx, scroll, follow_bottom, max_scroll);
}

/// 键盘：浮层展开时 ↑↓ / Enter / Esc。
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_jump_keys(
    state: &mut JumpListState,
    code: KeyCode,
    lines: &mut [ChatLine],
    chat_inner_w: u16,
    chat_inner_h: u16,
    scroll: &mut u16,
    follow_bottom: &mut bool,
    last_chat_max_scroll: u16,
) -> bool {
    if !state.expanded {
        return false;
    }
    match code {
        KeyCode::Esc => {
            state.expanded = false;
            state.hover = None;
            true
        }
        KeyCode::Up => {
            let n = state.turns.len();
            if n == 0 {
                return true;
            }
            let cur = state.selected.unwrap_or(n.saturating_sub(1));
            state.selected = Some(cur.saturating_sub(1));
            state.hover = state.selected;
            jump_ensure_selected_visible(state);
            true
        }
        KeyCode::Down => {
            let n = state.turns.len();
            if n == 0 {
                return true;
            }
            let cur = state.selected.unwrap_or(0);
            state.selected = Some((cur + 1).min(n.saturating_sub(1)));
            state.hover = state.selected;
            jump_ensure_selected_visible(state);
            true
        }
        KeyCode::Enter => {
            if let Some(idx) = state.selected.or(state.hover) {
                jump_to_turn(
                    state,
                    idx,
                    lines,
                    chat_inner_w,
                    chat_inner_h,
                    scroll,
                    follow_bottom,
                    last_chat_max_scroll,
                );
            }
            true
        }
        _ => false,
    }
}

/// 绘制左侧回合列表；写入 `state.list_area` 与 `visible_hits`。
pub(crate) fn render_jump_list(f: &mut Frame, area: Rect, state: &mut JumpListState) {
    state.list_area = area;
    state.visible_hits.clear();
    state.inner_y = 0;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let n = state.turns.len();
    let title = format!("回合 ({n})");
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(area);
    f.render_widget(block, area);
    state.inner_y = inner.y;

    let inner_h = inner.height.max(1) as usize;
    let max_scroll = n.saturating_sub(inner_h);
    if state.scroll as usize > max_scroll {
        state.scroll = max_scroll as u16;
    }
    let start = state.scroll as usize;
    let highlight = state.hover.or(state.selected);
    // 「› 」占 2 列；按内宽截断，禁止折行导致命中错位
    let label_cols = inner.width.saturating_sub(2).max(1);

    let mut rows: Vec<Line> = Vec::new();
    for (i, turn) in state.turns.iter().enumerate().skip(start).take(inner_h) {
        let is_hi = Some(i) == highlight;
        let mark = if is_hi { "› " } else { "  " };
        let style = if is_hi {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Yellow)
        };
        let preview = truncate_display_width(&turn.user_preview, label_cols);
        let label = format!("{mark}{preview}");
        rows.push(Line::from(Span::styled(label, style)));
        state.visible_hits.push(i);
    }
    // 不用 Wrap：一行一回合，与 visible_hits 严格对齐
    f.render_widget(Paragraph::new(rows), inner);
}

/// 悬停缩略浮层（列表右侧）。
pub(crate) fn render_jump_hover_preview(
    f: &mut Frame,
    state: &JumpListState,
    lines: &[ChatLine],
    parent: Rect,
) {
    let Some(idx) = state.hover else {
        return;
    };
    let Some(turn) = state.turns.get(idx) else {
        return;
    };
    if state.list_area.width == 0 {
        return;
    }
    let pw = JUMP_PREVIEW_W.min(parent.width.saturating_sub(2).max(20));
    let ph = JUMP_PREVIEW_H.min(parent.height.saturating_sub(1).max(6));
    let px = state
        .list_area
        .x
        .saturating_add(state.list_area.width)
        .min(parent.x.saturating_add(parent.width.saturating_sub(pw)));
    let py = state.list_area.y.min(parent.y.saturating_add(
        parent.height.saturating_sub(ph),
    ));
    let area = Rect {
        x: px,
        y: py,
        width: pw,
        height: ph,
    };
    f.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" 缩略 · 点击跳转 ")
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let half = (inner.height / 2).max(1);
    let user_area = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: half,
    };
    let reply_area = Rect {
        x: inner.x,
        y: inner.y.saturating_add(half),
        width: inner.width,
        height: inner.height.saturating_sub(half),
    };

    let user_body = lines
        .get(turn.user_line_idx)
        .map(|l| l.text.as_str())
        .unwrap_or("");
    let reply_body = turn
        .reply_line_idx
        .and_then(|i| lines.get(i))
        .map(|l| l.text.as_str())
        .unwrap_or("（尚无回复）");

    let user_lines = preview_block_lines("你", user_body, Color::Yellow, user_area.width, half);
    let reply_lines = preview_block_lines(
        "虚静",
        reply_body,
        Color::Green,
        reply_area.width,
        reply_area.height,
    );
    f.render_widget(
        Paragraph::new(user_lines).wrap(Wrap { trim: false }),
        user_area,
    );
    f.render_widget(
        Paragraph::new(reply_lines).wrap(Wrap { trim: false }),
        reply_area,
    );
}

fn preview_block_lines(
    label: &str,
    body: &str,
    color: Color,
    width: u16,
    max_rows: u16,
) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    out.push(Line::from(Span::styled(
        format!("▌ {label}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
    let wrap_w = width.saturating_sub(2).max(8);
    let body_rows = max_rows.saturating_sub(1).max(1) as usize;
    let wrapped = InputState::wrap_to_display_lines(body.trim(), wrap_w);
    for (i, row) in wrapped.into_iter().take(body_rows).enumerate() {
        let text = if i + 1 == body_rows && body.chars().count() > wrap_w as usize * body_rows {
            let mut t: String = row.chars().take(wrap_w.saturating_sub(1) as usize).collect();
            t.push('…');
            t
        } else {
            row
        };
        out.push(Line::from(Span::styled(
            format!("│ {text}"),
            Style::default().fg(color),
        )));
    }
    out
}

/// 窄终端展开时的浮层列表（盖住聊天左侧）。
pub(crate) fn render_jump_overlay_list(f: &mut Frame, parent: Rect, state: &mut JumpListState) {
    if !state.expanded || parent.width >= JUMP_NARROW_THRESHOLD {
        return;
    }
    let w = JUMP_LIST_WIDTH.min(parent.width.saturating_sub(2).max(12));
    let h = parent.height.clamp(6, 16);
    let area = Rect {
        x: parent.x,
        y: parent.y,
        width: w,
        height: h,
    };
    f.render_widget(Clear, area);
    render_jump_list(f, area, state);
}

/// 聊框标题「回合」热区（收起时）。
pub(crate) fn jump_title_hit_rect(chat_area: Rect, show: bool) -> Rect {
    if !show || chat_area.width < 8 {
        return Rect::default();
    }
    // 标题栏左侧约「回合」两字宽
    Rect {
        x: chat_area.x.saturating_add(1),
        y: chat_area.y,
        width: 4,
        height: 1,
    }
}

/// 开/关 all-motion（CSI ?1003），列表可见时开。
pub(crate) fn sync_jump_mouse_motion(
    out: &mut impl std::io::Write,
    state: &mut JumpListState,
    list_visible: bool,
) {
    if list_visible && !state.motion_enabled {
        let _ = write!(out, "\x1b[?1003h");
        let _ = std::io::Write::flush(out);
        state.motion_enabled = true;
    } else if !list_visible && state.motion_enabled {
        let _ = write!(out, "\x1b[?1003l");
        let _ = std::io::Write::flush(out);
        state.motion_enabled = false;
    }
}

/// 该行是否为回复块首行（前一条不是 Narrative/CraftCheck）。
pub(crate) fn is_assistant_block_start(lines: &[ChatLine], idx: usize) -> bool {
    if idx >= lines.len() || !is_reply_kind(&lines[idx].kind) {
        return false;
    }
    if idx == 0 {
        return true;
    }
    !is_reply_kind(&lines[idx - 1].kind)
}
