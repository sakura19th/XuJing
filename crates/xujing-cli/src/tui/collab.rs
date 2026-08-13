//! Main 协作委派编排：异步 spawn / mailbox wait / 流式前缀 / pending 排队。
use super::*;
use std::collections::HashMap;
use xujing_agent::{
    render_goal_item_task_brief, CollabToolCall, CollabToolResult, SpawnAgentArgs,
    LIST_AGENTS_TOOL_NAME, SPAWN_AGENT_TOOL_NAME, WAIT_AGENT_TOOL_NAME,
};
use xujing_core::{
    clamp_wait_timeout_ms, is_collab_spawn_agent, CollabRuntime, CollabTask, CollabTaskStatus,
    ForkTurns, GoalItemStatus, GoalPlanItem, ThreadGoal, COLLAB_SUMMARY_MAX_CHARS,
};
use xujing_llm::Role;

/// 进程内协作中枢（与 SessionMeta.collab 摘要同步）。
pub struct CollabHub {
    inner: Mutex<CollabInner>,
    notify: tokio::sync::Notify,
}

struct CollabInner {
    runtime: CollabRuntime,
    /// wait 可读的更新队列。
    mailbox: VecDeque<CollabMailboxItem>,
    /// 子任务 cancel。
    cancels: HashMap<String, Arc<AtomicBool>>,
    /// 完成后待门闩的 pending（按完成顺序）。
    pending_queue: VecDeque<(String, PendingWriteback)>,
}

#[derive(Debug, Clone)]
pub struct CollabMailboxItem {
    pub task_name: String,
    pub status: CollabTaskStatus,
    pub summary: String,
    pub has_pending: bool,
}

/// spawn 子轮所需上下文（可 clone 进 tokio 任务）。
#[derive(Clone)]
pub struct CollabSpawnContext {
    pub hub: Arc<CollabHub>,
    pub gen_tx: mpsc::UnboundedSender<GenMsg>,
    pub project_root: PathBuf,
    pub project_id: String,
    pub instructions: String,
    pub window_tokens: u32,
    pub budget_ratio: f64,
    pub prev_chapters: u32,
    pub inject_full_world_delta: bool,
    pub max_tool_rounds: u32,
    pub assembler: Arc<dyn ContextAssembler>,
    pub tools: Arc<ToolRegistry>,
    pub agents: HashMap<String, Arc<NarrativeAgent>>,
    pub providers: HashMap<String, Arc<dyn LlmProvider>>,
    pub default_provider: Arc<dyn LlmProvider>,
    /// 父线程 cancel：父取消时子也停。
    pub parent_cancel: Arc<AtomicBool>,
    /// 主对话 transcript 快照（fork_turns 用）。
    pub fork_history: Vec<ChatMessage>,
    /// Goal 是否正在执行（spawn 时再读 hub 外标志；构造时快照）。
    pub goal_executing: bool,
}

impl CollabHub {
    pub fn new(runtime: CollabRuntime) -> Self {
        Self {
            inner: Mutex::new(CollabInner {
                runtime,
                mailbox: VecDeque::new(),
                cancels: HashMap::new(),
                pending_queue: VecDeque::new(),
            }),
            notify: tokio::sync::Notify::new(),
        }
    }

    pub fn from_session(meta: &SessionMeta) -> Arc<Self> {
        Arc::new(Self::new(
            meta.collab.clone().unwrap_or_default(),
        ))
    }

    pub fn snapshot_runtime(&self) -> CollabRuntime {
        self.inner
            .lock()
            .map(|g| g.runtime.clone())
            .unwrap_or_default()
    }

    /// 门闩写库（提交或丢弃）后清除该任务的待入库标记。
    pub fn clear_task_pending(&self, task_name: &str) {
        if let Ok(mut g) = self.inner.lock() {
            g.runtime.clear_pending(task_name);
        }
    }

    #[allow(dead_code)] // 侧栏/状态行预留
    pub fn live_count(&self) -> usize {
        self.inner
            .lock()
            .map(|g| g.runtime.live_count())
            .unwrap_or(0)
    }

    pub fn interrupt_all(&self) {
        if let Ok(mut g) = self.inner.lock() {
            for c in g.cancels.values() {
                c.store(true, Ordering::SeqCst);
            }
            g.runtime.interrupt_all_live();
        }
        // notify_one 会在无 waiter 时存 permit，避免 wait_agent「先 drain 后注册」窗口丢唤醒。
        self.notify.notify_one();
    }

    /// 取出下一个待门闩 pending（若有）。
    pub fn pop_pending(&self) -> Option<(String, PendingWriteback)> {
        self.inner
            .lock()
            .ok()
            .and_then(|mut g| g.pending_queue.pop_front())
    }

    #[allow(dead_code)] // 空闲轮询预留
    pub fn has_pending_queue(&self) -> bool {
        self.inner
            .lock()
            .map(|g| !g.pending_queue.is_empty())
            .unwrap_or(false)
    }
}

impl Default for CollabHub {
    fn default() -> Self {
        Self::new(CollabRuntime::default())
    }
}

/// 处理 collab 工具回调（在 main 的 Tool Loop 内 await）。
pub async fn handle_collab_tool(
    ctx: &CollabSpawnContext,
    call: CollabToolCall,
) -> CollabToolResult {
    match call {
        CollabToolCall::Spawn(args) => spawn_agent(ctx, args).await,
        CollabToolCall::Wait { timeout_ms } => wait_agent(ctx, timeout_ms).await,
        CollabToolCall::List { path_prefix } => list_agents(ctx, path_prefix.as_deref()),
    }
}

async fn spawn_agent(ctx: &CollabSpawnContext, args: SpawnAgentArgs) -> CollabToolResult {
    if ctx.goal_executing {
        return CollabToolResult {
            summary: format!(
                "调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：Goal 正在执行，禁止协作委派（避免双编排）"
            ),
        };
    }
    if let Err(e) = args.validate() {
        return CollabToolResult {
            summary: format!("调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：{e}"),
        };
    }
    let agent_id = args.agent.trim().to_string();
    if !is_collab_spawn_agent(&agent_id) {
        return CollabToolResult {
            summary: format!("调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：agent 不在白名单"),
        };
    }
    if !ctx.agents.contains_key(&agent_id) {
        return CollabToolResult {
            summary: format!(
                "调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：未注册域 Agent `{agent_id}`"
            ),
        };
    }

    let fork = match ForkTurns::parse(&args.fork_turns) {
        Ok(f) => f,
        Err(e) => {
            return CollabToolResult {
                summary: format!("调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：{e}"),
            };
        }
    };

    let desired_name = args.resolved_task_name();
    let cancel = Arc::new(AtomicBool::new(false));
    let task_name = {
        let Ok(mut g) = ctx.hub.inner.lock() else {
            return CollabToolResult {
                summary: format!("调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：内部锁错误"),
            };
        };
        if !g.runtime.can_spawn() {
            return CollabToolResult {
                summary: format!(
                    "调用了 {SPAWN_AGENT_TOOL_NAME} · 失败：并发已满（max={}）",
                    g.runtime.max_concurrent
                ),
            };
        }
        let task = CollabTask::new(
            desired_name,
            agent_id.clone(),
            args.task.clone(),
            args.chapter_no,
            args.fork_turns.clone(),
        );
        let name = g.runtime.register_task(task);
        g.runtime.mark_running(&name);
        g.cancels.insert(name.clone(), cancel.clone());
        name
    };

    let _ = ctx.gen_tx.send(GenMsg::CollabEvent {
        task_name: task_name.clone(),
        kind: CollabEventKind::Spawned {
            agent: agent_id.clone(),
            chapter_no: args.chapter_no,
        },
    });

    let child_ctx = ctx.clone();
    let tn = task_name.clone();
    let task_text = args.task.clone();
    let chapter_no = args.chapter_no;
    tokio::spawn(async move {
        run_collab_child(
            child_ctx,
            tn,
            agent_id,
            task_text,
            chapter_no,
            fork,
            cancel,
        )
        .await;
    });

    CollabToolResult {
        summary: format!(
            r#"{{"task_name":"{task_name}","status":"running"}}"#
        ),
    }
}

async fn wait_agent(ctx: &CollabSpawnContext, timeout_ms: u64) -> CollabToolResult {
    let timeout_ms = clamp_wait_timeout_ms(Some(timeout_ms));
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);

    // 已有 mailbox 立即返回
    if let Some(items) = drain_mailbox_if_any(&ctx.hub) {
        return format_wait_result(&items, false);
    }

    loop {
        if ctx.parent_cancel.load(Ordering::SeqCst) {
            return CollabToolResult {
                summary: format!("调用了 {WAIT_AGENT_TOOL_NAME} · 已取消"),
            };
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            // 超时：仍返回当前 live 快照
            let snap = list_snapshot(&ctx.hub, None);
            return CollabToolResult {
                summary: format!(
                    r#"{{"timed_out":true,"message":"等待超时（{timeout_ms}ms）","updates":{snap}}}"#
                ),
            };
        }
        tokio::select! {
            _ = ctx.hub.notify.notified() => {
                if let Some(items) = drain_mailbox_if_any(&ctx.hub) {
                    return format_wait_result(&items, false);
                }
            }
            _ = tokio::time::sleep(remaining) => {
                let snap = list_snapshot(&ctx.hub, None);
                return CollabToolResult {
                    summary: format!(
                        r#"{{"timed_out":true,"message":"等待超时（{timeout_ms}ms）","updates":{snap}}}"#
                    ),
                };
            }
        }
    }
}

fn list_agents(ctx: &CollabSpawnContext, prefix: Option<&str>) -> CollabToolResult {
    let snap = list_snapshot(&ctx.hub, prefix);
    CollabToolResult {
        summary: format!("调用了 {LIST_AGENTS_TOOL_NAME}\n{snap}"),
    }
}

fn drain_mailbox_if_any(hub: &CollabHub) -> Option<Vec<CollabMailboxItem>> {
    let Ok(mut g) = hub.inner.lock() else {
        return None;
    };
    if g.mailbox.is_empty() {
        return None;
    }
    let items: Vec<_> = g.mailbox.drain(..).collect();
    Some(items)
}

fn format_wait_result(items: &[CollabMailboxItem], timed_out: bool) -> CollabToolResult {
    let updates: Vec<serde_json::Value> = items
        .iter()
        .map(|i| {
            serde_json::json!({
                "task_name": i.task_name,
                "status": i.status.as_str(),
                "summary": i.summary,
                "has_pending": i.has_pending,
            })
        })
        .collect();
    let msg = if items.is_empty() {
        "无更新".to_string()
    } else {
        items
            .iter()
            .map(|i| {
                format!(
                    "{} [{}] {}",
                    i.task_name,
                    i.status.as_str(),
                    trunc_summary(&i.summary)
                )
            })
            .collect::<Vec<_>>()
            .join("；")
    };
    CollabToolResult {
        summary: serde_json::json!({
            "timed_out": timed_out,
            "message": msg,
            "updates": updates,
        })
        .to_string(),
    }
}

fn list_snapshot(hub: &CollabHub, prefix: Option<&str>) -> String {
    let Ok(g) = hub.inner.lock() else {
        return "[]".into();
    };
    let items: Vec<serde_json::Value> = g
        .runtime
        .tasks
        .iter()
        .filter(|t| {
            prefix
                .map(|p| t.task_name.starts_with(p))
                .unwrap_or(true)
        })
        .map(|t| {
            serde_json::json!({
                "task_name": t.task_name,
                "agent": t.agent,
                "status": t.status.as_str(),
                "summary": t.summary,
                "has_pending": t.has_pending,
                "chapter_no": t.chapter_no,
            })
        })
        .collect();
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
}

async fn run_collab_child(
    ctx: CollabSpawnContext,
    task_name: String,
    agent_id: String,
    task: String,
    chapter_no: Option<i64>,
    fork: ForkTurns,
    cancel: Arc<AtomicBool>,
) {
    let linked_cancel = cancel.clone();
    let parent = ctx.parent_cancel.clone();
    // 父取消 → 子取消
    let watch = tokio::spawn(async move {
        loop {
            if parent.load(Ordering::SeqCst) {
                linked_cancel.store(true, Ordering::SeqCst);
                break;
            }
            if linked_cancel.load(Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    });

    let agent = match ctx.agents.get(&agent_id) {
        Some(a) => a.clone(),
        None => {
            finish_child(
                &ctx,
                &task_name,
                ChildFinish::Errored,
                format!("域 Agent `{agent_id}` 不可用"),
                None,
            );
            let _ = watch.abort();
            return;
        }
    };

    let provider = ctx
        .providers
        .get(&agent_id)
        .cloned()
        .unwrap_or_else(|| ctx.default_provider.clone());

    let user_input = build_collab_task_prompt(&ctx.project_root, &agent_id, &task, chapter_no);
    let history = fork_history_slice(&ctx.fork_history, fork);

    let prefix = collab_stream_prefix(&agent_id, &task_name, chapter_no);
    let chunk_tx = ctx.gen_tx.clone();
    let tool_tx = ctx.gen_tx.clone();
    let phase_tx = ctx.gen_tx.clone();
    let tn_chunk = task_name.clone();
    let tn_phase = task_name.clone();
    let tn_tool = task_name.clone();
    let prefix_chunk = prefix.clone();

    let assemble_req = AssembleRequest {
        project_instructions: ctx.instructions.clone(),
        project_id: ctx.project_id.clone(),
        window_tokens: ctx.window_tokens,
        budget_ratio: ctx.budget_ratio,
        prev_chapters: ctx.prev_chapters,
        inject_full_world_delta: ctx.inject_full_world_delta,
        agent_id: agent_id.clone(),
        chapter_no,
        outline_near: agent_id == "body" || agent_id == "drive",
    };

    // 子线程：无 collab / goal / request_user_input
    let tool_allowlist: Option<Vec<String>> = {
        let cfg_tools = agent.config().tools;
        let filtered: Vec<String> = cfg_tools
            .into_iter()
            .filter(|t| {
                !matches!(
                    t.as_str(),
                    SPAWN_AGENT_TOOL_NAME
                        | WAIT_AGENT_TOOL_NAME
                        | LIST_AGENTS_TOOL_NAME
                        | "request_user_input"
                        | "get_goal"
                        | "update_goal"
                )
            })
            .collect();
        Some(filtered)
    };

    let result = agent
        .run_turn(
            &user_input,
            &history,
            assemble_req,
            ctx.assembler.clone(),
            provider,
            &ctx.tools,
            ctx.max_tool_rounds,
            Some(cancel.clone()),
            move |delta| {
                let _ = chunk_tx.send(GenMsg::CollabChunk {
                    task_name: tn_chunk.clone(),
                    prefix: prefix_chunk.clone(),
                    delta: delta.to_string(),
                });
            },
            move |phase| {
                let _ = phase_tx.send(GenMsg::CollabPhase {
                    task_name: tn_phase.clone(),
                    phase,
                });
            },
            move |summary| {
                let _ = tool_tx.send(GenMsg::CollabToolSummary {
                    task_name: tn_tool.clone(),
                    summary: summary.to_string(),
                });
            },
            |_req| async { None },
            |_call| async {
                CollabToolResult {
                    summary: "子任务禁止再委派（深度锁 1）".into(),
                }
            },
            false,
            tool_allowlist.as_deref(),
            None,
        )
        .await;

    let _ = watch.abort();

    match result {
        Ok(turn) if turn.cancelled => {
            finish_child(
                &ctx,
                &task_name,
                ChildFinish::Interrupted,
                "已中断".into(),
                None,
            );
        }
        Ok(turn) => {
            let summary = summarize_child_narrative(&turn.narrative);
            let pending = if turn.pending.state_changes.changes.is_empty() {
                None
            } else {
                Some(turn.pending)
            };
            finish_child(
                &ctx,
                &task_name,
                ChildFinish::Completed,
                summary,
                pending,
            );
        }
        Err(e) => {
            finish_child(&ctx, &task_name, ChildFinish::Errored, e, None);
        }
    }
}

#[derive(Clone, Copy)]
enum ChildFinish {
    Completed,
    Errored,
    Interrupted,
}

fn finish_child(
    ctx: &CollabSpawnContext,
    task_name: &str,
    kind: ChildFinish,
    summary: String,
    pending: Option<PendingWriteback>,
) {
    let has_pending = pending.is_some() && matches!(kind, ChildFinish::Completed);
    let status = match kind {
        ChildFinish::Completed => CollabTaskStatus::Completed,
        ChildFinish::Errored => CollabTaskStatus::Errored,
        ChildFinish::Interrupted => CollabTaskStatus::Interrupted,
    };

    if let Ok(mut g) = ctx.hub.inner.lock() {
        match kind {
            ChildFinish::Completed => {
                g.runtime
                    .mark_completed(task_name, &summary, has_pending);
            }
            ChildFinish::Interrupted => {
                g.runtime.mark_interrupted(task_name);
            }
            ChildFinish::Errored => {
                g.runtime.mark_errored(task_name, &summary);
            }
        }
        if let Some(p) = pending {
            if has_pending {
                g.pending_queue.push_back((task_name.to_string(), p));
            }
        }
        g.cancels.remove(task_name);
        g.mailbox.push_back(CollabMailboxItem {
            task_name: task_name.to_string(),
            status,
            summary: summary.clone(),
            has_pending,
        });
    }
    // notify_one 存 permit，消除 wait_agent 在 drain 与 notified() 注册之间的丢唤醒竞态。
    ctx.hub.notify.notify_one();

    let _ = ctx.gen_tx.send(GenMsg::CollabEvent {
        task_name: task_name.to_string(),
        kind: CollabEventKind::Done {
            status,
            summary,
            has_pending,
        },
    });
}

fn build_collab_task_prompt(
    project_root: &Path,
    agent_id: &str,
    task: &str,
    chapter_no: Option<i64>,
) -> String {
    // 复用 goal_item_task.jinja 渲染「本项任务」交付纪律（禁止在 Rust 硬拼大段 Prompt）。
    let title: String = task.chars().take(80).collect();
    let item = GoalPlanItem {
        id: "collab".into(),
        title,
        capability: agent_id.into(),
        thread: None,
        chapter_no,
        extract_kind: None,
        extract_source: None,
        max_chapters: None,
        brief: Some(task.to_string()),
        status: GoalItemStatus::default(),
        evidence: String::new(),
        judge_rounds: 0,
    };
    let goal = ThreadGoal::default();
    let brief = render_goal_item_task_brief(project_root, &goal, &item);
    format!(
        "【协作委派】你是域助手 `{agent_id}`，只完成本项任务；勿询问用户（问题请写在回复里交回主对话）。\n\n{brief}"
    )
}

fn fork_history_slice(history: &[ChatMessage], fork: ForkTurns) -> Vec<ChatMessage> {
    let filtered: Vec<ChatMessage> = history
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant))
        .filter(|m| {
            // 过滤纯 tool 噪声：assistant 空内容且无实质
            !m.content.trim().is_empty()
        })
        .cloned()
        .collect();
    match fork {
        ForkTurns::None => Vec::new(),
        ForkTurns::All => filtered,
        ForkTurns::LastN(n) => {
            // 按「轮」近似：取最后 2n 条 user/assistant
            let take = n.saturating_mul(2);
            if filtered.len() <= take {
                filtered
            } else {
                filtered[filtered.len() - take..].to_vec()
            }
        }
    }
}

fn collab_stream_prefix(agent: &str, task_name: &str, chapter_no: Option<i64>) -> String {
    match chapter_no {
        Some(c) => format!("〔{agent}/{task_name}/第{c}章〕"),
        None => format!("〔{agent}/{task_name}〕"),
    }
}

fn summarize_child_narrative(narrative: &str) -> String {
    let t = narrative.trim();
    if t.is_empty() {
        return "（无叙事输出）".into();
    }
    // 去掉拟写入块，只留可读摘要
    let without_write = if let Some(i) = t.find("【本轮拟写入】") {
        t[..i].trim()
    } else {
        t
    };
    let s = if without_write.is_empty() { t } else { without_write };
    trunc_summary(s)
}

fn trunc_summary(s: &str) -> String {
    let n = s.chars().count();
    if n <= COLLAB_SUMMARY_MAX_CHARS {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(COLLAB_SUMMARY_MAX_CHARS.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// 从 RunParams 构造 spawn 上下文。
pub(crate) fn build_collab_spawn_context(
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    parent_cancel: Arc<AtomicBool>,
    fork_history: Vec<ChatMessage>,
) -> CollabSpawnContext {
    let mut agents = HashMap::new();
    agents.insert("worldbuild".into(), params.worldbuild_agent.clone());
    agents.insert("outline".into(), params.outline_agent.clone());
    agents.insert("body".into(), params.body_agent.clone());
    agents.insert("drive".into(), params.drive_agent.clone());
    agents.insert("character".into(), params.character_agent.clone());
    agents.insert("shuangdian".into(), params.shuangdian_agent.clone());
    agents.insert("polish".into(), params.polish_agent.clone());
    agents.insert("maintain".into(), params.maintain_agent.clone());
    agents.insert("editor".into(), params.editor_agent.clone());

    let goal_executing = params
        .session_meta
        .goal
        .as_ref()
        .map(|g| {
            g.status == GoalStatus::Active
                && matches!(g.phase, GoalPhase::Executing | GoalPhase::Verifying)
        })
        .unwrap_or(false);

    CollabSpawnContext {
        hub: params.collab_hub.clone(),
        gen_tx: gen_tx.clone(),
        project_root: params.project_root.clone(),
        project_id: params.project_id.clone(),
        instructions: params.instructions.combined.clone(),
        window_tokens: params.window_tokens,
        budget_ratio: params.budget_ratio,
        prev_chapters: params.prev_chapters,
        inject_full_world_delta: params.inject_full_world_delta,
        max_tool_rounds: params.max_tool_rounds,
        assembler: params.assembler.clone(),
        tools: params.tools.clone(),
        agents,
        providers: params.thread_providers.clone(),
        default_provider: params.provider.clone(),
        parent_cancel,
        fork_history,
        goal_executing,
    }
}

/// 同步 SessionMeta.collab 并落盘。
pub(crate) fn persist_collab_meta(params: &mut RunParams) {
    let rt = params.collab_hub.snapshot_runtime();
    params.session_meta.collab = if rt.tasks.is_empty() {
        None
    } else {
        Some(rt)
    };
    let _ = params.session_store.save_meta(&params.session_meta);
}

/// 处理 Collab GenMsg（流式/完成）。
pub(crate) fn apply_collab_chunk(
    lines: &mut Vec<ChatLine>,
    task_name: &str,
    prefix: &str,
    delta: &str,
) {
    if delta.is_empty() {
        return;
    }
    remove_assembling_lines(lines);
    // 找最近一条带此前缀的 Narrative 行
    let marker = format!("{prefix}");
    if let Some(last) = lines.iter_mut().rev().find(|l| {
        matches!(l.kind, LineKind::Narrative) && l.text.starts_with(&marker)
    }) {
        last.text.push_str(delta);
        last.rendered = None;
    } else {
        lines.push(ChatLine::new(
            LineKind::Narrative,
            format!("{marker}{delta}"),
        ));
    }
    let _ = task_name; // 保留参数便于日后侧栏
}

pub(crate) fn handle_collab_event(
    params: &mut RunParams,
    lines: &mut Vec<ChatLine>,
    ui_mode: &mut UiMode,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    turn: u32,
    task_name: &str,
    kind: CollabEventKind,
) {
    match kind {
        CollabEventKind::Spawned { agent, chapter_no } => {
            let ch = chapter_no
                .map(|c| format!(" 第{c}章"))
                .unwrap_or_default();
            lines.push(sys(format!(
                "协作 · 已派发 `{task_name}` → {agent}{ch}（后台运行）"
            )));
            persist_collab_meta(params);
            *follow_bottom = true;
        }
        CollabEventKind::Done {
            status,
            summary,
            has_pending,
        } => {
            let st = status.as_str();
            let pend = if has_pending { " · 有待入库" } else { "" };
            lines.push(sys(format!(
                "协作 · `{task_name}` [{st}]{pend}：{}",
                trunc_summary(&summary)
            )));
            persist_collab_meta(params);
            *follow_bottom = true;
            // 若主线程空闲且有 pending，立即进门闩
            if has_pending && matches!(ui_mode, UiMode::Idle) {
                try_enter_collab_pending_gate(params, lines, ui_mode, gen_tx, follow_bottom, turn);
            }
        }
    }
}

/// 主回合结束或空闲时，尝试弹出协作 pending 门闩。
pub(crate) fn try_enter_collab_pending_gate(
    params: &mut RunParams,
    lines: &mut Vec<ChatLine>,
    ui_mode: &mut UiMode,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
    turn: u32,
) {
    if !matches!(ui_mode, UiMode::Idle) {
        return;
    }
    let Some((task_name, pending)) = params.collab_hub.pop_pending() else {
        return;
    };
    let mut summaries = pending.change_summaries();
    for w in &pending.state_changes.warnings {
        summaries.push(format!("⚠ {w}"));
    }
    let diff = pending_diff_summary(&pending.narrative, &summaries);
    lines.push(sys(format!("协作写回 · `{task_name}`\n{diff}")));
    let n = summaries.len();
    let req = yes_no_request(
        "collab_pending",
        "协作写回",
        &format!("确认将协作任务 `{task_name}` 的约 {n} 项变更写入数据库？"),
        "提交",
        "确认入库",
        "丢弃",
        "放弃本次拟写入",
    );
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        req,
        UserInputPurpose::PendingWriteback {
            pending,
            turn,
            collab_task: Some(task_name),
        },
    );
}

/// 取消生成时顺带打断子任务。
pub(crate) fn cancel_collab_with_parent(params: &RunParams) {
    params.collab_hub.interrupt_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fork_none_empty() {
        let h = vec![
            ChatMessage::user("a"),
            ChatMessage::assistant("b"),
        ];
        assert!(fork_history_slice(&h, ForkTurns::None).is_empty());
        assert_eq!(fork_history_slice(&h, ForkTurns::All).len(), 2);
        assert_eq!(fork_history_slice(&h, ForkTurns::LastN(1)).len(), 2);
    }

    #[test]
    fn prefix_format() {
        assert!(collab_stream_prefix("drive", "t1", Some(3)).contains("第3章"));
    }
}
