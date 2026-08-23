//! Goal 编排子模块。
use super::*;
use crate::tui::refresh_activity_status_line;

/// 后台跑斜杠 `/… audit`，主循环显示转圈等待。
pub(crate) fn start_slash_audit(
    tool_name: &str,
    args: serde_json::Value,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    *ui_mode = UiMode::Auditing {
        tool: tool_name.to_string(),
        cancel: cancel.clone(),
        tick: 0,
    };
    // 若尚未有「正在执行」行则补一条（多数 slash 已 push）
    let prefix = format!("正在执行 {tool_name}");
    if !lines
        .iter()
        .any(|l| matches!(l.kind, LineKind::System) && l.text.starts_with(&prefix))
    {
        lines.push(sys(format!("{prefix}…")));
    }
    *follow_bottom = true;
    let tools = tools.clone();
    let tool = tool_name.to_string();
    let tx = gen_tx.clone();
    let (prog_fwd, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    UiProgressBridge::global().attach(prog_fwd);
    let prog_tx = tx.clone();
    tokio::spawn(async move {
        while let Some(p) = prog_rx.recv().await {
            if prog_tx.send(GenMsg::ExtractProgress(p)).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let result = invoke_audit_tool(tools, &tool, args).await;
        UiProgressBridge::global().clear();
        let (report, chapter_no) = match result {
            Ok((report, ch)) => (Ok(report), ch),
            Err(e) => (Err(e), None),
        };
        let _ = tx.send(GenMsg::AuditDone {
            tool,
            result: report,
            chapter_no,
        });
    });
}

pub(crate) fn tick_audit_waiting(
    lines: &mut Vec<ChatLine>,
    tool: &str,
    tick: u32,
    compact_stage: Option<&str>,
) {
    const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let frame = FRAMES[(tick as usize / 2) % FRAMES.len()];
    if let Some(stage) = compact_stage.filter(|s| !s.is_empty()) {
        let text = format!("正在执行 {tool}… {frame} · {stage}");
        refresh_activity_status_line(lines, &text);
        lines.retain(|l| {
            !(matches!(l.kind, LineKind::System)
                && l.text.starts_with("正在执行 ")
                && l.text.contains('…'))
        });
        return;
    }
    let text = format!("正在执行 {tool}… {frame} 请稍候（Esc 取消等待）");
    let is_waiting = |l: &ChatLine| {
        matches!(l.kind, LineKind::System)
            && l.text.starts_with("正在执行 ")
            && l.text.contains('…')
    };
    match lines.iter().rposition(is_waiting) {
        Some(idx) => lines[idx].set_text(text),
        None => lines.push(sys(text)),
    }
    // 预览流插到末尾后可能已 push 多条；只保留最后一条等待行动效
    let mut keep_last = true;
    let deduped: Vec<ChatLine> = lines
        .drain(..)
        .rev()
        .filter(|l| {
            if is_waiting(l) {
                if keep_last {
                    keep_last = false;
                    true
                } else {
                    false
                }
            } else {
                true
            }
        })
        .collect();
    lines.extend(deduped.into_iter().rev());
}

pub(crate) fn collect_fix_routes_from_texts(texts: &[&str]) -> Vec<FixRouteItem> {
    for t in texts {
        let routes = parse_fix_routes(t);
        if !routes.is_empty() {
            return routes;
        }
    }
    Vec::new()
}

pub(crate) fn enter_user_input(ui_mode: &mut UiMode, request: UserInputRequest, purpose: UserInputPurpose) {
    *ui_mode = UiMode::AwaitingUserInput {
        overlay: OverlayState::new(request),
        purpose,
    };
}

/// Assist → 用户卡片；Unattended → LLM 代确认。
pub(crate) fn enter_or_llm_gate(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    request: UserInputRequest,
    purpose: UserInputPurpose,
) {
    if goal_unattended(params) {
        start_goal_gate_llm(ui_mode, lines, params, gen_tx, follow_bottom, request, purpose);
    } else {
        enter_user_input(ui_mode, request, purpose);
    }
}

pub(crate) fn response_from_gate_choice(request: &UserInputRequest, choice_index: usize) -> UserInputResponse {
    let mut resp = UserInputResponse::default();
    if let Some(q) = request.questions.first() {
        let label = q
            .options
            .get(choice_index)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| "提交".into());
        resp.answers.insert(
            q.id.clone(),
            UserInputAnswer {
                answers: vec![label],
            },
        );
    }
    resp
}

pub(crate) fn start_goal_gate_llm(
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    request: UserInputRequest,
    purpose: UserInputPurpose,
) {
    let q = request.questions.first();
    let header = q.map(|q| q.header.as_str()).unwrap_or("门闩");
    let question = q.map(|q| q.question.as_str()).unwrap_or("请选择");
    let options: Vec<(String, String)> = q
        .map(|q| {
            q.options
                .iter()
                .map(|o| (o.label.clone(), o.description.clone()))
                .collect()
        })
        .unwrap_or_default();
    let objective = params
        .session_meta
        .goal
        .as_ref()
        .map(|g| g.objective.as_str())
        .unwrap_or("");
    let context = snapshot_summary_text(params);
    let prompt = render_goal_gate_prompt(
        &params.project_root,
        objective,
        header,
        question,
        &options,
        &context,
    );
    lines.push(sys(format!("Goal · 代确认〔{header}〕…")));
    *follow_bottom = true;
    let cancel = Arc::new(AtomicBool::new(false));
    *ui_mode = UiMode::GoalGateJudging {
        cancel: cancel.clone(),
        request,
        purpose,
        tick: 0,
    };
    let provider = params
        .thread_providers
        .get("goal")
        .cloned()
        .unwrap_or_else(|| params.provider.clone());
    let goal_profile_name = params
        .llm_routing
        .get("goal")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(params.active_profile.as_str());
    let (model, temperature, extra_body) = params
        .llm_profiles
        .get(goal_profile_name)
        .map(|p| (p.model.clone(), p.temperature, p.extra_body_json()))
        .unwrap_or_else(|| (params.status.model.clone(), None, None));
    let tx = gen_tx.clone();
    tokio::spawn(async move {
        if cancel.load(Ordering::SeqCst) {
            let _ = tx.send(GenMsg::GoalGateDone {
                result: Err("已取消".into()),
            });
            return;
        }
        let req = LlmRequest {
            messages: vec![ChatMessage::user(prompt)],
            model,
            stream: false,
            tools: None,
            temperature,
            extra_body,
        };
        let result = match provider.complete(&req).await {
            Ok(r) => Ok(r.content),
            Err(e) => Err(e.to_string()),
        };
        let _ = tx.send(GenMsg::GoalGateDone { result });
    });
}
