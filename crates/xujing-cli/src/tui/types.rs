//! TUI 共享类型与 RunParams。
use super::*;

pub struct StatusModel {
    pub project_name: String,
    pub model: String,
    pub provider: String,
    pub sandbox: String,
    pub approval: String,
    pub db_ok: bool,
    pub session_short: String,
    pub agent_thread: String,
    /// 最近上下文粗估 tokens。
    pub last_ctx_tokens: u32,
    /// 当前 llm profile 名。
    pub profile: String,
    /// in_progress | deferred | complete
    pub worldbuild_status: String,
    /// 如 "2/5"
    pub worldbuild_progress: String,
    /// in_progress | reviewing | frozen
    pub outline_status: String,
    /// 如 "2/4"
    pub outline_progress: String,
}

pub struct RunParams {
    pub status: StatusModel,
    pub instructions: LoadedInstructions,
    pub agent: Arc<NarrativeAgent>,
    pub worldbuild_agent: Arc<NarrativeAgent>,
    pub outline_agent: Arc<NarrativeAgent>,
    pub body_agent: Arc<NarrativeAgent>,
    pub maintain_agent: Arc<NarrativeAgent>,
    pub character_agent: Arc<NarrativeAgent>,
    pub shuangdian_agent: Arc<NarrativeAgent>,
    pub editor_agent: Arc<NarrativeAgent>,
    pub polish_agent: Arc<NarrativeAgent>,
    pub drive_agent: Arc<NarrativeAgent>,
    pub assembler: Arc<dyn ContextAssembler>,
    pub provider: Arc<dyn LlmProvider>,
    pub tools: Arc<ToolRegistry>,
    pub commands: CommandRegistry,
    pub conn: Arc<Mutex<Connection>>,
    pub project_id: String,
    pub default_scene_id: Option<String>,
    pub sandbox: Arc<Mutex<DbSandbox>>,
    pub approval: Arc<Mutex<ApprovalPolicy>>,
    pub window_tokens: u32,
    pub budget_ratio: f64,
    /// Tool Loop 最大轮数（来自 xujing.toml [agent]）。
    pub max_tool_rounds: u32,
    /// 前文注入章数（xujing.toml [writing]）。
    pub prev_chapters: u32,
    pub inject_full_world_delta: bool,
    /// 技法研究目录名（相对项目根，默认 extractor）。
    pub extractor_dir: String,
    pub extractor_chunk_tokens: u32,
    pub extractor_overlap_tokens: u32,
    pub extractor_prefer_chapter_boundary: bool,
    /// /gc cc|wv 单元内切窗阈值（token；0=不切窗；xujing.toml [extractor]）。
    pub extractor_window_tokens: u32,
    /// /gc run all --parallel 域级并发上限（xujing.toml [extractor].max_parallel）。
    pub extractor_max_parallel: u32,
    pub session_store: Arc<JsonlSessionStore>,
    pub snapshot_store: Arc<WorldSnapshotStore>,
    pub session_meta: SessionMeta,
    pub history_events: Vec<TranscriptEvent>,
    pub db_path: PathBuf,
    pub project_root: PathBuf,
    pub subagents: SubagentRegistry,
    #[allow(dead_code)]
    pub evolution: EvolutionRegistry,
    /// 文风提取器（与 evolution 中同实例）。
    pub style_extractor: Arc<WritingStyleExtractor>,
    /// 段落效果提取器（写入全局库）。
    pub paragraph_effect_extractor: Arc<xujing_craft::ParagraphEffectExtractor>,
    /// 章纲技法提取器（写入全局库）。
    pub chapter_outline_extractor: Arc<xujing_craft::ChapterOutlineExtractor>,
    /// 世界观提取器（一书一卡，写入全局库）。
    pub worldview_extractor: Arc<xujing_craft::WorldviewExtractor>,
    /// 人物案例提取器（去专名类型化角色卡，写入全局库）。
    pub character_case_extractor: Arc<xujing_craft::CharacterCaseExtractor>,
    /// 爽点技法提取器（去专名爽点卡，写入全局库）。
    pub shuangdian_gc_extractor: Arc<xujing_craft::ShuangdianGcExtractor>,
    /// 卷纲技法提取器（去专名卷结构卡，写入全局库）。
    pub volume_outline_extractor: Arc<xujing_craft::VolumeOutlineExtractor>,
    /// 文风技法提取器（一书一文风指纹卡，写入全局库）。
    pub writing_style_gc_extractor: Arc<xujing_craft::WritingStyleGcExtractor>,
    /// 伏笔技法提取器（去专名伏笔节奏卡，写入全局库）。
    pub foreshadowing_extractor: Arc<xujing_craft::ForeshadowingExtractor>,
    /// 剧情循环技法提取器（去专名循环结构卡，写入全局库）。
    pub plot_loop_extractor: Arc<xujing_craft::PlotLoopExtractor>,
    /// 自定义技法提取器。
    pub custom_extractor: Arc<CustomCraftExtractor>,
    pub outline_master: Arc<OutlineCraftExtractor>,
    pub outline_volume_chapter: Arc<OutlineCraftExtractor>,
    pub outline_beats: Arc<OutlineCraftExtractor>,
    pub character_extractor: Arc<OutlineCraftExtractor>,
    pub shuangdian_extractor: Arc<OutlineCraftExtractor>,
    pub reverse_extractor: Arc<WorldReverseExtractor>,
    pub usage_enabled: bool,
    pub llm_profiles: HashMap<String, LlmProfile>,
    /// 用途 → profile 名（空=跟随 default）。
    pub llm_routing: HashMap<String, String>,
    pub llm_default: String,
    /// `[llm].http_proxy`；空=直连。
    pub llm_http_proxy: String,
    /// 各 agent 线程对应的 provider。
    pub thread_providers: HashMap<String, Arc<dyn xujing_llm::LlmProvider>>,
    pub active_profile: String,
    /// 本会话用户已主动切到 main，不再自动拽回 worldbuild。
    pub session_force_main: bool,
    /// 审计 tool 嵌套 LLM；`/model` 切换时同步（仅空路由跟随 default 的用途）。
    pub shared_llm: SharedLlmHandle,
    /// 与 DbQueryTool 共享的当前 agent 线程名（schema 查询用）。
    pub shared_agent: Arc<Mutex<String>>,
    /// Yes 派修队列（编辑审定后）。
    pub editor_fix_queue: VecDeque<FixRouteItem>,
    /// 两段式派修阶段。
    pub editor_fix_phase: EditorFixPhase,
    /// 本轮完整路由快照（写库阶段重建队列）。
    pub editor_fix_routes: Vec<FixRouteItem>,
    /// 草案阶段收集的 (路由, 草案正文)。
    pub editor_fix_drafts: Vec<(FixRouteItem, String)>,
    /// 与 get_goal/update_goal 共享的会话 Goal。
    pub shared_goal: SharedGoalHandle,
    pub goal_enabled: bool,
    pub goal_confirm: GoalConfirm,
    pub goal_max_plan_items: u32,
    pub goal_max_verify_rounds: u32,
    pub goal_max_audit_fix_rounds: u32,
    /// 修补轮次用尽仍红灯时是否默认采纳打勾（来自 `[goal] auto_accept_audit_exhaust`）。
    pub goal_auto_accept_audit_exhaust: bool,
    pub goal_worldbuild_audit_done: bool,
    pub goal_worldbuild_audit_red: bool,
    pub goal_worldbuild_audit_green: bool,
    pub goal_outline_audit_done: bool,
    pub goal_outline_audit_red: bool,
    /// 最近一次大纲审计总评为绿灯（摘要用，不作打勾谓词）。
    pub goal_outline_audit_green: bool,
    pub goal_body_audit_done: bool,
    pub goal_body_audit_red: bool,
    pub goal_body_audit_green: bool,
    /// 已跑过正文审计的章号（任意灯色；本会话 Goal ready 用）。
    pub goal_body_audited_chapters: Vec<i64>,
    /// 各章正文审计总评：`(chapter_no, "red"|"yellow"|"green")`。
    pub goal_body_audit_lights: Vec<(i64, String)>,
    pub goal_maintain_audit_done: bool,
    pub goal_editor_audit_done: bool,
    /// 上轮写库跳过警告（注入下轮 Goal nudge）。
    pub goal_last_commit_skip_hints: Vec<String>,
    /// 本会话已完成过 nudge 的计划项 id。
    pub goal_nudge_completed_item_ids: Vec<String>,
    /// LLM 未通过后强制再执行的计划项 id。
    pub goal_force_reexec_item_ids: Vec<String>,
    /// 当前正在 nudge 的计划项 id（回合结束后记入 nudge_completed）。
    pub goal_active_item_id: Option<String>,
    /// 当前 nudge 是否为审计红灯自动修补轮。
    pub goal_audit_fix_active: Option<String>,
    /// 审计红灯后已自动修补次数（item_id → rounds）。
    pub goal_audit_fix_rounds: Vec<(String, u32)>,
    /// 本会话已对计划项成功写库（applied>0）的 id。
    pub goal_committed_item_ids: Vec<String>,
    /// 最近一次 Goal 相关成功写库证据（注入项完成裁判）。
    pub goal_last_commit_evidence: String,
    /// 最近一次建设定/大纲/正文审计摘录与报告全文（按域各存一份；注入裁判/修补派发/红灯收敛）。
    pub goal_audit_memos: GoalAuditMemos,
    /// Goal 写项交付失败次数（空响应 / 拟写入未闭合 / 无拟写入）；item_id → rounds。
    pub goal_delivery_fail_rounds: Vec<(String, u32)>,
    /// 下轮 Goal nudge 注入的交付失败提示（用后清空）。
    pub goal_delivery_fail_hint: Option<String>,
    /// 最近审计黄灯改向建议摘录（注入下一项 nudge 一次后清空）。
    pub goal_last_audit_yellow_hints: Option<String>,
    /// 审计报告缺固定总评行时的重审次数；item_id → rounds。
    pub goal_audit_invalid_rounds: Vec<(String, u32)>,
    /// 本回合结束勿把 active item 记入 nudge_completed（交付失败）。
    pub goal_suppress_nudge_done: bool,
    /// 红灯修补未收敛：同一红项跨轮重复出现（本轮签名与上轮重叠），
    /// 置位后不再自动空转修补，直接转用户介入。
    pub goal_audit_fix_stalled: bool,
    /// Main 协作委派中枢（进程内；摘要同步 SessionMeta.collab）。
    pub collab_hub: Arc<super::collab::CollabHub>,
}

/// Editor 轻派修阶段：草案 → 汇总问答 → 最终稿/入库建议 → 写库。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorFixPhase {
    #[default]
    Idle,
    Drafting,
    /// 编辑汇总（可调 request_user_input）。
    Synthesizing,
    /// 已注入最终稿/入库复审，等待 editor 回合结束。
    Reviewing,
    Writing,
}

/// 统一问答卡片用途（系统门闩或 Tool Loop elicitation）。
pub(crate) enum UserInputPurpose {
    EditorDispatch {
        routes: Vec<FixRouteItem>,
    },
    EditorCommitWrite {
        reason: String,
    },
    EditorToolElicit {
        response_tx: tokio::sync::oneshot::Sender<Option<UserInputResponse>>,
        cancel: Arc<AtomicBool>,
        turn: u32,
        user_text: String,
        phase: TurnPhase,
    },
    PendingWriteback {
        pending: PendingWriteback,
        turn: u32,
        /// 协作子任务的 task_name（普通写库门闩为 None）。
        collab_task: Option<String>,
    },
    CraftConfirm {
        pending: PendingCraftUpdate,
        run_dir: Option<PathBuf>,
    },
    /// 段落效果 → 全局库确认。
    #[allow(dead_code)] // 段效已改为按章自动写库；保留门闩处理以兼容旧会话
    GlobalCraftConfirm {
        pending: xujing_db::PendingGlobalEffectsUpdate,
        run_dir: Option<PathBuf>,
    },
    ExtractOverwrite {
        path: PathBuf,
        source_path: String,
        existing_title: String,
        kind: CraftExtractKind,
        max_chunks: Option<ExtractSlice>,
        max_chapters: Option<ExtractSlice>,
        brief: Option<String>,
    },
    StyleAudit {
        pending: PendingCraftUpdate,
        profile: serde_json::Value,
        audit: StyleAuditReport,
        round: u32,
        sample_title: String,
        sample_text: String,
        run_dir: Option<PathBuf>,
    },
    /// Goal Assist：计划就绪后确认是否执行。
    GoalPlanConfirm,
    /// Goal Assist：验收未通过，确认是否按缺口重计划。
    GoalVerifyContinue {
        gap: String,
        new_items: Vec<GoalPlanItem>,
    },
    /// Drive 细纲门闩：修改 | 审计 | 生成正文
    DriveBeatsGate,
    /// Drive 正文门闩：修改 | 审计 | 采纳
    DriveProseGate,
    /// Drive 效果澄清门闩：继续说明 | 确认并出细纲
    DriveClarifyGate,
    /// 手动 /drive 重写已有正文章：确认重写 | 取消
    DriveRewriteConfirm,
    /// 手动 /drive 同章门闩态且 brief 变化：继续门闩 | 重开闭环
    DriveGateRestartConfirm,
}

impl UserInputPurpose {
    /// 门闩卡片 kind 标签（供 `--gate dsh` 落盘给 DSH 判断用途）。
    pub(crate) fn kind_label(&self) -> &'static str {
        match self {
            UserInputPurpose::EditorDispatch { .. } => "editor_dispatch",
            UserInputPurpose::EditorCommitWrite { .. } => "editor_commit",
            UserInputPurpose::EditorToolElicit { .. } => "elicit",
            UserInputPurpose::PendingWriteback { .. } => "writeback",
            UserInputPurpose::CraftConfirm { .. } => "craft_confirm",
            UserInputPurpose::GlobalCraftConfirm { .. } => "global_craft_confirm",
            UserInputPurpose::ExtractOverwrite { .. } => "extract_overwrite",
            UserInputPurpose::StyleAudit { .. } => "style_audit",
            UserInputPurpose::GoalPlanConfirm => "goal_plan",
            UserInputPurpose::GoalVerifyContinue { .. } => "goal_verify",
            UserInputPurpose::DriveBeatsGate => "drive_beats",
            UserInputPurpose::DriveProseGate => "drive_prose",
            UserInputPurpose::DriveClarifyGate => "drive_clarify",
            UserInputPurpose::DriveRewriteConfirm => "drive_rewrite",
            UserInputPurpose::DriveGateRestartConfirm => "drive_gate_restart",
        }
    }
}

pub(crate) fn routing_follows_default(params: &RunParams, purpose: &str) -> bool {
    let empty = |k: &str| {
        params
            .llm_routing
            .get(k)
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
    };
    // drive_prose 空时跟 drive；仅当 drive 也空才跟 /model 的 default
    if purpose == "drive_prose" {
        return empty("drive_prose") && empty("drive");
    }
    empty(purpose)
}

/// 用途 → profile 名；`drive_prose` 空时先跟 `drive` 再 default。
pub(crate) fn resolve_routing_profile_name(params: &RunParams, purpose: &str) -> String {
    let direct = params
        .llm_routing
        .get(purpose)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    if let Some(n) = direct {
        return n.to_string();
    }
    if purpose == "drive_prose" {
        if let Some(n) = params
            .llm_routing
            .get("drive")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return n.to_string();
        }
    }
    params.llm_default.clone()
}

pub(crate) fn stage_llm_from_params(params: &RunParams, purpose: &str) -> StageLlm {
    let name = resolve_routing_profile_name(params, purpose);
    let profile = params
        .llm_profiles
        .get(&name)
        .or_else(|| params.llm_profiles.get(&params.active_profile));
    match profile {
        Some(p) => StageLlm {
            model: p.model.clone(),
            temperature: p.temperature,
            extra_body: p.extra_body_json(),
        },
        None => StageLlm::model_only(params.status.model.clone()),
    }
}

pub(crate) fn turn_sampling_from_params(params: &RunParams, purpose: &str) -> TurnSampling {
    let s = stage_llm_from_params(params, purpose);
    TurnSampling {
        model: s.model,
        temperature: s.temperature,
        extra_body: s.extra_body,
    }
}

/// Drive 正文 gen/revise 用 `drive_prose` provider；其余用线程默认。
pub(crate) fn resolve_thread_provider(
    params: &RunParams,
) -> (
    Arc<dyn xujing_llm::LlmProvider>,
    Option<TurnSampling>,
) {
    let use_drive_prose = params.status.agent_thread == "drive"
        && params
            .session_meta
            .drive
            .as_ref()
            .map(|d| matches!(d.stage, DriveStage::GenProse | DriveStage::ReviseProse))
            .unwrap_or(false);
    if use_drive_prose {
        let provider = params
            .thread_providers
            .get("drive_prose")
            .cloned()
            .or_else(|| params.thread_providers.get("drive").cloned())
            .unwrap_or_else(|| params.provider.clone());
        let sampling = turn_sampling_from_params(params, "drive_prose");
        (provider, Some(sampling))
    } else {
        let provider = params
            .thread_providers
            .get(&params.status.agent_thread)
            .cloned()
            .unwrap_or_else(|| params.provider.clone());
        (provider, None)
    }
}

/// 大纲注入是否走「近端」模式（正文生成收敛体积）：
/// body 恒 true；drive 仅正文/采纳阶段 true（细纲阶段保留全量大纲供设计 beats）。
pub(crate) fn outline_near_for_thread(params: &RunParams) -> bool {
    match params.status.agent_thread.as_str() {
        "body" => true,
        "drive" => params
            .session_meta
            .drive
            .as_ref()
            .map(|d| d.stage.is_prose_work() || d.stage.allows_writeback())
            .unwrap_or(false),
        _ => false,
    }
}

#[derive(Clone)]
pub(crate) enum LineKind {
    Narrative,
    System,
    Tool,
    User,
    Error,
    /// `/extract` 阶段标题（分色）。
    ExtractStage,
    /// `/extract` 流式预览正文（每阶段最多展示尾 10 行）。
    ExtractPreview,
    /// Agent【技法】自检块（独立分色）。
    CraftCheck,
    /// 思维链进行中状态行（主聊仅一行动效，正文在侧栏）。
    Thinking,
}

#[derive(Clone)]
pub(crate) struct ChatLine {
    pub(crate) kind: LineKind,
    pub(crate) text: String,
    /// 渲染缓存（随行存储；text 变化时清空）。
    pub(crate) rendered: Option<RenderedCache>,
}

/// 单条聊天行的渲染缓存：Markdown 解析结果 + 软折行行数。
#[derive(Clone)]
pub(crate) struct RenderedCache {
    /// 计算时所用折行宽度；不一致则重算。
    pub(crate) wrap_width: u16,
    /// 计算时行文本字节数；不一致则重算（兜底失效）。
    pub(crate) text_len: usize,
    /// 是否带「▌ 虚静」块首（影响行数）。
    pub(crate) assistant_block_start: bool,
    /// 解析出的逻辑行（Narrative 为 Markdown 行，其余单行）。
    pub(crate) lines: Vec<Line<'static>>,
    /// 逻辑行在 `wrap_width` 下的软折行总行数（与渲染同源）。
    pub(crate) row_count: u16,
}

impl ChatLine {
    pub(crate) fn new(kind: LineKind, text: String) -> Self {
        ChatLine {
            kind,
            text,
            rendered: None,
        }
    }

    pub(crate) fn set_text(&mut self, text: String) {
        self.text = text;
        self.rendered = None;
    }

    /// 缓存有效则复用，否则重算并回填；返回缓存引用。
    pub(crate) fn get_or_render(
        &mut self,
        wrap_width: u16,
        assistant_block_start: bool,
    ) -> &RenderedCache {
        let invalid = match &self.rendered {
            Some(c) => {
                c.wrap_width != wrap_width
                    || c.text_len != self.text.len()
                    || c.assistant_block_start != assistant_block_start
            }
            None => true,
        };
        if invalid {
            let rendered = chat_line_to_ratatui(self, wrap_width, assistant_block_start);
            // User / Thinking 已按显示宽度预折行，勿再 WordWrap；其余仍走 Paragraph 软折
            let row_count = match self.kind {
                LineKind::User | LineKind::Thinking => rendered.len() as u16,
                _ => Paragraph::new(rendered.clone())
                    .wrap(Wrap { trim: false })
                    .line_count(wrap_width) as u16,
            };
            self.rendered = Some(RenderedCache {
                wrap_width,
                text_len: self.text.len(),
                assistant_block_start,
                lines: rendered,
                row_count,
            });
        }
        self.rendered.as_ref().expect("刚刚填充的缓存")
    }
}

/// Extract 流式预览缓冲（当前阶段）。
pub(crate) struct ExtractPreviewBuf {
    pub(crate) stage: String,
    pub(crate) acc: String,
    /// 思维链动效中（尚无正文）。
    pub(crate) thinking: bool,
    /// 动效帧 0..3。
    pub(crate) think_frame: u8,
}

/// 多域并行时按域隔离预览，避免后一域打断前一域尾窗。
#[derive(Default)]
pub(crate) struct ExtractPreviewState {
    pub(crate) by_domain: std::collections::HashMap<String, ExtractPreviewBuf>,
    /// 当前展示 10 行尾窗的域。
    pub(crate) focus: Option<String>,
}

impl ExtractPreviewState {
    pub(crate) fn clear(&mut self) {
        self.by_domain.clear();
        self.focus = None;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.by_domain.is_empty()
    }

    pub(crate) fn focused(&self) -> Option<&ExtractPreviewBuf> {
        self.focus.as_ref().and_then(|k| self.by_domain.get(k))
    }

    pub(crate) fn focused_mut(&mut self) -> Option<&mut ExtractPreviewBuf> {
        let k = self.focus.clone()?;
        self.by_domain.get_mut(&k)
    }
}

/// 从阶段标签取域名（`pe · …` / `段效 · …` → 前缀）。
/// `思维链 · pe · …` 跳过「思维链」段，避免并行时各域挤进同一键。
pub(crate) fn extract_progress_domain_key(stage: &str) -> String {
    let mut parts = stage.split(" · ").map(str::trim).filter(|s| !s.is_empty());
    let first = parts.next().unwrap_or(stage);
    if first == "思维链" {
        parts.next().unwrap_or(first).to_string()
    } else {
        first.to_string()
    }
}

/// 右侧思维链全文小窗（不入库 / 不写 transcript）。
#[derive(Default)]
pub(crate) struct ThinkingPanel {
    pub(crate) text: String,
    /// 按域隔离的原文；`text` 为带域标题的拼接，供侧栏渲染。
    pub(crate) by_domain: std::collections::BTreeMap<String, String>,
    pub(crate) scroll: u16,
    pub(crate) follow_bottom: bool,
    /// 主聊是否仍用尾窗展示思维链（正文 `LlmDelta` / Chunk 后关闭）。
    pub(crate) stream_to_chat: bool,
}

impl ThinkingPanel {
    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.by_domain.clear();
        self.scroll = 0;
        self.follow_bottom = true;
        self.stream_to_chat = true;
    }

    pub(crate) fn clear_domain(&mut self, key: &str) {
        self.by_domain.remove(key);
        if self.by_domain.is_empty() {
            self.clear();
            return;
        }
        self.rebuild_text();
    }

    pub(crate) fn visible(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub(crate) fn domain_text(&self, key: &str) -> &str {
        self.by_domain.get(key).map(String::as_str).unwrap_or("")
    }

    pub(crate) fn append_domain(&mut self, key: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        self.by_domain
            .entry(key.to_string())
            .or_default()
            .push_str(delta);
        self.rebuild_text();
    }

    fn rebuild_text(&mut self) {
        if self.by_domain.len() <= 1 {
            self.text = self
                .by_domain
                .values()
                .next()
                .cloned()
                .unwrap_or_default();
            return;
        }
        let mut out = String::new();
        for (k, v) in &self.by_domain {
            if v.trim().is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("── ");
            out.push_str(k);
            out.push_str(" ──\n");
            out.push_str(v);
        }
        self.text = out;
    }

    pub(crate) fn stop_chat_stream(&mut self) {
        self.stream_to_chat = false;
    }
}

pub(crate) enum UiMode {
    Idle,
    Generating {
        cancel: Arc<AtomicBool>,
        turn: u32,
        user_text: String,
        /// Streaming=主输出可纠偏；ToolCalling/Extracting=仅可排队。
        phase: TurnPhase,
    },
    /// `/extract` 后台文风提取。
    Extracting {
        cancel: Arc<AtomicBool>,
    },
    /// `/… audit` 后台嵌套 LLM（不阻塞主循环）。
    Auditing {
        tool: String,
        cancel: Arc<AtomicBool>,
        /// 动效帧。
        tick: u32,
    },
    /// 统一可点击问答卡片（系统门闩 + request_user_input）。
    AwaitingUserInput {
        overlay: OverlayState,
        purpose: UserInputPurpose,
    },
    /// `/goal-auto`：LLM 代确认进行中（门闩数据暂存，裁决后走同一套 apply）。
    GoalGateJudging {
        cancel: Arc<AtomicBool>,
        request: UserInputRequest,
        purpose: UserInputPurpose,
        tick: u32,
    },
    /// 用户选「合并要求」后：等待合并审计要求。
    AwaitingEditorBrief,
    /// `/resume` 无参：↑↓ 选择会话，Enter 确认。
    PickingSession {
        sessions: Vec<SessionMeta>,
        selected: usize,
    },
    /// `/rewind`：↑↓ 选择用户消息，Enter 同会话回退到发送前。
    PickingRewind {
        /// (turn, preview, full_text)
        items: Vec<(u32, String, String)>,
        selected: usize,
    },
}

pub(crate) enum GenMsg {
    Chunk(String),
    Phase(TurnPhase),
    ToolSummary(String),
    /// Tool Loop 请求用户填卡片；答完经 oneshot 回传（None=取消）。
    NeedUserInput {
        request: UserInputRequest,
        response_tx: tokio::sync::oneshot::Sender<Option<UserInputResponse>>,
    },
    /// 协作子任务流式增量（带前缀，避免与 main 混行）。
    CollabChunk {
        task_name: String,
        prefix: String,
        delta: String,
    },
    CollabPhase {
        task_name: String,
        phase: TurnPhase,
    },
    CollabToolSummary {
        task_name: String,
        summary: String,
    },
    CollabEvent {
        task_name: String,
        kind: CollabEventKind,
    },
    Done(Result<NarrativeTurnResult, String>),
    ExtractProgress(ExtractProgress),
    ExtractDone(Result<WritingStyleExtractResult, String>),
    GlobalExtractDone(Result<xujing_craft::ParagraphEffectExtractResult, String>),
    GlobalAllExtractDone(Result<xujing_craft::GcAllResult, String>),
    ExtractResumeDone(Result<ExtractResumeResult, String>),
    ReverseDone(Result<ReverseRunResult, String>),
    StyleAuditRevised(
        Result<
            (
                PendingCraftUpdate,
                serde_json::Value,
                StyleAuditReport,
                u32,
                String,
                String,
                Option<std::path::PathBuf>,
            ),
            String,
        >,
    ),
    /// 斜杠 `/… audit` 后台完成。
    AuditDone {
        tool: String,
        result: Result<String, String>,
        /// body_audit 等工具回传的章号（避免入库后指针 +1 记错已审章）。
        chapter_no: Option<i64>,
    },
    /// Goal 主模型计划/验收完成。
    GoalLlmDone {
        kind: GoalLlmKind,
        result: Result<String, String>,
    },
    /// Goal 代确认 LLM 完成。
    GoalGateDone {
        result: Result<String, String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GoalLlmKind {
    Plan,
    Verify,
    ItemDone { item_id: String },
}

/// 协作子任务生命周期事件（上屏 + 同步 meta）。
#[derive(Debug, Clone)]
pub(crate) enum CollabEventKind {
    Spawned {
        agent: String,
        chapter_no: Option<i64>,
    },
    Done {
        status: xujing_core::CollabTaskStatus,
        summary: String,
        has_pending: bool,
    },
}
