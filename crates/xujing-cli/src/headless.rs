//! 无头执行：`xujing exec` 复用 TUI 的 RunParams + 生成泵，去掉终端渲染。
//!
//! 目的：让 DSH 等外部编排器能用一条命令行指令驱动虚静的 Drive/Goal/审计闭环，
//! 并拿到机器可读结果。写库仍守 pending + 事务；无人值守门闩沿用 `/goal-auto` 的
//! LLM 代确认（GoalGateJudging），交互式提问（NeedUserInput）在无头下自动取消。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Result};
use serde::Serialize;
use tokio::sync::mpsc;

use xujing_agent::ToolRegistry;
use xujing_core::{DriveStage, GoalStatus, SessionStore};
use xujing_db::ProjectRepo;

use crate::gate_sink::{GateMode, GateSink};
use crate::tui::{
    self, ChatLine, ExtractPreviewState, GenMsg, LineKind, RunParams, ThinkingPanel, UiMode,
};

/// 无头执行请求（由 `xujing exec` 命令行组装）。
pub(crate) struct HeadlessRequest {
    pub(crate) message: String,
    pub(crate) auto_confirm: bool,
    pub(crate) gate: GateMode,
    pub(crate) max_turns: Option<usize>,
}

/// 机器可读结果（stdout 摘要 + `--out` JSON）。
#[derive(Serialize)]
pub(crate) struct HeadlessReport {
    pub(crate) ok: bool,
    pub(crate) session_id: String,
    pub(crate) goal_status: Option<String>,
    pub(crate) chapters: Vec<ChapterSummary>,
    pub(crate) errors: Vec<String>,
    pub(crate) narrative_tail: String,
    pub(crate) out_path: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct ChapterSummary {
    pub(crate) chapter_no: i64,
    pub(crate) title: String,
    pub(crate) word_count: i64,
    pub(crate) status: String,
}

/// CLI 入口：准备会话 → 获取锁 → 组装 RunParams → 无头运行 → 输出报告。
pub(crate) async fn run_entry(
    project_root: PathBuf,
    message: String,
    session: Option<String>,
    auto_confirm: bool,
    gate: GateMode,
    max_turns: Option<usize>,
    out: Option<PathBuf>,
) -> Result<()> {
    let prelude = crate::prepare_session(project_root, session)?;
    let _lock = crate::acquire_project_lock(&prelude.project_root, &prelude.session_meta.id)?;
    let params = crate::build_run_params(prelude)?;
    let req = HeadlessRequest {
        message,
        auto_confirm,
        gate,
        max_turns,
    };
    let mut report = run(params, req).await?;
    report.out_path = out.as_ref().map(|p| p.display().to_string());
    println!("{}", render_report(&report));
    if let Some(path) = out {
        let json = serde_json::to_string_pretty(&report)?;
        std::fs::write(&path, json)?;
        eprintln!("[xujing exec] 结果已写入 {}", path.display());
    }
    if !report.ok {
        bail!("exec 未成功完成（详见上方报告）");
    }
    Ok(())
}

/// 无头主循环：派发指令 → 泵 gen 通道 → 渲染为纯文本 → 判定收尾。
pub(crate) async fn run(mut params: RunParams, req: HeadlessRequest) -> Result<HeadlessReport> {
    // 强制 main 线程做导演，避免「建设定未完成」把纯文本拽回 worldbuild。
    params.session_force_main = true;
    if params.status.agent_thread != "main" {
        params.status.agent_thread = "main".into();
        if let Ok(mut g) = params.shared_agent.lock() {
            *g = "main".into();
        }
    }

    let mut lines: Vec<ChatLine> = Vec::new();
    let mut ui_mode = UiMode::Idle;
    let mut queue: VecDeque<String> = VecDeque::new();
    let mut extract_preview = ExtractPreviewState::default();
    let mut thinking_panel = ThinkingPanel::default();
    let mut follow_bottom = true;
    let mut turn = params.session_meta.turn_count;
    let turn_start = turn;
    let (gen_tx, mut gen_rx) = mpsc::unbounded_channel::<GenMsg>();
    let tools = params.tools.clone();

    let gate_sink = match req.gate {
        GateMode::Dsh => {
            let sink = GateSink::new(&params.project_root, params.session_meta.id.clone());
            sink.clear_stale();
            Some(sink)
        }
        GateMode::Auto => None,
    };

    lines.push(tui::sys(format!(
        "无头会话 · sess {} · 线程 {} · 输入：{}",
        short_session(&params.session_meta.id),
        params.status.agent_thread,
        truncate_preview(req.message.trim(), 200)
    )));

    dispatch(
        req.message.trim(),
        req.auto_confirm,
        req.gate,
        &mut params,
        &mut ui_mode,
        &mut lines,
        &mut turn,
        &tools,
        &gen_tx,
        &mut follow_bottom,
    )
    .await;

    // 安全上限：auto 60 分钟；dsh 模式卡片逐张等人决策（单卡最长 600s），放宽到 4 小时。
    let wall_secs = if matches!(req.gate, GateMode::Dsh) {
        4 * 3600
    } else {
        3600
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wall_secs);
    let mut rendered = 0usize;
    loop {
        tui::sync_status(&mut params);
        tui::pump_gen_msgs(
            &mut gen_rx,
            &mut ui_mode,
            &mut lines,
            &mut params,
            &tools,
            &gen_tx,
            &mut queue,
            &mut extract_preview,
            &mut thinking_panel,
            &mut follow_bottom,
            &mut turn,
            true,
            gate_sink.as_ref(),
        )
        .await;

        // DSH 门闩：Assist 模式下系统门闩卡片（写库/计划/验收/Drive）在此落盘等答案。
        let mut gate_paused = false;
        if let Some(sink) = gate_sink.as_ref() {
            if let UiMode::AwaitingUserInput { .. } = &ui_mode {
                let taken = std::mem::replace(&mut ui_mode, UiMode::Idle);
                if let UiMode::AwaitingUserInput { overlay, purpose } = taken {
                    let kind = purpose.kind_label();
                    let objective = params
                        .session_meta
                        .goal
                        .as_ref()
                        .map(|g| g.objective.clone())
                        .unwrap_or_default();
                    let checklist = params
                        .session_meta
                        .goal
                        .as_ref()
                        .map(|g| g.format_checklist())
                        .unwrap_or_default();
                    let mut summary = tui::snapshot_summary_text(&params);
                    summary.push_str(&tui::drive_gate_context_summary(&params));
                    let resp = sink
                        .await_answer(&overlay.request, kind, &objective, &checklist, &summary)
                        .await;
                    match resp {
                        Some(resp) => {
                            lines.push(tui::sys(format!("DSH 门闩〔{kind}〕已作答")));
                            tui::apply_user_input_response(
                                purpose,
                                resp,
                                &overlay.request,
                                &mut ui_mode,
                                &mut lines,
                                &mut params,
                                &mut queue,
                                &mut turn,
                                &tools,
                                &gen_tx,
                                &mut follow_bottom,
                            )
                            .await;
                        }
                        None => {
                            lines.push(tui::sys(format!(
                                "DSH 门闩〔{kind}〕等待超时，暂停 Goal。"
                            )));
                            tui::pause_active_goal(&mut params, &mut lines, "DSH 门闩等待超时");
                            gate_paused = true;
                        }
                    }
                }
            }
        }

        // dsh 门闩：「修改」未带 note 时 stage 停在 WaitingModify* 且无卡片可等（无头不会有人打字），
        // 重新挂对应门闩卡；卡上下文已提示 DSH 须带 note 重答，不至空转到总超时。
        // 仅 dsh：auto 模式保持原行为（无人值守路径不产生 WaitingModify* 卡）。
        if gate_sink.is_some() && !gate_paused && matches!(ui_mode, UiMode::Idle) {
            let waiting = params.session_meta.drive.as_ref().map(|d| {
                (
                    d.stage,
                    d.last_audit.contains("【审计】"),
                )
            });
            match waiting {
                Some((DriveStage::WaitingModifyBeats, audited)) => {
                    lines.push(tui::sys("DSH 门闩：修改未带修改意见，重新挂细纲门闩…"));
                    tui::show_drive_beats_gate(
                        &mut params,
                        &mut ui_mode,
                        &mut lines,
                        &gen_tx,
                        &mut follow_bottom,
                        audited,
                    );
                }
                Some((DriveStage::WaitingModifyProse, audited)) => {
                    lines.push(tui::sys("DSH 门闩：修改未带修改意见，重新挂正文门闩…"));
                    tui::show_drive_prose_gate(
                        &mut params,
                        &mut ui_mode,
                        &mut lines,
                        &gen_tx,
                        &mut follow_bottom,
                        audited,
                    );
                }
                _ => {}
            }
        }

        flush(&lines, &mut rendered);

        let idle = matches!(ui_mode, UiMode::Idle);
        let goal_done = match &params.session_meta.goal {
            None => true,
            Some(g) => !matches!(g.status, GoalStatus::Active),
        };
        if idle && goal_done {
            break;
        }
        // 轮数上限：只在空闲边界截停（不打断进行中的生成），Goal 未完成为失败退出。
        if idle {
            if let Some(cap) = req.max_turns {
                if turn.saturating_sub(turn_start) as usize >= cap {
                    lines.push(tui::sys(format!(
                        "已达最大轮数（--max-turns {cap}），提前截停。"
                    )));
                    break;
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            lines.push(tui::err("无头执行超时（3600s），中止。"));
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // 循环内 break 前推入的截停/超时行发生在当轮 flush 之后，这里补打。
    flush(&lines, &mut rendered);

    // 收尾：保存会话元数据（Goal 已在循环内 persist）。
    let _ = params.session_store.save_meta(&params.session_meta);

    Ok(build_report(&params, &lines))
}

/// 复刻 TUI 的指令派发：slash 走 CommandRegistry + handle_slash，纯文本走 start_generation。
async fn dispatch(
    text: &str,
    auto_confirm: bool,
    gate: GateMode,
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if let Some(rest) = text.strip_prefix('/') {
        let (name, args) = rest
            .split_once(char::is_whitespace)
            .map(|(n, a)| (n, a.trim()))
            .unwrap_or((rest, ""));
        let ctx = tui::make_cmd_ctx(&params.status);
        if let Some(cmd) = params.commands.get(name) {
            match cmd.execute(args, &ctx).await {
                Ok(res) => {
                    let mut msg = res.message;
                    // /goal 在无头下改写为无人值守（LLM 代确认），避免交互卡片。
                    // dsh 模式保留 Assist，卡片交给 DSH 逐张决策。
                    if name == "goal" && auto_confirm && gate == GateMode::Auto {
                        msg = format!("__GOAL_AUTO__{}", args);
                    }
                    tui::handle_slash(&msg, lines, params, turn, ui_mode, follow_bottom, gen_tx)
                        .await;
                }
                Err(e) => lines.push(tui::err(e.to_string())),
            }
        } else {
            lines.push(tui::err(format!("未知指令 /{name}")));
        }
    } else {
        tui::start_generation(
            text.to_string(),
            ui_mode,
            lines,
            turn,
            params,
            tools,
            gen_tx,
            follow_bottom,
        );
    }
}

/// 把新产生的 ChatLine 渲染为纯文本输出。
fn flush(lines: &[ChatLine], rendered: &mut usize) {
    // goal 循环会用 lines.retain() 删除临时行（"组装中…"/"正在执行…"等），
    // 行数可能回退；渲染游标必须随之 clamp，否则切片越界。
    if *rendered > lines.len() {
        *rendered = lines.len();
    }
    for line in &lines[*rendered..] {
        let out = render_line(line);
        if !out.trim().is_empty() {
            println!("{out}");
        }
    }
    *rendered = lines.len();
}

fn render_line(line: &ChatLine) -> String {
    let prefix = match line.kind {
        LineKind::Narrative => "",
        LineKind::System => "[sys] ",
        LineKind::Tool => "[tool] ",
        LineKind::User => "> ",
        LineKind::Error => "[error] ",
        LineKind::ExtractStage => "[extract] ",
        LineKind::ExtractPreview => "[preview] ",
        LineKind::CraftCheck => "[craft] ",
        LineKind::Thinking => "[think] ",
    };
    format!("{prefix}{}", line.text.trim_end())
}

fn build_report(params: &RunParams, lines: &[ChatLine]) -> HeadlessReport {
    let goal_status = params
        .session_meta
        .goal
        .as_ref()
        .map(|g| g.status.as_str().to_string());
    let errors: Vec<String> = lines
        .iter()
        .filter(|l| matches!(l.kind, LineKind::Error))
        .map(|l| l.text.clone())
        .collect();
    let narrative_tail = lines
        .iter()
        .filter(|l| matches!(l.kind, LineKind::Narrative))
        .map(|l| l.text.trim().to_string())
        .filter(|s| !s.is_empty())
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    let ok = errors.is_empty()
        && match &params.session_meta.goal {
            None => true,
            Some(g) => g.status == GoalStatus::Complete,
        };
    HeadlessReport {
        ok,
        session_id: params.session_meta.id.clone(),
        goal_status,
        chapters: read_chapters(params),
        errors,
        narrative_tail,
        out_path: None,
    }
}

fn read_chapters(params: &RunParams) -> Vec<ChapterSummary> {
    let Ok(conn) = params.conn.lock() else {
        return Vec::new();
    };
    let repo = ProjectRepo::new(&conn);
    match repo.list_chapters_for_reader(&params.project_id) {
        Ok(rows) => rows
            .into_iter()
            .map(|c| ChapterSummary {
                chapter_no: c.chapter_no,
                title: c.title,
                word_count: c.word_count,
                status: c.status,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn render_report(r: &HeadlessReport) -> String {
    let mut out = String::new();
    out.push_str("—— xujing exec 报告 ——\n");
    out.push_str(&format!("ok: {}\n", r.ok));
    out.push_str(&format!("session: {}\n", r.session_id));
    out.push_str(&format!(
        "goal: {}\n",
        r.goal_status.as_deref().unwrap_or("(无)")
    ));
    if !r.chapters.is_empty() {
        out.push_str("章节：\n");
        for c in &r.chapters {
            out.push_str(&format!(
                "  第{}章 · {} · {} 字 · {}\n",
                c.chapter_no, c.title, c.word_count, c.status
            ));
        }
    }
    if !r.errors.is_empty() {
        out.push_str("错误：\n");
        for e in &r.errors {
            out.push_str(&format!("  - {e}\n"));
        }
    }
    if !r.narrative_tail.is_empty() {
        out.push_str(&format!("—— 正文摘要 ——\n{}\n", r.narrative_tail));
    }
    out
}

fn short_session(id: &str) -> String {
    id.chars().take(8).collect()
}

fn truncate_preview(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_preview_short_and_long() {
        assert_eq!(truncate_preview("abc", 10), "abc");
        assert_eq!(truncate_preview("abcdef", 3), "abc…");
    }

    #[test]
    fn short_session_takes_first_8() {
        assert_eq!(short_session("16493984-5e66"), "16493984");
        assert_eq!(short_session("ab"), "ab");
    }

    #[test]
    fn render_line_prefixes() {
        let sys = ChatLine::new(LineKind::System, "hello".into());
        assert_eq!(render_line(&sys), "[sys] hello");
        let nar = ChatLine::new(LineKind::Narrative, "正文".into());
        assert_eq!(render_line(&nar), "正文");
    }
}
