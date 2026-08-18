//! turn
use super::*;


impl NarrativeAgent {
    pub fn new(config: AgentConfig) -> Self {
        Self::with_project_root(config, std::path::PathBuf::new())
    }

    pub fn with_project_root(config: AgentConfig, project_root: std::path::PathBuf) -> Self {
        Self {
            config: std::sync::Mutex::new(config),
            project_root,
        }
    }

    pub fn project_root(&self) -> &std::path::Path {
        &self.project_root
    }

    pub fn config(&self) -> AgentConfig {
        self.config
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// `/model` 切换时更新采样参数（路由已钉死的用途由上层决定是否调用）。
    pub fn set_sampling(
        &self,
        model: impl Into<String>,
        provider: impl Into<String>,
        temperature: Option<f64>,
        extra_body: Option<serde_json::Value>,
    ) {
        if let Ok(mut cfg) = self.config.lock() {
            cfg.model = model.into();
            cfg.provider = provider.into();
            cfg.temperature = temperature;
            cfg.extra_body = extra_body;
        }
    }

    /// 执行一回合。`history` 为不含本轮 user 的先前对话。
    /// `on_narrative_chunk` 仅接收叙事增量。
    /// `on_tool_summary` 在 Tool Loop 每次工具完成后回调。
    /// `on_phase` 在进入阶段时回调。
    /// `on_user_input`：处理 `request_user_input` 弹出卡片；返回 None 表示取消。
    /// `on_collab`：处理 spawn/wait/list；子 agent 应返回拒绝摘要。
    /// `allow_user_input`：false 时拒绝 request_user_input（协作子线程）。
    /// `max_tool_rounds`：Tool Loop 上限（1..=32）。
    /// `tool_allowlist`：若提供，与 `cfg.tools` 求交后再 `specs_for`（Drive 阶段白名单）。
    /// `sampling_override`：本轮覆盖 model/temperature/extra_body（如 Drive 正文用 `drive_prose`）。
    pub async fn run_turn<F, P, Ts, U, UFut, C, CFut>(
        &self,
        user_input: &str,
        history: &[ChatMessage],
        assemble_req: AssembleRequest,
        assembler: Arc<dyn ContextAssembler>,
        provider: Arc<dyn LlmProvider>,
        tools: &ToolRegistry,
        max_tool_rounds: u32,
        cancel: Option<Arc<AtomicBool>>,
        mut on_narrative_chunk: F,
        mut on_phase: P,
        mut on_tool_summary: Ts,
        on_user_input: U,
        on_collab: C,
        allow_user_input: bool,
        tool_allowlist: Option<&[String]>,
        sampling_override: Option<&TurnSampling>,
    ) -> Result<NarrativeTurnResult, String>
    where
        F: FnMut(&str),
        P: FnMut(TurnPhase),
        Ts: FnMut(&str),
        U: FnMut(crate::UserInputRequest) -> UFut,
        UFut: std::future::Future<Output = Option<crate::UserInputResponse>> + Send,
        C: FnMut(crate::tool::CollabToolCall) -> CFut,
        CFut: std::future::Future<Output = crate::tool::CollabToolResult> + Send,
    {
        let mut cfg = self.config();
        if let Some(ov) = sampling_override {
            if !ov.model.trim().is_empty() {
                cfg.model = ov.model.clone();
            }
            cfg.temperature = ov.temperature;
            cfg.extra_body = ov.extra_body.clone();
        }
        let ctx = assembler
            .assemble(assemble_req)
            .await
            .map_err(|e| e.to_string())?;
        let context_truncated = ctx.truncated;
        let context_note = ctx.trimmed_note.clone();

        // 与 specs_for 同一份有效列表：Drive 阶段白名单求交后，系统提示 tools_guidance 也只列本轮可用 tool
        let effective_tools: Vec<String> = match tool_allowlist {
            Some(allow) if allow.is_empty() => Vec::new(),
            Some(allow) => cfg
                .tools
                .iter()
                .filter(|t| allow.iter().any(|a| a == *t))
                .cloned()
                .collect(),
            None => cfg.tools.clone(),
        };
        let mut prompt_cfg = cfg.clone();
        prompt_cfg.tools = effective_tools.clone();
        let system = build_system_prompt(&ctx, &prompt_cfg, Some(self.project_root.as_path()));
        let near_nudge = body_near_nudge(&cfg.agent_id, history, user_input);
        let history_chars: usize = history.iter().map(|m| m.content.chars().count()).sum();
        let nudge_chars = near_nudge.as_ref().map(|s| s.chars().count()).unwrap_or(0);
        let prompt_tokens_est = ((system.chars().count()
            + history_chars
            + nudge_chars
            + user_input.chars().count())
            / 4) as u32;
        let messages = build_turn_messages(&system, history, user_input, near_nudge.as_deref());

        let tool_specs = tools.specs_for(&effective_tools);
        let mut tool_summaries = Vec::new();

        if !tool_specs.is_empty() {
            let loop_res = run_tool_loop(
                provider.clone(),
                &cfg.model,
                messages,
                tool_specs,
                tools,
                max_tool_rounds.clamp(1, 32),
                cancel.clone(),
                cfg.temperature,
                cfg.extra_body.clone(),
                &mut on_narrative_chunk,
                &mut on_phase,
                &mut on_tool_summary,
                on_user_input,
                on_collab,
                allow_user_input,
            )
            .await?;
            tool_summaries = loop_res.tool_summaries;
            if loop_res.cancelled {
                return Ok(cancelled_turn(
                    loop_res.narrative,
                    tool_summaries,
                    context_truncated,
                    context_note,
                    prompt_tokens_est,
                ));
            }
            // 正文已在 loop 里流式推过；直接进提取
            return finish_after_narrative(
                &cfg,
                user_input,
                history,
                loop_res.narrative,
                tool_summaries,
                context_truncated,
                context_note,
                prompt_tokens_est,
                provider,
                cancel,
                on_phase,
            )
            .await;
        }

        on_phase(TurnPhase::Streaming);

        let request = LlmRequest {
            messages: messages.clone(),
            model: cfg.model.clone(),
            stream: true,
            tools: None,
            temperature: cfg.temperature,
            extra_body: cfg.extra_body.clone(),
        };
        let stream = provider
            .stream(&request)
            .await
            .map_err(|e| e.to_string())?;

        let mut narrative = String::new();
        let mut stream = stream;
        while let Some(item) = stream.next().await {
            if is_cancelled(&cancel) {
                return Ok(cancelled_turn(
                    narrative,
                    tool_summaries,
                    context_truncated,
                    context_note,
                    prompt_tokens_est,
                ));
            }
            match item {
                Ok(xujing_llm::LlmStreamEvent::ContentDelta { text }) => {
                    if !text.is_empty() {
                        on_narrative_chunk(&text);
                        narrative.push_str(&text);
                    }
                }
                Ok(xujing_llm::LlmStreamEvent::ReasoningDelta { .. }) => {}
                Ok(xujing_llm::LlmStreamEvent::ToolCallDelta { .. }) => {
                    // 无 tools 配置时忽略
                }
                Ok(xujing_llm::LlmStreamEvent::Finished { .. }) => break,
                Err(e) => {
                    let msg = e.to_string();
                    if !narrative.is_empty() && is_benign_stream_eof_msg(&msg) {
                        break;
                    }
                    return Err(msg);
                }
            }
        }

        finish_after_narrative(
            &cfg,
            user_input,
            history,
            narrative,
            tool_summaries,
            context_truncated,
            context_note,
            prompt_tokens_est,
            provider,
            cancel,
            on_phase,
        )
        .await
    }
}

pub(super) async fn finish_after_narrative<P>(
    config: &AgentConfig,
    _user_input: &str,
    _history: &[ChatMessage],
    narrative: String,
    tool_summaries: Vec<ToolCallSummary>,
    context_truncated: bool,
    context_note: String,
    prompt_tokens_est: u32,
    _provider: Arc<dyn LlmProvider>,
    cancel: Option<Arc<AtomicBool>>,
    mut on_phase: P,
) -> Result<NarrativeTurnResult, String>
where
    P: FnMut(TurnPhase),
{
    if is_cancelled(&cancel) {
        return Ok(cancelled_turn(
            narrative,
            tool_summaries,
            context_truncated,
            context_note,
            prompt_tokens_est,
        ));
    }

    on_phase(TurnPhase::Extracting);

    if is_cancelled(&cancel) {
        return Ok(cancelled_turn(
            narrative,
            tool_summaries,
            context_truncated,
            context_note,
            prompt_tokens_est,
        ));
    }

    // 全项目门闩：无完整拟写入块 → 空 changes，不调用 Phase2 LLM
    let pending = if !xujing_db::has_complete_write_block(&narrative) {
        PendingWriteback::new(narrative.clone(), Default::default())
    } else if config.agent_id == "editor" {
        let parsed = xujing_db::parse_editor_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "outline" {
        // 确定性解析；空则不再 LLM 回退
        let parsed = xujing_db::parse_outline_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "body" {
        let parsed = xujing_db::parse_body_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "drive" {
        let parsed = xujing_db::parse_body_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "polish" {
        let parsed = xujing_db::parse_polish_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "worldbuild" {
        let parsed = xujing_db::parse_worldbuild_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "maintain" {
        let parsed = xujing_db::parse_maintain_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "character" {
        let parsed = xujing_db::parse_character_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else if config.agent_id == "shuangdian" {
        let parsed = xujing_db::parse_shuangdian_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    } else {
        // main：有块时复用 body 解析器（character/event/scene 等）
        let parsed = xujing_db::parse_body_write_block(&narrative);
        PendingWriteback::new(narrative.clone(), parsed)
    };

    let completion_tokens_est = (narrative.chars().count() / 4) as u32;
    Ok(NarrativeTurnResult {
        narrative,
        pending,
        tool_summaries,
        context_truncated,
        context_note,
        cancelled: false,
        prompt_tokens_est,
        completion_tokens_est,
    })
}
