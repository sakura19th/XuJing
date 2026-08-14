//! Tool Loop（Chat Completions 版 Codex 节奏）：
//! 带着工具列表流式采样；有工具就执行再续轮（needs_follow_up）；
//! 有正文就定稿，禁止扔掉重问。
//! `request_user_input` 经 elicitation 回调暂停，答完后回灌再续轮。
//! `spawn_agent` / `wait_agent` / `list_agents` 经 collab 回调由编排层处理。

use crate::earth_name::{EARTH_NAME_TOOL, EARTH_NAME_TOOL_LEGACY};
use crate::output::ToolCallSummary;
use crate::tool::{
    is_collab_tool_name, parse_collab_tool_call, CollabToolCall, CollabToolResult, ToolRegistry,
    LIST_AGENTS_TOOL_NAME, SPAWN_AGENT_TOOL_NAME, WAIT_AGENT_TOOL_NAME,
};
use crate::ui_progress::UiProgressBridge;
use crate::user_input::{
    normalize_user_input_request, parse_user_input_args, UserInputRequest, UserInputResponse,
    REQUEST_USER_INPUT_TOOL_NAME,
};
use crate::TurnPhase;
use futures::StreamExt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use xujing_llm::{
    is_benign_stream_eof_msg, ChatMessage, LlmProvider, LlmRequest, LlmStreamEvent, ToolCall,
    ToolCallAssembler, ToolSpec,
};

/// 将 API/模型侧工具名规范为注册表 id（兼容旧中文名）。
fn resolve_tool_call_name(name: &str) -> &str {
    if name == EARTH_NAME_TOOL_LEGACY {
        EARTH_NAME_TOOL
    } else {
        name
    }
}

pub struct ToolLoopResult {
    pub messages: Vec<ChatMessage>,
    pub tool_summaries: Vec<ToolCallSummary>,
    /// 本回合定稿叙事（已通过 on_chunk 推送过增量）。
    pub narrative: String,
    pub hit_max_rounds: bool,
    pub cancelled: bool,
}

struct RoundOutcome {
    content: String,
    tool_calls: Vec<ToolCall>,
    cancelled: bool,
}

/// 流式跑一轮：可带或不带 tools。
async fn stream_one_round<F>(
    provider: &Arc<dyn LlmProvider>,
    model: &str,
    messages: &[ChatMessage],
    tools: Option<&[ToolSpec]>,
    cancel: &Option<Arc<AtomicBool>>,
    emit_content: bool,
    temperature: Option<f64>,
    extra_body: &Option<serde_json::Value>,
    mut on_chunk: F,
) -> Result<RoundOutcome, String>
where
    F: FnMut(&str),
{
    let is_cancelled = || {
        cancel
            .as_ref()
            .map(|c| c.load(Ordering::SeqCst))
            .unwrap_or(false)
    };

    let request = LlmRequest {
        messages: messages.to_vec(),
        model: model.to_string(),
        stream: true,
        tools: tools.map(|t| t.to_vec()),
        temperature,
        extra_body: extra_body.clone(),
    };
    let mut stream = provider
        .stream(&request)
        .await
        .map_err(|e| e.to_string())?;

    let mut content = String::new();
    let mut assembler = ToolCallAssembler::new();
    let mut saw_content = false;
    let mut last_thinking = std::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let progress = UiProgressBridge::global();
    if emit_content {
        progress.thinking("Agent · 生成中");
    }

    while let Some(item) = stream.next().await {
        if is_cancelled() {
            return Ok(RoundOutcome {
                content,
                tool_calls: assembler.finish(),
                cancelled: true,
            });
        }
        match item {
            Ok(LlmStreamEvent::ContentDelta { text }) => {
                if !text.is_empty() {
                    saw_content = true;
                    if emit_content {
                        on_chunk(&text);
                    }
                    content.push_str(&text);
                }
            }
            Ok(LlmStreamEvent::ReasoningDelta { text }) => {
                if emit_content {
                    if !text.is_empty() {
                        progress.reasoning("Agent · 生成中", text);
                    } else if !saw_content
                        && last_thinking.elapsed() >= Duration::from_millis(300)
                    {
                        last_thinking = std::time::Instant::now();
                        progress.thinking("Agent · 生成中");
                    }
                }
            }
            Ok(LlmStreamEvent::ToolCallDelta {
                index,
                id,
                name,
                arguments,
            }) => {
                assembler.push(index, id, name, arguments);
            }
            Ok(LlmStreamEvent::Finished { .. }) => break,
            Err(e) => {
                let msg = e.to_string();
                if !content.is_empty() && is_benign_stream_eof_msg(&msg) {
                    break;
                }
                return Err(msg);
            }
        }
    }

    Ok(RoundOutcome {
        content,
        tool_calls: assembler.finish(),
        cancelled: false,
    })
}

/// 在叙事定稿前跑工具循环（流式 + needs_follow_up）。
/// `on_user_input`：处理 `request_user_input`；返回 None 表示取消。
/// `on_collab`：处理 spawn/wait/list；子线程应返回「仅 root 可用」类错误摘要。
/// `allow_user_input`：false 时拒绝 `request_user_input`（子 agent 深度锁）。
pub async fn run_tool_loop<F, P, Ts, U, UFut, C, CFut>(
    provider: Arc<dyn LlmProvider>,
    model: &str,
    mut messages: Vec<ChatMessage>,
    tool_specs: Vec<ToolSpec>,
    tools: &ToolRegistry,
    max_rounds: u32,
    cancel: Option<Arc<AtomicBool>>,
    temperature: Option<f64>,
    extra_body: Option<serde_json::Value>,
    mut on_chunk: F,
    mut on_phase: P,
    mut on_tool_summary: Ts,
    mut on_user_input: U,
    mut on_collab: C,
    allow_user_input: bool,
) -> Result<ToolLoopResult, String>
where
    F: FnMut(&str),
    P: FnMut(TurnPhase),
    Ts: FnMut(&str),
    U: FnMut(UserInputRequest) -> UFut,
    UFut: Future<Output = Option<UserInputResponse>> + Send,
    C: FnMut(CollabToolCall) -> CFut,
    CFut: Future<Output = CollabToolResult> + Send,
{
    let mut tool_summaries = Vec::new();

    if tool_specs.is_empty() {
        return Ok(ToolLoopResult {
            messages,
            tool_summaries,
            narrative: String::new(),
            hit_max_rounds: false,
            cancelled: false,
        });
    }

    let is_cancelled = || {
        cancel
            .as_ref()
            .map(|c| c.load(Ordering::SeqCst))
            .unwrap_or(false)
    };

    for round in 0..max_rounds {
        if is_cancelled() {
            return Ok(ToolLoopResult {
                messages,
                tool_summaries,
                narrative: String::new(),
                hit_max_rounds: false,
                cancelled: true,
            });
        }

        // 开流先当生成中；真要执行工具时再切 ToolCalling
        on_phase(TurnPhase::Streaming);
        let outcome = stream_one_round(
            &provider,
            model,
            &messages,
            Some(&tool_specs),
            &cancel,
            /*emit_content*/ true,
            temperature,
            &extra_body,
            &mut on_chunk,
        )
        .await?;

        if outcome.cancelled {
            return Ok(ToolLoopResult {
                messages,
                tool_summaries,
                narrative: outcome.content,
                hit_max_rounds: false,
                cancelled: true,
            });
        }

        if outcome.tool_calls.is_empty() {
            // 正常定稿
            if !outcome.content.is_empty() {
                return Ok(ToolLoopResult {
                    messages,
                    tool_summaries,
                    narrative: outcome.content,
                    hit_max_rounds: false,
                    cancelled: false,
                });
            }
            // 带着 tools 回了空包，且本轮已查过库 → 不带 tools 再流一次
            if !tool_summaries.is_empty() {
                on_phase(TurnPhase::Streaming);
                let retry = stream_one_round(
                    &provider,
                    model,
                    &messages,
                    None,
                    &cancel,
                    true,
                    temperature,
                    &extra_body,
                    &mut on_chunk,
                )
                .await?;
                return Ok(ToolLoopResult {
                    messages,
                    tool_summaries,
                    narrative: retry.content,
                    hit_max_rounds: false,
                    cancelled: retry.cancelled,
                });
            }
            return Ok(ToolLoopResult {
                messages,
                tool_summaries,
                narrative: String::new(),
                hit_max_rounds: false,
                cancelled: false,
            });
        }

        // 本轮还要调工具，但已是最后一轮额度 → 不再执行，强制收尾
        if round + 1 >= max_rounds {
            messages.push(ChatMessage::system(format!(
                "已达工具调用上限（{max_rounds} 轮）。请基于已有信息直接回答用户，不要再请求工具。"
            )));
            on_phase(TurnPhase::Streaming);
            let final_out = stream_one_round(
                &provider,
                model,
                &messages,
                None,
                &cancel,
                true,
                temperature,
                &extra_body,
                &mut on_chunk,
            )
            .await?;
            return Ok(ToolLoopResult {
                messages,
                tool_summaries,
                narrative: final_out.content,
                hit_max_rounds: true,
                cancelled: final_out.cancelled,
            });
        }

        // 工具轮旁白保留进 messages（供 body_audit 注入草稿）；定稿叙事仍以续轮为准
        on_phase(TurnPhase::ToolCalling);
        messages.push(ChatMessage::assistant_tool_calls(
            outcome.content.clone(),
            outcome.tool_calls.clone(),
        ));

        for call in &outcome.tool_calls {
            if is_cancelled() {
                return Ok(ToolLoopResult {
                    messages,
                    tool_summaries,
                    narrative: String::new(),
                    hit_max_rounds: false,
                    cancelled: true,
                });
            }
            let tool_name = resolve_tool_call_name(&call.function.name).to_string();
            let stage = tool_stage_label(&tool_name);
            let progress = UiProgressBridge::global();
            progress.stage(stage.clone());
            let summary = if tool_name == REQUEST_USER_INPUT_TOOL_NAME {
                if !allow_user_input {
                    format!(
                        "调用了 {REQUEST_USER_INPUT_TOOL_NAME} · 失败：仅 root/main 线程可用；\
请把需用户拍板的问题写回主对话，由主助手调用本工具"
                    )
                } else {
                    execute_user_input(call, &mut on_user_input).await
                }
            } else if is_collab_tool_name(&tool_name) {
                execute_collab(call, &tool_name, &mut on_collab).await
            } else {
                execute_one(tools, call, &outcome.content, &messages).await
            };
            // 非审计：结果一次性进尾窗；审计已在嵌套 stream 里推过增量
            if !tool_name.ends_with("_audit") && !summary.trim().is_empty() {
                progress.dump_body(stage, &summary);
            }
            on_tool_summary(&summary);
            tool_summaries.push(ToolCallSummary {
                text: summary.clone(),
                tool: Some(tool_name.clone()),
            });
            messages.push(ChatMessage::tool(
                call.id.clone(),
                tool_name,
                summary,
            ));
        }
        // needs_follow_up：继续下一轮 stream
    }

    Ok(ToolLoopResult {
        messages,
        tool_summaries,
        narrative: String::new(),
        hit_max_rounds: true,
        cancelled: false,
    })
}

async fn execute_collab<C, CFut>(call: &ToolCall, tool_name: &str, on_collab: &mut C) -> String
where
    C: FnMut(CollabToolCall) -> CFut,
    CFut: Future<Output = CollabToolResult> + Send,
{
    let args: serde_json::Value = serde_json::from_str(&call.function.arguments)
        .unwrap_or_else(|_| serde_json::json!({}));
    let parsed = match parse_collab_tool_call(tool_name, &args) {
        Ok(c) => c,
        Err(e) => return format!("调用了 {tool_name} · 失败：{e}"),
    };
    let label = match &parsed {
        CollabToolCall::Spawn(a) => format!(
            "调用了 {SPAWN_AGENT_TOOL_NAME} · agent={} task={}",
            a.agent,
            a.resolved_task_name()
        ),
        CollabToolCall::Wait { timeout_ms } => {
            format!("调用了 {WAIT_AGENT_TOOL_NAME} · timeout_ms={timeout_ms}")
        }
        CollabToolCall::List { .. } => format!("调用了 {LIST_AGENTS_TOOL_NAME}"),
    };
    let res = on_collab(parsed).await;
    let body = res.summary.trim();
    if body.is_empty() {
        label
    } else if body.starts_with("调用了 ") {
        body.to_string()
    } else {
        format!("{label}\n{body}")
    }
}

async fn execute_user_input<U, UFut>(call: &ToolCall, on_user_input: &mut U) -> String
where
    U: FnMut(UserInputRequest) -> UFut,
    UFut: Future<Output = Option<UserInputResponse>> + Send,
{
    let args: serde_json::Value = serde_json::from_str(&call.function.arguments)
        .unwrap_or_else(|_| serde_json::json!({}));
    let req = match parse_user_input_args(&args) {
        Ok(r) => r,
        Err(e) => {
            return format!("调用了 {REQUEST_USER_INPUT_TOOL_NAME} · 失败：{e}");
        }
    };
    let (req, warn) = match normalize_user_input_request(req) {
        Ok(x) => x,
        Err(e) => {
            return format!("调用了 {REQUEST_USER_INPUT_TOOL_NAME} · 失败：{e}");
        }
    };
    let n = req.questions.len();
    let mut summary_prefix = format!("调用了 {REQUEST_USER_INPUT_TOOL_NAME} · 向用户提问 {n} 题");
    if let Some(w) = warn {
        summary_prefix.push_str(&format!("（{w}）"));
    }
    match on_user_input(req).await {
        Some(resp) => {
            let json = resp.to_tool_json();
            format!("{summary_prefix}\n用户回答：{json}")
        }
        None => {
            format!(
                "{summary_prefix}\n{}",
                UserInputResponse::cancelled_json()
            )
        }
    }
}

async fn execute_one(
    tools: &ToolRegistry,
    call: &ToolCall,
    round_content: &str,
    messages: &[ChatMessage],
) -> String {
    let tool_name = resolve_tool_call_name(&call.function.name);
    let Some(tool) = tools.get(tool_name) else {
        return format!("调用了 {} · 失败：未知工具", call.function.name);
    };
    let mut args: serde_json::Value = serde_json::from_str(&call.function.arguments)
        .unwrap_or_else(|_| serde_json::json!({}));
    if tool_name == "body_audit" {
        args = crate::audit_tool::enrich_body_audit_args(args, round_content, messages);
    }
    match tool.invoke(args).await {
        Ok(res) => {
            if let Some(report) = res.data.get("report").and_then(|v| v.as_str()) {
                if !report.trim().is_empty() {
                    return report.to_string();
                }
            }
            // 无 report 时：优先 summary；summary 过短则附带 pretty data
            let summary = res.summary.trim().to_string();
            if summary.chars().count() >= 80 {
                return summary;
            }
            let data_s = if res.data.is_null() {
                String::new()
            } else {
                serde_json::to_string_pretty(&res.data).unwrap_or_default()
            };
            if data_s.trim().is_empty() || data_s == "{}" || data_s == "null" {
                return if summary.is_empty() {
                    format!("调用了 {tool_name} · 完成")
                } else {
                    summary
                };
            }
            if summary.is_empty() {
                data_s
            } else {
                format!("{summary}\n{data_s}")
            }
        }
        Err(e) => format!("调用了 {tool_name} · 失败：{e}"),
    }
}

fn tool_stage_label(name: &str) -> String {
    if name.ends_with("_audit") {
        format!("审计 · {name}")
    } else {
        format!("工具 · {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{StubDbQuery, StubDbWrite};
    use xujing_llm::StubProvider;

    #[tokio::test]
    async fn loop_invokes_db_query_then_streams_narrative() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(StubDbQuery));
        reg.register(Arc::new(StubDbWrite));
        let specs = reg.specs_for(&["db_query".into()]);
        let provider = Arc::new(StubProvider::new());
        let messages = vec![ChatMessage::user("请查库里的总纲")];
        let mut seen = Vec::new();
        let mut chunks = String::new();
        let result = run_tool_loop(
            provider,
            "stub",
            messages,
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |s| chunks.push_str(s),
            |_| {},
            |s| seen.push(s.to_string()),
            |_| async { None },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert!(!result.cancelled);
        assert!(!result.narrative.is_empty(), "查完库后应流式交出正文");
        assert!(chunks.contains("Stub") || result.narrative.contains("Stub"));
        assert!(!result.tool_summaries.is_empty());
    }

    #[tokio::test]
    async fn first_round_no_tools_returns_narrative() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(StubDbQuery));
        let specs = reg.specs_for(&["db_query".into()]);
        let provider = Arc::new(StubProvider::new());
        let messages = vec![ChatMessage::user("随便写一句开场")];
        let result = run_tool_loop(
            provider,
            "stub",
            messages,
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_| async { None },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert!(!result.hit_max_rounds);
        assert!(!result.narrative.is_empty());
        assert!(!result.messages.iter().any(|m| m.role == xujing_llm::Role::Tool));
        assert!(result.tool_summaries.is_empty());
    }

    #[tokio::test]
    async fn max_rounds_one_forces_final_without_executing() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(StubDbQuery));
        let specs = reg.specs_for(&["db_query".into()]);
        let provider = Arc::new(StubProvider::new());
        let messages = vec![ChatMessage::user("请查库")];
        let result = run_tool_loop(
            provider,
            "stub",
            messages,
            specs,
            &reg,
            1,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_| async { None },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert!(result.hit_max_rounds);
        assert!(!result.narrative.is_empty());
        assert!(!result.messages.iter().any(|m| m.role == xujing_llm::Role::Tool));
    }

    /// 查完库后带着工具列表回空包 → 不带工具再流一轮。
    #[tokio::test]
    async fn empty_after_tools_retries_without_tools() {
        use async_trait::async_trait;
        use std::sync::atomic::AtomicUsize;
        use xujing_llm::{LlmError, LlmRequest, LlmStream, Role};

        struct ScriptedProvider {
            step: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for ScriptedProvider {
            fn name(&self) -> &str {
                "scripted"
            }

            async fn complete(
                &self,
                _request: &LlmRequest,
            ) -> Result<xujing_llm::LlmCompleteResult, LlmError> {
                Err(LlmError::Provider("complete unused".into()))
            }

            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                let n = self.step.fetch_add(1, Ordering::SeqCst);
                let has_tools = request
                    .tools
                    .as_ref()
                    .map(|t| !t.is_empty())
                    .unwrap_or(false);
                let has_tool_msg = request.messages.iter().any(|m| m.role == Role::Tool);
                let events = match n {
                    0 => {
                        assert!(has_tools);
                        vec![
                            Ok(LlmStreamEvent::ToolCallDelta {
                                index: 0,
                                id: Some("c1".into()),
                                name: Some("db_query".into()),
                                arguments: Some(r#"{"scope":"summary"}"#.into()),
                            }),
                            Ok(LlmStreamEvent::Finished {
                                finish_reason: Some("tool_calls".into()),
                            }),
                        ]
                    }
                    1 => {
                        assert!(has_tools);
                        assert!(has_tool_msg);
                        // 空包
                        vec![Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("stop".into()),
                        })]
                    }
                    _ => {
                        assert!(!has_tools);
                        assert!(has_tool_msg);
                        vec![
                            Ok(LlmStreamEvent::ContentDelta {
                                text: "根据查询结果：总纲如下。".into(),
                            }),
                            Ok(LlmStreamEvent::Finished {
                                finish_reason: Some("stop".into()),
                            }),
                        ]
                    }
                };
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(StubDbQuery));
        let specs = reg.specs_for(&["db_query".into()]);
        let provider = Arc::new(ScriptedProvider {
            step: AtomicUsize::new(0),
        });
        let result = run_tool_loop(
            provider,
            "stub",
            vec![ChatMessage::user("请查库")],
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_| async { None },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert_eq!(result.narrative, "根据查询结果：总纲如下。");
        assert!(!result.tool_summaries.is_empty());
    }

    /// 空 args 的 body_audit 应在 invoke 前从本轮【正文】注入 chapter_text。
    #[tokio::test]
    async fn body_audit_args_enriched_from_round_content() {
        use async_trait::async_trait;
        use crate::tool::{Tool, ToolError, ToolKind, ToolResult};
        use std::sync::atomic::AtomicUsize;
        use std::sync::Mutex;
        use xujing_llm::{LlmError, LlmRequest, LlmStream};

        struct CaptureBodyAudit {
            last_args: Mutex<Option<serde_json::Value>>,
        }

        #[async_trait]
        impl Tool for CaptureBodyAudit {
            fn name(&self) -> &str {
                "body_audit"
            }
            fn description(&self) -> &str {
                "capture"
            }
            fn schema(&self) -> serde_json::Value {
                serde_json::json!({
                    "type": "object",
                    "properties": { "chapter_text": { "type": "string" } }
                })
            }
            fn kind(&self) -> ToolKind {
                ToolKind::Read
            }
            async fn invoke(&self, args: serde_json::Value) -> Result<ToolResult, ToolError> {
                *self.last_args.lock().unwrap() = Some(args.clone());
                Ok(ToolResult {
                    summary: "【审计】ok【审计结束】".into(),
                    data: serde_json::json!({ "report": "【审计】ok【审计结束】" }),
                })
            }
        }

        struct BodyThenAuditProvider {
            step: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for BodyThenAuditProvider {
            fn name(&self) -> &str {
                "body-then-audit"
            }
            async fn complete(
                &self,
                _request: &LlmRequest,
            ) -> Result<xujing_llm::LlmCompleteResult, LlmError> {
                Err(LlmError::Provider("complete unused".into()))
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                let n = self.step.fetch_add(1, Ordering::SeqCst);
                let has_tools = request
                    .tools
                    .as_ref()
                    .map(|t| !t.is_empty())
                    .unwrap_or(false);
                let events = if n == 0 {
                    assert!(has_tools);
                    let body = format!(
                        "【正文】\ntitle: 测\n---\n{}\n【正文结束】",
                        "戊".repeat(50)
                    );
                    vec![
                        Ok(LlmStreamEvent::ContentDelta { text: body }),
                        Ok(LlmStreamEvent::ToolCallDelta {
                            index: 0,
                            id: Some("c1".into()),
                            name: Some("body_audit".into()),
                            arguments: Some("{}".into()),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("tool_calls".into()),
                        }),
                    ]
                } else {
                    vec![
                        Ok(LlmStreamEvent::ContentDelta {
                            text: "【审计】通过【审计结束】".into(),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("stop".into()),
                        }),
                    ]
                };
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let capture = Arc::new(CaptureBodyAudit {
            last_args: Mutex::new(None),
        });
        let mut reg = ToolRegistry::new();
        reg.register(capture.clone());
        let specs = reg.specs_for(&["body_audit".into()]);
        let result = run_tool_loop(
            Arc::new(BodyThenAuditProvider {
                step: AtomicUsize::new(0),
            }),
            "stub",
            vec![ChatMessage::user("写并审计")],
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_| async { None },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert!(!result.cancelled);
        let args = capture.last_args.lock().unwrap().clone().expect("invoked");
        let text = args
            .get("chapter_text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(
            text.contains("戊"),
            "invoke 前应注入本轮正文, got args={args}"
        );
    }

    #[tokio::test]
    async fn request_user_input_elicits_and_continues() {
        use async_trait::async_trait;
        use crate::user_input::{
            RequestUserInputTool, UserInputAnswer, UserInputResponse, REQUEST_USER_INPUT_TOOL_NAME,
        };
        use std::sync::atomic::AtomicUsize;
        use xujing_llm::{LlmError, LlmRequest, LlmStream, Role};

        struct ElicitThenDoneProvider {
            step: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for ElicitThenDoneProvider {
            fn name(&self) -> &str {
                "elicit"
            }
            async fn complete(
                &self,
                _request: &LlmRequest,
            ) -> Result<xujing_llm::LlmCompleteResult, LlmError> {
                Err(LlmError::Provider("complete unused".into()))
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                let step = self.step.fetch_add(1, Ordering::SeqCst);
                let has_tools = request
                    .tools
                    .as_ref()
                    .map(|t| !t.is_empty())
                    .unwrap_or(false);
                let has_tool_msg = request.messages.iter().any(|m| m.role == Role::Tool);
                let events = if step == 0 && has_tools {
                    vec![
                        Ok(LlmStreamEvent::ToolCallDelta {
                            index: 0,
                            id: Some("c1".into()),
                            name: Some(REQUEST_USER_INPUT_TOOL_NAME.into()),
                            arguments: Some(
                                r#"{"questions":[{"id":"q1","header":"H","question":"选？","options":[{"label":"A(推荐)","description":"a"},{"label":"B","description":"b"}]}]}"#.into(),
                            ),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("tool_calls".into()),
                        }),
                    ]
                } else {
                    assert!(has_tool_msg || step > 0);
                    vec![
                        Ok(LlmStreamEvent::ContentDelta {
                            text: "已按你的选择定稿。".into(),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("stop".into()),
                        }),
                    ]
                };
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(RequestUserInputTool));
        let specs = reg.specs_for(&[REQUEST_USER_INPUT_TOOL_NAME.into()]);
        let result = run_tool_loop(
            Arc::new(ElicitThenDoneProvider {
                step: AtomicUsize::new(0),
            }),
            "stub",
            vec![ChatMessage::user("请问我")],
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_req| async {
                let mut resp = UserInputResponse::default();
                resp.answers.insert(
                    "q1".into(),
                    UserInputAnswer {
                        answers: vec!["A(推荐)".into()],
                    },
                );
                Some(resp)
            },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: "协作未启用".into(),
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert_eq!(result.narrative, "已按你的选择定稿。");
        assert!(result
            .tool_summaries
            .iter()
            .any(|s| s.text.contains(REQUEST_USER_INPUT_TOOL_NAME)));
        assert!(result
            .tool_summaries
            .iter()
            .any(|s| s.text.contains("A(推荐)")));
    }

    #[tokio::test]
    async fn spawn_agent_callback_returns_immediately() {
        use async_trait::async_trait;
        use crate::tool::{CollabToolCall, SpawnAgentTool, SPAWN_AGENT_TOOL_NAME};
        use std::sync::atomic::AtomicUsize;
        use xujing_llm::{LlmError, LlmRequest, LlmStream, Role};

        struct SpawnThenDone {
            step: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for SpawnThenDone {
            fn name(&self) -> &str {
                "spawn"
            }
            async fn complete(
                &self,
                _request: &LlmRequest,
            ) -> Result<xujing_llm::LlmCompleteResult, LlmError> {
                Err(LlmError::Provider("complete unused".into()))
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                let step = self.step.fetch_add(1, Ordering::SeqCst);
                let has_tools = request
                    .tools
                    .as_ref()
                    .map(|t| !t.is_empty())
                    .unwrap_or(false);
                let has_tool_msg = request.messages.iter().any(|m| m.role == Role::Tool);
                let events = if step == 0 && has_tools {
                    vec![
                        Ok(LlmStreamEvent::ToolCallDelta {
                            index: 0,
                            id: Some("c1".into()),
                            name: Some(SPAWN_AGENT_TOOL_NAME.into()),
                            arguments: Some(
                                r#"{"agent":"drive","task":"写第1章","chapter_no":1}"#.into(),
                            ),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("tool_calls".into()),
                        }),
                    ]
                } else {
                    assert!(has_tool_msg || step > 0);
                    vec![
                        Ok(LlmStreamEvent::ContentDelta {
                            text: "已派发 drive_1。".into(),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("stop".into()),
                        }),
                    ]
                };
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(SpawnAgentTool));
        let specs = reg.specs_for(&[SPAWN_AGENT_TOOL_NAME.into()]);
        let result = run_tool_loop(
            Arc::new(SpawnThenDone {
                step: AtomicUsize::new(0),
            }),
            "stub",
            vec![ChatMessage::user("派发")],
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_| async { None },
            |call| async move {
                match call {
                    CollabToolCall::Spawn(a) => crate::tool::CollabToolResult {
                        summary: format!(
                            r#"{{"task_name":"{}"}}"#,
                            a.resolved_task_name()
                        ),
                    },
                    _ => crate::tool::CollabToolResult {
                        summary: "unexpected".into(),
                    },
                }
            },
            true,
        )
        .await
        .expect("loop");
        assert_eq!(result.narrative, "已派发 drive_1。");
        assert!(result
            .tool_summaries
            .iter()
            .any(|s| s.text.contains("drive_1")));
    }

    #[tokio::test]
    async fn child_thread_rejects_request_user_input() {
        use async_trait::async_trait;
        use crate::user_input::{RequestUserInputTool, REQUEST_USER_INPUT_TOOL_NAME};
        use std::sync::atomic::AtomicUsize;
        use xujing_llm::{LlmError, LlmRequest, LlmStream, Role};

        struct ElicitProvider {
            step: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for ElicitProvider {
            fn name(&self) -> &str {
                "elicit-child"
            }
            async fn complete(
                &self,
                _request: &LlmRequest,
            ) -> Result<xujing_llm::LlmCompleteResult, LlmError> {
                Err(LlmError::Provider("complete unused".into()))
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                let step = self.step.fetch_add(1, Ordering::SeqCst);
                let has_tools = request
                    .tools
                    .as_ref()
                    .map(|t| !t.is_empty())
                    .unwrap_or(false);
                let events = if step == 0 && has_tools {
                    vec![
                        Ok(LlmStreamEvent::ToolCallDelta {
                            index: 0,
                            id: Some("c1".into()),
                            name: Some(REQUEST_USER_INPUT_TOOL_NAME.into()),
                            arguments: Some(
                                r#"{"questions":[{"id":"q1","header":"H","question":"选？","options":[{"label":"A","description":"a"},{"label":"B","description":"b"}]}]}"#.into(),
                            ),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("tool_calls".into()),
                        }),
                    ]
                } else {
                    vec![
                        Ok(LlmStreamEvent::ContentDelta {
                            text: "子线程不能问用户。".into(),
                        }),
                        Ok(LlmStreamEvent::Finished {
                            finish_reason: Some("stop".into()),
                        }),
                    ]
                };
                Ok(Box::pin(futures::stream::iter(events)))
            }
        }

        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(RequestUserInputTool));
        let specs = reg.specs_for(&[REQUEST_USER_INPUT_TOOL_NAME.into()]);
        let mut elicit_called = false;
        let result = run_tool_loop(
            Arc::new(ElicitProvider {
                step: AtomicUsize::new(0),
            }),
            "stub",
            vec![ChatMessage::user("子任务")],
            specs,
            &reg,
            8,
            None,
            None,
            None,
            |_| {},
            |_| {},
            |_| {},
            |_req| {
                elicit_called = true;
                async { None }
            },
            |_| async {
                crate::tool::CollabToolResult {
                    summary: String::new(),
                }
            },
            false, // 子线程
        )
        .await
        .expect("loop");
        assert!(!elicit_called);
        assert!(result
            .tool_summaries
            .iter()
            .any(|s| s.text.contains("仅 root/main")));
        assert_eq!(result.narrative, "子线程不能问用户。");
    }
}
