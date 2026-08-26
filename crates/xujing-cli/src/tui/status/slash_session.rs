//! 会话类 slash：mode/sessions/new/resume/fork/rewind/compact
use super::*;

/// 匹配本族 slash 则处理并返回 true；未匹配返回 false。
pub(crate) async fn handle_slash_session(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    ui_mode: &mut UiMode,
    follow_bottom: &mut bool,
    _gen_tx: &mpsc::UnboundedSender<GenMsg>,
) -> bool {
    if let Some(rest) = message.strip_prefix("__MODE__") {
        let mut parts = rest.splitn(3, "__");
        let sb = parts.next().unwrap_or("");
        let ap = parts.next().unwrap_or("");
        let display = parts.next().unwrap_or("");
        if let Some(s) = DbSandbox::parse(sb) {
            *params.sandbox.lock().unwrap_or_else(|e| e.into_inner()) = s;
        }
        if let Some(a) = ApprovalPolicy::parse(ap) {
            *params.approval.lock().unwrap_or_else(|e| e.into_inner()) = a;
        }
        lines.push(sys(if display.is_empty() {
            format!(
                "已切换：{} × {}",
                params.sandbox.lock().unwrap_or_else(|e| e.into_inner()).as_str(),
                params.approval.lock().unwrap_or_else(|e| e.into_inner()).as_str()
            )
        } else {
            display.to_string()
        }));
        return true;
    }
    if message.starts_with("__SESSIONS__") {
        match params.session_store.list() {
            Ok(list) => {
                if list.is_empty() {
                    lines.push(sys("暂无会话。"));
                } else {
                    for m in list {
                        let preview = if m.last_user_preview.is_empty() {
                            "（无用户输入）"
                        } else {
                            m.last_user_preview.as_str()
                        };
                        lines.push(sys(format!(
                            "{preview} · turns={} · {}",
                            m.turn_count,
                            format_session_time(&m.updated_at)
                        )));
                    }
                }
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }
    if message.starts_with("__NEW__") {
        if !matches!(ui_mode, UiMode::Idle) {
            lines.push(err("请在空闲时新开会话（生成中或待确认状态下不可 /new）。"));
            return true;
        }
        let title = "新会话";
        match params.session_store.create(&params.project_id, title) {
            Ok(mut meta) => {
                meta.agent_thread = params.status.agent_thread.clone();
                let _ = params.session_store.save_meta(&meta);
                params.session_meta = meta;
                params.status.session_short =
                    params.session_meta.id.chars().take(8).collect();
                *turn = 0;
                *follow_bottom = true;
                lines.clear();
                let thread = params.status.agent_thread.clone();
                lines.push(sys(format!(
                    "已新开会话 {}（agent：{}）",
                    params.status.session_short, thread
                )));
                if thread == "worldbuild" {
                    lines.push(sys(
                        "建设定向导：请先倾倒想法（题材、人物、世界、冲突…）；整理确认后分批写入。也可用 /skip 稍后再说。",
                    ));
                } else if thread == "outline" {
                    lines.push(sys(
                        "大纲向导：方向级纲领；除非点名勿审计后续洞；可用 /outline audit。",
                    ));
                }
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }
    if let Some(id) = message.strip_prefix("__RESUME__") {
        let id = id.trim();
        if id.is_empty() {
            match params.session_store.list() {
                Ok(list) if list.is_empty() => {
                    lines.push(err("暂无会话可 resume。"));
                }
                Ok(list) => {
                    *ui_mode = UiMode::PickingSession {
                        sessions: list,
                        selected: 0,
                    };
                    lines.push(sys(
                        "选择要恢复的会话：↑↓ 移动，Enter 确认，Esc 取消（默认最新）。",
                    ));
                }
                Err(e) => lines.push(err(e.to_string())),
            }
            return true;
        }
        // 短前缀匹配后直接 resume
        let matched = params.session_store.list().ok().and_then(|l| {
            l.into_iter()
                .find(|m| m.id.starts_with(id) || m.id == id)
                .map(|m| m.id)
        });
        let Some(id) = matched else {
            lines.push(err("未找到会话。用 /resume 打开选择器，或 /sessions 查看。"));
            return true;
        };
        if let Err(e) = apply_resume(
            params,
            &id,
            lines,
            turn,
            follow_bottom,
            ui_mode,
            _gen_tx,
        ) {
            lines.push(err(e));
        }
        return true;
    }
    if message.starts_with("__REWIND__") {
        let extra = message.strip_prefix("__REWIND__").unwrap_or("").trim();
        if !extra.is_empty() {
            lines.push(sys("请用 ↑↓ 选择用户消息回退，无需输入回合号。"));
        }
        if !matches!(ui_mode, UiMode::Idle) {
            lines.push(err("请在空闲时使用 /rewind。"));
            return true;
        }
        match params.session_store.load(&params.session_meta.id) {
            Ok((_, events)) => {
                let items: Vec<(u32, String, String)> = events
                    .iter()
                    .filter(|e| e.kind == TranscriptKind::User && !e.text.trim().is_empty())
                    .map(|e| {
                        (
                            e.turn,
                            truncate_user_preview(&e.text),
                            e.text.clone(),
                        )
                    })
                    .collect();
                if items.is_empty() {
                    lines.push(sys("尚无用户消息可回退。"));
                    return true;
                }
                let selected = items.len().saturating_sub(1);
                *ui_mode = UiMode::PickingRewind { items, selected };
                lines.push(sys(
                    "选择要改口的消息：↑↓ 移动，Enter 回到发送前并可改口重发，Esc 取消。",
                ));
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }
    if let Some(arg) = message.strip_prefix("__FORK__") {
        let from_turn: u32 = arg.trim().parse().unwrap_or(*turn);
        match params.session_store.fork_from(
            &params.session_meta.id,
            from_turn,
            &format!("{}-fork", params.status.project_name),
        ) {
            Ok((meta, events)) => {
                if let Some(ref snap) = meta.current_snapshot_id {
                    if let Err(e) = restore_world(params, snap) {
                        lines.push(err(e));
                        return true;
                    }
                }
                let old = params.status.session_short.clone();
                params.session_meta = meta;
                params.status.session_short =
                    params.session_meta.id.chars().take(8).collect();
                *turn = params.session_meta.turn_count;
                lines.push(sys(format!(
                    "已 fork 自 {old} turn≤{from_turn} → 新会话 {}",
                    params.status.session_short
                )));
                let _ = events;
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }
    if message.starts_with("__COMPACT__") {
        match params.session_store.load(&params.session_meta.id) {
            Ok((mut meta, events)) => {
                let compactor = LlmCompactor::new(params.provider.clone());
                match compactor.compact(&events, 4, &params.status.model).await {
                    Ok(new_events) => {
                        meta.turn_count = new_events.iter().map(|e| e.turn).max().unwrap_or(0);
                        if let Err(e) =
                            params
                                .session_store
                                .rewrite_events(&meta.id, &new_events, &meta)
                        {
                            lines.push(err(e.to_string()));
                            return true;
                        }
                        params.session_meta = meta;
                        *turn = params.session_meta.turn_count;
                        lines.push(sys(format!(
                            "已 compact：{} → {} 条事件",
                            events.len(),
                            new_events.len()
                        )));
                    }
                    Err(e) => lines.push(err(e)),
                }
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }
    false
}
