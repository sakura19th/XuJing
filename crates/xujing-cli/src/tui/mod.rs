//! 全屏 TUI：异步生成、会话、steer/queue、Subagent。

use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste,
        EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton,
        MouseEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
    },
    Frame, Terminal,
};
use rusqlite::Connection;
use std::collections::{HashMap, VecDeque};
use std::io::{stdout, Stdout};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use xujing_agent::{
    build_goal_from_objective_ex, drop_trailing_current_user, estimate_transcript_tokens,
    extract_beats_draft, extract_fix_draft, extract_prose_draft, fallback_items_from_heuristic,
    format_response_summary, goal_item_audit_focus, infer_audit_mode,
    parse_chapter_no_from_text, parse_commit_advice,
    parse_drive_beat_summaries, parse_drive_title, parse_fix_routes, parse_goal_gate_json,
    parse_goal_item_done_json, parse_goal_plan_json, parse_goal_verify_json,
    render_audit_fix_nudge, render_domain_nudge, render_drive_accept,
    render_drive_beats_audit_revise, render_drive_beats_gen, render_drive_beats_revise,
    render_drive_prose_audit_revise, render_drive_prose_revise,
    render_goal_gate_prompt, render_goal_item_done_prompt,
    render_goal_plan_prompt, render_goal_verify_prompt, resolve_body_audit_chapter_no,
    transcript_to_chat_history, yes_no_request, Compactor, DomainSnapshot, FixRouteItem,
    GoalRuntime, GoalVerifyDecision, LlmCompactor, LoreLookupAgent, NarrativeAgent,
    NarrativeTurnResult, NudgeDomain, PlanStep, SharedGoalHandle, SharedLlmHandle,
    SubagentRegistry, ToolRegistry, TurnPhase, TurnSampling, UiProgressBridge, UserInputAnswer,
    UserInputRequest, UserInputResponse, choice3_request, MAX_ITEM_JUDGE_ROUNDS,
};
use xujing_commands::{CommandContext, CommandRegistry};
use xujing_context::{AssembleRequest, ContextAssembler};
use xujing_core::{
    clamp_session_selection, craft_diff_summary, decide_writeback_with_goal, format_session_time,
    move_session_selection, pending_diff_summary, session_has_substance, truncate_user_preview,
    ApprovalPolicy, CraftExtractKind, DbSandbox, DriveRuntime, DriveStage, GoalAuditMemos,
    GoalConfirm, DRIVE_MAX_AUDIT_FIX_ROUNDS, DRIVE_MAX_PRECHECK_FIX_ROUNDS, GoalItemStatus,
    GoalPhase, GoalPlanItem, GoalStatus, JsonlSessionStore, PendingCraftUpdate, PendingWriteback,
    ReverseKind, SessionMeta, SessionStore, ThreadGoal, ThreadGoalRuntime, TranscriptEvent,
    TranscriptKind, WorldSnapshotStore, WriteOpKind, WritebackDecision, resolve_extractor_root,
};
use xujing_craft::{
    audit_report_summary_for, default_craft_types, latest_incomplete_run_where,
    list_extractor_novels, list_extractor_runs, load_craft_types, mark_stage,
    resolve_extract_kind_from_run, resolve_run_dir, CustomCraftExtractor, ExtractResumeResult,
    ExtractSlice, ExtractStage, ExtractUnitMode, EvolutionInput, EvolutionRegistry, ExtractProgress,
    OutlineCraftExtractor, ReverseChunkMergeReport, ReverseRunResult, ReverseWorldMerger, StageLlm,
    StyleAuditReport, WorldReverseExtractor, WritingStyleExtractResult, WritingStyleExtractor,
    MAX_AUDIT_REVISE_ROUNDS,
};
use xujing_db::{
    extract_all_write_blocks, has_complete_write_block, has_incomplete_write_block, open_db,
    open_global_crafts_db, split_key_value, GlobalCraftsRepo, PendingGlobalEffectsUpdate,
    ProjectRepo, GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_llm::{ChatMessage, LlmProvider, LlmRequest};
use xujing_templates::scan_iron_violations;

use crate::complete::{self, CompletionPopup};
use crate::config::LlmProfile;
use crate::input_state::{InputHistory, InputState};
use crate::instructions::LoadedInstructions;
use crate::llm_setup;
use crate::markdown_view;
use crate::paste_burst::PasteBurst;
use crate::paste_input::{
    apply_plain_char, flush_paste_burst_due, flush_paste_burst_now, take_submit_on_enter,
};
use crate::user_input_overlay::{OverlayAction, OverlayState};


mod render;
mod extract_preview;
mod goal;
mod extract;
mod commit;
mod editor;
mod status;
mod drive;
mod generation;
mod collab;
mod chat_util;
mod gen_pump;
mod frame;
mod input;
mod jump;
mod types;

pub(crate) use render::*;
pub(crate) use extract_preview::*;
pub(crate) use goal::*;
pub(crate) use extract::*;
pub(crate) use commit::*;
pub(crate) use editor::*;
pub(crate) use status::*;
pub(crate) use drive::*;
pub(crate) use generation::*;
pub(crate) use collab::*;
pub(crate) use chat_util::*;
pub(crate) use gen_pump::*;
pub(crate) use frame::*;
pub(crate) use input::*;
pub(crate) use jump::*;
pub(crate) use types::*;

pub async fn run(mut params: RunParams) -> Result<()> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(
        out,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    let mut terminal = Terminal::new(CrosstermBackend::new(out))?;

    // 循环体提取为独立函数，确保任何错误路径下 restore_terminal 都被调用。
    let result = run_loop(&mut params, &mut terminal).await;

    // 无实质用户输入的会话不保留；再清其它孤儿空会话
    if !session_has_substance(params.session_store.as_ref(), &params.session_meta.id) {
        let _ = params.session_store.delete(&params.session_meta.id);
    }
    let _ = params.session_store.gc_empty_except(None);

    let _ = restore_terminal(&mut terminal);
    result
}

async fn run_loop(
    params: &mut RunParams,
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
) -> Result<()> {
    let mut lines: Vec<ChatLine> = vec![ChatLine::new(
        LineKind::System,
        format!(
            "虚静 · {} · sess {} · agent {} · /help /worldbuild /outline /skip",
            params.status.provider,
            params.status.session_short,
            params.status.agent_thread
        ),
    )];
    for ev in &params.history_events {
        lines.push(event_to_line(ev));
    }
    if params.instructions.truncated {
        lines.push(ChatLine::new(
            LineKind::System,
            "项目指令超过 32KiB，已截断。".into(),
        ));
    }
    if params.status.agent_thread == "worldbuild" {
        lines.push(sys(
            "建设定向导：请先倾倒想法（题材、人物、世界、冲突…）；整理确认后分批写入。也可用 /skip 稍后再说。",
        ));
    } else if params.status.agent_thread == "outline" {
        lines.push(sys(
            "大纲向导：方向级纲领（总纲→卷纲→章纲）；正文主导；审计仅 /outline audit 点名。",
        ));
    } else if params.status.agent_thread == "body" {
        lines.push(sys(
            "正文向导（自由写）：跳过 Drive 细纲闭环；纲领只定方向→写章→审计→确认入库。默认写章请 /write <章号>（Drive）。本线程可用 /write status|audit。",
        ));
    } else if params.status.agent_thread == "maintain" {
        lines.push(sys(
            "库维护：对照体检整理重复/断链/空字段；可用 /maintain status|audit。",
        ));
    } else if params.status.agent_thread == "character" {
        lines.push(sys(
            "人物向导：完整创建/修改人物卡与关系；确认后写入库。简卡也可在建设定补；列表用 /character。",
        ));
    } else if params.status.agent_thread == "shuangdian" {
        lines.push(sys(
            "爽点向导：设计卷/章爽点节点与节奏；确认后写入 outline 爽点字段。技法：/extract run shuangdian。",
        ));
    } else if params.status.agent_thread == "editor" {
        lines.push(sys(
            "编辑审定：说明范围 → 查库 → editor_audit；卡片确认后收集草案 → 汇总问答 → 最终入库稿 → 卡片确认写库。也可用 /editor audit。",
        ));
    } else if params.status.agent_thread == "polish" {
        lines.push(sys(
            "润色向导：按技法与抗AI润色当前章正文（不审计）；默认可微调，也可说「大改结构」只留关键；改完确认后入库。切换：/agent polish。",
        ));
    } else if params.status.agent_thread == "drive" {
        lines.push(sys(
            "Drive 默认写章：效果确认→细纲+技法→审细纲（非红）→整章正文→审正文→采纳写库。草稿不入库。/write <章号> [要求] 或 /drive <章号> [要求]。",
        ));
    } else if params.status.worldbuild_status == "deferred"
        || params.status.worldbuild_status == "in_progress"
    {
        lines.push(sys(format!(
            "设定未完成（{}）。可用 /agent worldbuild 继续建设定。",
            params.status.worldbuild_status
        )));
    }

    refresh_worldbuild_status(params);
    refresh_outline_status(params);

    let mut input = InputState::new();
    let mut paste_burst = PasteBurst::default();
    let mut input_history = InputHistory::new();
    input_history.seed_from_texts(
        params
            .history_events
            .iter()
            .filter(|e| e.kind == TranscriptKind::User)
            .map(|e| e.text.as_str()),
    );
    let mut scroll: u16 = 0;
    let mut follow_bottom = true;
    let mut last_chat_max_scroll: u16 = 0;
    let mut scrollbar_state = ScrollbarState::default();
    let mut scrollbar_dragging = false;
    let mut last_chat_area = Rect::default();
    let mut last_thinking_area = Rect::default();
    let mut last_thinking_max_scroll: u16 = 0;
    let mut last_chat_inner_w: u16 = 1;
    let mut last_chat_inner_h: u16 = 1;
    let mut thinking_panel = ThinkingPanel {
        follow_bottom: true,
        stream_to_chat: true,
        ..ThinkingPanel::default()
    };
    let mut jump_list = JumpListState::default();
    let mut ui_mode = UiMode::Idle;
    let mut extract_preview = ExtractPreviewState::default();
    let mut queue: VecDeque<String> = VecDeque::new();
    let mut turn = params.session_meta.turn_count;
    let mut goal_dock_tick: u8 = 0;
    let (gen_tx, mut gen_rx) = mpsc::unbounded_channel::<GenMsg>();

    let tools = params.tools.clone();

    // 按需重绘：gen 消息 / 事件 / 动画节流 / 光标翻转 触发，空闲时阻塞在 poll 不 draw
    let mut needs_draw = true;
    let mut next_anim = std::time::Instant::now();
    let mut gen_activity_tick: u32 = 0;

    loop {
        sync_status(params);
        if input.tick_blink() {
            needs_draw = true;
        }
        // 动画（goal 坞 / 思维链动效 / 生成状态 / 审计等待）按 100ms 节流推进
        let anim_active = params.session_meta.goal.is_some()
            || matches!(
                ui_mode,
                UiMode::Generating { .. }
                    | UiMode::Extracting { .. }
                    | UiMode::Auditing { .. }
                    | UiMode::GoalGateJudging { .. }
            );
        let now = std::time::Instant::now();
        if anim_active && now >= next_anim {
            next_anim = now + std::time::Duration::from_millis(100);
            if params.session_meta.goal.is_some() {
                goal_dock_tick = goal_dock_tick.wrapping_add(1);
            }
            if matches!(ui_mode, UiMode::Generating { .. }) {
                gen_activity_tick = gen_activity_tick.wrapping_add(1);
                tick_generating_activity(&mut lines, &extract_preview, gen_activity_tick as u8);
            }
            if matches!(ui_mode, UiMode::Extracting { .. }) {
                tick_extract_thinking(&mut lines, &mut extract_preview);
            }
            if let UiMode::Auditing { tool, tick, .. } = &mut ui_mode {
                *tick = tick.wrapping_add(1);
                let stage = extract_preview
                    .focused()
                    .map(|b| b.stage.as_str())
                    .filter(|s| !s.is_empty());
                tick_audit_waiting(&mut lines, tool, *tick, stage);
            }
            if let UiMode::GoalGateJudging { tick, .. } = &mut ui_mode {
                *tick = tick.wrapping_add(1);
                tick_audit_waiting(&mut lines, "goal_gate", *tick, None);
            }
            needs_draw = true;
        }
        let generating = matches!(
            ui_mode,
            UiMode::Generating { .. }
                | UiMode::Extracting { .. }
                | UiMode::Auditing { .. }
                | UiMode::GoalGateJudging { .. }
        );
        let confirming = matches!(
            ui_mode,
            UiMode::AwaitingUserInput { .. } | UiMode::AwaitingEditorBrief
        );
        let picking_session = matches!(ui_mode, UiMode::PickingSession { .. });
        let picking_rewind = matches!(ui_mode, UiMode::PickingRewind { .. });

        // 非阻塞收生成结果 / 流式增量 / 阶段切换 / 提取进度
        if pump_gen_msgs(
            &mut gen_rx,
            &mut ui_mode,
            &mut lines,
            params,
            &tools,
            &gen_tx,
            &mut queue,
            &mut extract_preview,
            &mut thinking_panel,
            &mut follow_bottom,
            &mut turn,
            false,
            None,
        )
        .await
        {
            needs_draw = true;
        }

        if needs_draw {
            draw_frame(
                terminal,
                &mut ui_mode,
                &mut lines,
                params,
                &mut input,
                &mut scroll,
                &mut follow_bottom,
                &mut last_chat_max_scroll,
                &mut scrollbar_state,
                &mut last_chat_area,
                &mut last_thinking_area,
                &mut last_thinking_max_scroll,
                &mut last_chat_inner_w,
                &mut last_chat_inner_h,
                &mut thinking_panel,
                &mut jump_list,
                goal_dock_tick,
                generating,
                confirming,
                picking_session,
                picking_rewind,
                &queue,
            )?;
            let list_visible = jump_list.list_area.width > 0 || jump_list.expanded;
            sync_jump_mouse_motion(terminal.backend_mut(), &mut jump_list, list_visible);
            needs_draw = false;
        }

        match handle_input_tick(
            &mut paste_burst,
            &mut input,
            &mut input_history,
            &mut ui_mode,
            &mut lines,
            params,
            &tools,
            &gen_tx,
            &mut queue,
            &mut extract_preview,
            &mut thinking_panel,
            &mut jump_list,
            &mut follow_bottom,
            &mut scroll,
            last_chat_max_scroll,
            last_chat_area,
            last_thinking_area,
            last_thinking_max_scroll,
            last_chat_inner_w,
            last_chat_inner_h,
            &mut scrollbar_dragging,
            &mut turn,
            generating,
            confirming,
        )
        .await?
        {
            InputTick::Exit => break,
            InputTick::Event => needs_draw = true,
            InputTick::Idle => {}
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests_extra;
