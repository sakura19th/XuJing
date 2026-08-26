//! 键鼠 / 粘贴输入分发。
use super::*;

/// 一次输入 tick 结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputTick {
    /// poll 超时，无事件。
    Idle,
    /// 处理了键鼠/粘贴，需要重绘。
    Event,
    /// Ctrl+C 退出。
    Exit,
}

/// 处理一次输入 tick（含 poll 超时）。返回 true 表示应退出主循环。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle_input_tick(
    paste_burst: &mut PasteBurst,
    input: &mut InputState,
    input_history: &mut InputHistory,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    queue: &mut VecDeque<String>,
    _extract_preview: &mut ExtractPreviewState,
    thinking_panel: &mut ThinkingPanel,
    jump_list: &mut JumpListState,
    follow_bottom: &mut bool,
    scroll: &mut u16,
    last_chat_max_scroll: u16,
    last_chat_area: Rect,
    last_thinking_area: Rect,
    last_thinking_max_scroll: u16,
    last_chat_inner_w: u16,
    last_chat_inner_h: u16,
    scrollbar_dragging: &mut bool,
    turn: &mut u32,
    _generating: bool,
    _confirming: bool,
) -> Result<InputTick> {
if !event::poll(std::time::Duration::from_millis(50))? {
    flush_paste_burst_due(paste_burst, input);
    return Ok(InputTick::Idle);
}
let ev = event::read()?;
if let Event::Mouse(mouse) = ev {
    let (consumed, redraw) = handle_jump_mouse(
        jump_list,
        mouse.kind,
        mouse.column,
        mouse.row,
        lines,
        last_chat_inner_w,
        last_chat_inner_h,
        scroll,
        follow_bottom,
        last_chat_max_scroll,
    );
    if consumed {
        return Ok(if redraw {
            InputTick::Event
        } else {
            InputTick::Idle
        });
    }
    if thinking_panel.visible()
        && rect_contains(last_thinking_area, mouse.column, mouse.row)
    {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                thinking_scroll_by(-3, thinking_panel, last_thinking_max_scroll);
            }
            MouseEventKind::ScrollDown => {
                thinking_scroll_by(3, thinking_panel, last_thinking_max_scroll);
            }
            _ => {}
        }
    } else {
        handle_chat_mouse(
            mouse.kind,
            mouse.column,
            mouse.row,
            last_chat_area,
            last_chat_max_scroll,
            scroll,
            follow_bottom,
            scrollbar_dragging,
        );
    }
    return Ok(InputTick::Event);
}
if let Event::Paste(pasted) = ev {
    flush_paste_burst_now(paste_burst, input);
    paste_burst.clear_after_explicit_paste();
    input.handle_paste(pasted);
    input_history.on_edit();
    return Ok(InputTick::Event);
}
let Event::Key(key) = ev else {
    return Ok(InputTick::Event);
};
if key.kind != KeyEventKind::Press {
    return Ok(InputTick::Event);
}

if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
    return Ok(InputTick::Exit);
}

// 回合浮层展开时：↑↓ Enter Esc。仅 Idle 抢键：
// 生成中 Esc=中断、Enter=纠偏，选择器/问答卡片各有 ↑↓EnterEsc 语义，不可被浮层劫持
if matches!(ui_mode, UiMode::Idle)
    && handle_jump_keys(
        jump_list,
        key.code,
        lines,
        last_chat_inner_w,
        last_chat_inner_h,
        scroll,
        follow_bottom,
        last_chat_max_scroll,
    )
{
    return Ok(InputTick::Event);
}

// PgUp/PgDn：主聊翻页；思维链用 Alt+↑/↓ 或悬停滚轮
match key.code {
    KeyCode::PageUp => {
        let step = last_chat_inner_h.max(1) as i32;
        chat_scroll_by(-step, scroll, follow_bottom, last_chat_max_scroll);
        return Ok(InputTick::Event);
    }
    KeyCode::PageDown => {
        let step = last_chat_inner_h.max(1) as i32;
        chat_scroll_by(step, scroll, follow_bottom, last_chat_max_scroll);
        return Ok(InputTick::Event);
    }
    KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) && thinking_panel.visible() => {
        thinking_scroll_by(-1, thinking_panel, last_thinking_max_scroll);
        return Ok(InputTick::Event);
    }
    KeyCode::Down if key.modifiers.contains(KeyModifiers::ALT) && thinking_panel.visible() => {
        thinking_scroll_by(1, thinking_panel, last_thinking_max_scroll);
        return Ok(InputTick::Event);
    }
    _ => {}
}

// 会话选择器
if let UiMode::PickingSession {
    sessions,
    selected,
} = ui_mode
{
    match key.code {
        KeyCode::Esc => {
            *ui_mode = UiMode::Idle;
            lines.push(sys("已取消 resume。"));
        }
        KeyCode::Up => {
            let next = move_session_selection(*selected, sessions.len(), -1);
            if let UiMode::PickingSession { selected, .. } = ui_mode {
                *selected = next;
            }
        }
        KeyCode::Down => {
            let next = move_session_selection(*selected, sessions.len(), 1);
            if let UiMode::PickingSession { selected, .. } = ui_mode {
                *selected = next;
            }
        }
        KeyCode::Enter => {
            let id = sessions
                .get(clamp_session_selection(*selected, sessions.len()))
                .map(|m| m.id.clone());
            *ui_mode = UiMode::Idle;
            if let Some(id) = id {
                match apply_resume(
                    params,
                    &id,
                    lines,
                    turn,
                    follow_bottom,
                    ui_mode,
                    gen_tx,
                ) {
                    Ok(()) => {}
                    Err(e) => lines.push(err(e)),
                }
            }
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// 同会话回退选择器
if let UiMode::PickingRewind { items, selected } = ui_mode {
    match key.code {
        KeyCode::Esc => {
            *ui_mode = UiMode::Idle;
            lines.push(sys("已取消回退。"));
        }
        KeyCode::Up => {
            let next = move_session_selection(*selected, items.len(), -1);
            if let UiMode::PickingRewind { selected, .. } = ui_mode {
                *selected = next;
            }
        }
        KeyCode::Down => {
            let next = move_session_selection(*selected, items.len(), 1);
            if let UiMode::PickingRewind { selected, .. } = ui_mode {
                *selected = next;
            }
        }
        KeyCode::Enter => {
            let target = items
                .get(clamp_session_selection(*selected, items.len()))
                .cloned();
            *ui_mode = UiMode::Idle;
            if let Some((to_turn, preview, full_text)) = target {
                match apply_rewind(
                    params,
                    to_turn,
                    &preview,
                    &full_text,
                    lines,
                    turn,
                    follow_bottom,
                    input,
                ) {
                    Ok(()) => input_history.on_edit(),
                    Err(e) => lines.push(err(e)),
                }
            }
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// 统一问答卡片
if let UiMode::AwaitingUserInput { .. } = ui_mode {
    let action = if let UiMode::AwaitingUserInput { overlay, .. } = ui_mode {
        overlay.handle_key(key.code)
    } else {
        OverlayAction::Continue
    };
    match action {
        OverlayAction::Continue => {}
        OverlayAction::Cancel => {
            finish_user_input_cancel(
                ui_mode,
                lines,
                params,
                queue,
                turn,
                tools,
                gen_tx,
                follow_bottom,
                input,
            )
            .await;
        }
        OverlayAction::Submit => {
            finish_user_input_submit(
                ui_mode,
                lines,
                params,
                queue,
                turn,
                tools,
                gen_tx,
                follow_bottom,
                input,
            )
            .await;
        }
    }
    return Ok(InputTick::Event);
}

// 编辑审定：等待合并 brief
if matches!(ui_mode, UiMode::AwaitingEditorBrief) {
    match key.code {
        KeyCode::Esc => {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
            lines.push(sys("已取消合并审计。"));
            clear_editor_fix_state(params);
            *ui_mode = UiMode::Idle;
            input.clear();
        }
        KeyCode::Enter => {
            let Some(raw) = take_submit_on_enter(
                paste_burst,
                input,
                key.modifiers.contains(KeyModifiers::SHIFT),
            ) else {
                input_history.on_edit();
                return Ok(InputTick::Event);
            };
            let text = raw.trim().to_string();
            input.clear();
            if text.is_empty() {
                return Ok(InputTick::Event);
            }
            if text.starts_with('/') {
                lines.push(sys("请先输入合并审计要求（非斜杠指令），或 Esc 取消。"));
                return Ok(InputTick::Event);
            }
            *ui_mode = UiMode::Idle;
            params.status.agent_thread = "editor".into();
            params.session_force_main = false;
            clear_editor_fix_state(params);
            persist_agent_thread(params);
             *follow_bottom = true;
            lines.push(user_line(&text));
            start_generation(
                text,
                ui_mode,
                lines,
                turn,
                params,
                tools,
                gen_tx,
                follow_bottom,
            );
        }
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.contains(KeyModifiers::ALT)
            {
                flush_paste_burst_now(paste_burst, input);
                paste_burst.clear_window_after_non_char();
                return Ok(InputTick::Event);
            }
            apply_plain_char(paste_burst, input, c);
            input_history.on_edit();
        }
        KeyCode::Backspace => {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
            input.backspace();
            input_history.on_edit();
        }
        _ => {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
        }
    }
    return Ok(InputTick::Event);
}

// 斜杠审计中：Esc 取消等待
if let UiMode::Auditing { cancel, tool, .. } = ui_mode {
    match key.code {
        KeyCode::Esc => {
            cancel.store(true, Ordering::SeqCst);
            lines.push(sys(format!(
                "已取消等待 {tool}（后台可能仍跑完，结果将被忽略）。"
            )));
            *ui_mode = UiMode::Idle;
            input.clear();
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// Goal 代确认中：Esc 取消
if let UiMode::GoalGateJudging { cancel, .. } = ui_mode {
    match key.code {
        KeyCode::Esc => {
            cancel.store(true, Ordering::SeqCst);
            lines.push(sys("已取消 Goal 代确认。"));
            pause_active_goal(params, lines, "用户取消代确认");
            *ui_mode = UiMode::Idle;
            input.clear();
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// 文风提取中：Esc 取消
if let UiMode::Extracting { cancel } = ui_mode {
    match key.code {
        KeyCode::Esc => {
            cancel.store(true, Ordering::SeqCst);
            lines.push(sys("已请求取消提取…"));
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// 生成中（主输出可纠偏；状态提取中仅排队）
if let UiMode::Generating {
    cancel,
    turn: t,
    user_text,
    phase,
} = ui_mode
{
    match key.code {
        KeyCode::Esc => {
            cancel.store(true, Ordering::SeqCst);
            cancel_collab_with_parent(params);
            lines.push(sys("已请求中断…（中断后默认不 commit；协作子任务一并取消）"));
        }
        KeyCode::Tab => {
            let q = input.text.trim().to_string();
            input.clear();
            if !q.is_empty() {
                queue.push_back(q.clone());
                lines.push(sys(format!("已排队：{q}")));
            }
        }
        KeyCode::Enter => {
            let Some(raw) = take_submit_on_enter(
                paste_burst,
                input,
                key.modifiers.contains(KeyModifiers::SHIFT),
            ) else {
                input_history.on_edit();
                return Ok(InputTick::Event);
            };
            let typed = raw.trim().to_string();
            input.clear();
            if typed.is_empty() {
                // no-op
            } else if matches!(
                *phase,
                TurnPhase::Extracting | TurnPhase::ToolCalling
            ) {
                // 工具/提取期禁止纠偏：入队
                queue.push_back(typed.clone());
                lines.push(sys(format!(
                    "已排队（当前阶段完成后执行）：{typed}"
                )));
            } else {
                cancel.store(true, Ordering::SeqCst);
                let rewritten = format!("{user_text}\n【纠偏】{typed}");
                // 等 Done 后由 cancelled 路径手动重启较复杂；直接把纠偏塞进队列头部并取消
                queue.push_front(rewritten);
                lines.push(sys(format!("steer：将以纠偏内容重跑（回合 {t}）")));
            }
        }
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.contains(KeyModifiers::ALT)
            {
                flush_paste_burst_now(paste_burst, input);
                paste_burst.clear_window_after_non_char();
                return Ok(InputTick::Event);
            }
            apply_plain_char(paste_burst, input, c);
            input_history.on_edit();
        }
        KeyCode::Backspace => {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
            input.backspace();
            input_history.on_edit();
        }
        KeyCode::Left => input.move_left(),
        KeyCode::Right => input.move_right(),
        KeyCode::Home => input.move_home(),
        KeyCode::End => input.move_end(),
        KeyCode::Up => {
            input_history.up(input);
        }
        KeyCode::Down => {
            input_history.down(input);
        }
        _ => {}
    }
    return Ok(InputTick::Event);
}

// Idle
match key.code {
    KeyCode::Esc => {
        if input.popup.take().is_some() {
            // 关闭补全预览
        } else {
            lines.push(sys("当前空闲。生成中 Esc 可中断且不写库。"));
        }
    }
    KeyCode::Tab => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        if input.popup.is_some() {
            let _ = input.accept_completion();
            input_history.on_edit();
        } else {
            open_or_refresh_popup(input, &params);
            if let Some(ref popup) = input.popup {
                if popup.items.len() == 1 {
                    let _ = input.accept_completion();
                    input_history.on_edit();
                }
            } else if input.text.starts_with('/') {
                lines.push(sys("无匹配补全"));
            }
        }
    }
    KeyCode::Enter => {
        if input.popup.is_some()
            && !key.modifiers.contains(KeyModifiers::SHIFT)
        {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
            let _ = input.accept_completion();
            input_history.on_edit();
            return Ok(InputTick::Event);
        }
        let Some(raw) = take_submit_on_enter(
            paste_burst,
            input,
            key.modifiers.contains(KeyModifiers::SHIFT),
        ) else {
            input_history.on_edit();
            return Ok(InputTick::Event);
        };
        let text = raw.trim().to_string();
        if !text.is_empty() {
            input_history.push(&text);
            input_history.on_edit();
        }
        input.clear();
        if text.is_empty() {
            return Ok(InputTick::Event);
        }
        if text == "/quit" || text == "/exit" {
            return Ok(InputTick::Exit);
        }
        if let Some(rest) = text.strip_prefix('/') {
            let (name, args) = rest
                .split_once(char::is_whitespace)
                .map(|(n, a)| (n, a.trim()))
                .unwrap_or((rest, ""));
            let ctx = make_cmd_ctx(&params.status);
            if let Some(cmd) = params.commands.get(name) {
                match cmd.execute(args, &ctx).await {
                    Ok(res) => {
                        handle_slash(
                            &res.message,
                            lines,
                            params,
                            turn,
                            ui_mode,
                            follow_bottom,
                            gen_tx,
                        )
                        .await;
                    }
                    Err(e) => lines.push(err(e.to_string())),
                }
            } else {
                lines.push(err(format!("未知指令 /{name}")));
            }
            return Ok(InputTick::Event);
        }

        // lore thread
        if params.status.agent_thread == "lore" {
             *follow_bottom = true;
            lines.push(user_line(&text));
            let lore = params.subagents.get("lore");
            if let Some(agent) = lore {
                match agent
                    .handle(&text, params.provider.clone(), &params.status.model)
                    .await
                {
                    Ok(ans) => {
                        lines.push(ChatLine::new(LineKind::Narrative, ans));
                    }
                    Err(e) => lines.push(err(e)),
                }
            } else {
                lines.push(err("lore agent 未注册"));
            }
            return Ok(InputTick::Event);
        }

        // editor：解析失败后可「重新统一写库」（保留草案时）
        if params.status.agent_thread == "editor"
            && matches!(ui_mode, UiMode::Idle)
            && text.contains("重新统一写库")
            && (!params.editor_fix_drafts.is_empty()
                || !params.editor_fix_routes.is_empty())
        {
            lines.push(user_line(&text));
            begin_editor_unified_write(
                params,
                ui_mode,
                lines,
                turn,
                tools,
                gen_tx,
                follow_bottom,
            );
            return Ok(InputTick::Event);
        }

        start_generation(
            text,
            ui_mode,
            lines,
            turn,
            params,
            tools,
            gen_tx,
            follow_bottom,
        );
    }
    KeyCode::Backspace => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.backspace();
        input_history.on_edit();
    }
    KeyCode::Delete => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.delete_forward();
        input_history.on_edit();
    }
    KeyCode::Left => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.move_left();
    }
    KeyCode::Right => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.move_right();
    }
    KeyCode::Home => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.move_home();
    }
    KeyCode::End => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        input.move_end();
    }
    KeyCode::Char(c) => {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            || key.modifiers.contains(KeyModifiers::ALT)
        {
            flush_paste_burst_now(paste_burst, input);
            paste_burst.clear_window_after_non_char();
            return Ok(InputTick::Event);
        }
        apply_plain_char(paste_burst, input, c);
        input_history.on_edit();
    }
    KeyCode::Up => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        if let Some(ref mut popup) = input.popup {
            popup.select_prev();
        } else {
            input_history.up(input);
        }
    }
    KeyCode::Down => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
        if let Some(ref mut popup) = input.popup {
            popup.select_next();
        } else {
            input_history.down(input);
        }
    }
    _ => {
        flush_paste_burst_now(paste_burst, input);
        paste_burst.clear_window_after_non_char();
    }
}
    Ok(InputTick::Event)
}
