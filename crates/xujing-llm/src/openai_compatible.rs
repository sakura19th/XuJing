//! OpenAI 兼容 Chat Completions（Bearer + /chat/completions）。

use crate::{
    ChatMessage, LlmCompleteResult, LlmError, LlmProvider, LlmRequest, LlmStream, LlmStreamEvent,
    Role, ToolCall, ToolCallFunction, ToolSpec,
};
use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// 仅限制建连；不设整请求 timeout，避免 SSE/长 JSON 被 120s 掐断。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const ERR_BODY_MAX: usize = 512;

pub struct OpenAiCompatibleProvider {
    name: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl OpenAiCompatibleProvider {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self::new_with_proxy(base_url, api_key, None)
            .expect("直连 HTTP 客户端构建失败")
    }

    /// `proxy`：非空则经该 HTTP/SOCKS 代理出网；空/`None` 直连。
    pub fn new_with_proxy(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        proxy: Option<&str>,
    ) -> Result<Self, String> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let api_key = api_key.into();
        let mut builder = reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT);
        if let Some(url) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
            let p = reqwest::Proxy::all(url).map_err(|e| format!("无效 http_proxy「{url}」: {e}"))?;
            builder = builder.proxy(p);
        }
        let client = builder
            .build()
            .map_err(|e| format!("构建 HTTP 客户端失败: {e}"))?;
        Ok(Self {
            name: "openai_compatible".into(),
            base_url,
            api_key,
            client,
        })
    }
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: Vec<serde_json::Value>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<&'a [ToolSpec]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
}

/// 基础 Chat Completions body + temperature + extra_body 合并（后者覆盖同名键）。
pub fn build_chat_body(request: &LlmRequest, stream: bool) -> serde_json::Value {
    let tools_ref = request.tools.as_deref().filter(|t| !t.is_empty());
    let base = ChatCompletionRequest {
        model: &request.model,
        messages: to_api_messages(&request.messages),
        stream,
        tools: tools_ref,
        temperature: request.temperature,
    };
    let mut body = serde_json::to_value(&base).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(extra) = &request.extra_body {
        merge_json(&mut body, extra);
    }
    body
}

fn merge_json(dst: &mut serde_json::Value, src: &serde_json::Value) {
    match (dst, src) {
        (serde_json::Value::Object(d), serde_json::Value::Object(s)) => {
            for (k, v) in s {
                match d.get_mut(k) {
                    Some(existing) => merge_json(existing, v),
                    None => {
                        d.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (d, s) => *d = s.clone(),
    }
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Option<ApiMsg>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ApiMsg {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ApiToolCall>>,
}

#[derive(Deserialize)]
struct ApiToolCall {
    id: Option<String>,
    #[serde(default)]
    r#type: Option<String>,
    function: Option<ApiToolCallFn>,
}

#[derive(Deserialize)]
struct ApiToolCallFn {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct StreamChunk {
    choices: Vec<StreamChoice>,
}

#[derive(Deserialize)]
struct StreamChoice {
    delta: StreamDelta,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct StreamDelta {
    content: Option<String>,
    /// DeepSeek 等：思维链增量。
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<StreamToolCallDelta>>,
}

#[derive(Deserialize)]
struct StreamToolCallDelta {
    index: Option<u32>,
    id: Option<String>,
    function: Option<StreamToolCallFnDelta>,
}

#[derive(Deserialize)]
struct StreamToolCallFnDelta {
    name: Option<String>,
    arguments: Option<String>,
}

fn role_str(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    }
}

fn to_api_messages(messages: &[ChatMessage]) -> Vec<serde_json::Value> {
    messages
        .iter()
        .map(|m| {
            let mut obj = serde_json::json!({
                "role": role_str(m.role),
                "content": m.content,
            });
            if let Some(calls) = &m.tool_calls {
                obj["tool_calls"] = serde_json::to_value(calls).unwrap_or(serde_json::Value::Null);
            }
            if let Some(id) = &m.tool_call_id {
                obj["tool_call_id"] = serde_json::json!(id);
            }
            if let Some(name) = &m.name {
                obj["name"] = serde_json::json!(name);
            }
            obj
        })
        .collect()
}

fn map_tool_calls(raw: Option<Vec<ApiToolCall>>) -> Vec<ToolCall> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.into_iter()
        .filter_map(|c| {
            let function = c.function?;
            Some(ToolCall {
                id: c.id.unwrap_or_else(|| format!("call_{}", uuid_simple())),
                r#type: c.r#type.unwrap_or_else(|| "function".into()),
                function: ToolCallFunction {
                    name: function.name.unwrap_or_default(),
                    arguments: function.arguments.unwrap_or_else(|| "{}".into()),
                },
            })
        })
        .filter(|c| !c.function.name.is_empty())
        .collect()
}

fn uuid_simple() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

fn truncate_err(s: &str) -> String {
    let t: String = s.chars().take(ERR_BODY_MAX).collect();
    if s.chars().count() > ERR_BODY_MAX {
        format!("{t}…")
    } else {
        t
    }
}

/// 流式收尾常见伪错误（正文已齐，连接/解压尾帧异常）。
pub fn is_benign_stream_eof_msg(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("decoding response body")
}

fn is_benign_stream_eof(e: &reqwest::Error) -> bool {
    e.is_decode() || is_benign_stream_eof_msg(&e.to_string())
}

/// 解析一行 SSE，产出流式事件（供单测与 flush 复用）。
pub(crate) fn parse_sse_line_events(line: &str) -> Vec<LlmStreamEvent> {
    let mut out = Vec::new();
    let line = line.trim();
    if !line.starts_with("data:") {
        return out;
    }
    let data = line.trim_start_matches("data:").trim();
    if data == "[DONE]" {
        out.push(LlmStreamEvent::Finished {
            finish_reason: None,
        });
        return out;
    }
    let Ok(chunk) = serde_json::from_str::<StreamChunk>(data) else {
        return out;
    };
    for c in chunk.choices {
        if let Some(content) = c.delta.content {
            if !content.is_empty() {
                out.push(LlmStreamEvent::ContentDelta { text: content });
            }
        }
        let reasoning = c
            .delta
            .reasoning_content
            .filter(|s| !s.is_empty())
            .or_else(|| c.delta.reasoning.filter(|s| !s.is_empty()));
        if let Some(text) = reasoning {
            out.push(LlmStreamEvent::ReasoningDelta { text });
        }
        if let Some(tool_deltas) = c.delta.tool_calls {
            for td in tool_deltas {
                let (name, arguments) = td
                    .function
                    .map(|f| (f.name, f.arguments))
                    .unwrap_or((None, None));
                out.push(LlmStreamEvent::ToolCallDelta {
                    index: td.index.unwrap_or(0),
                    id: td.id,
                    name,
                    arguments,
                });
            }
        }
        if let Some(reason) = c.finish_reason {
            out.push(LlmStreamEvent::Finished {
                finish_reason: Some(reason),
            });
        }
    }
    out
}

fn flush_buf_events(buf: &mut String) -> Vec<LlmStreamEvent> {
    let mut events = Vec::new();
    let mut saw_finished = false;
    for line in buf.lines() {
        for ev in parse_sse_line_events(line) {
            if matches!(ev, LlmStreamEvent::Finished { .. }) {
                saw_finished = true;
            }
            events.push(ev);
        }
    }
    buf.clear();
    if !saw_finished {
        events.push(LlmStreamEvent::Finished {
            finish_reason: None,
        });
    }
    events
}

#[async_trait]
impl LlmProvider for OpenAiCompatibleProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
        if self.api_key.is_empty() {
            return Err(LlmError::NotConfigured("api_key empty".into()));
        }
        let url = format!("{}/chat/completions", self.base_url);
        let body = build_chat_body(&request, false);
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(LlmError::Http(format!(
                "{status}: {}",
                truncate_err(&text)
            )));
        }
        let parsed: ChatCompletionResponse = resp
            .json()
            .await
            .map_err(|e| LlmError::Provider(e.to_string()))?;
        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| LlmError::Provider("empty completion".into()))?;
        let finish_reason = choice.finish_reason;
        let message = choice
            .message
            .ok_or_else(|| LlmError::Provider("empty message".into()))?;
        let tool_calls = map_tool_calls(message.tool_calls);
        let content = message.content.unwrap_or_default();
        // 有的模型带着工具列表时会先回「空正文、也不调工具」的空包；不当致命错误，交给上层重问或 stream。
        Ok(LlmCompleteResult {
            content,
            tool_calls,
            finish_reason,
        })
    }

    async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
        if self.api_key.is_empty() {
            return Err(LlmError::NotConfigured("api_key empty".into()));
        }
        let url = format!("{}/chat/completions", self.base_url);
        let body = build_chat_body(&request, true);
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(LlmError::Http(format!(
                "{status}: {}",
                truncate_err(&text)
            )));
        }

        let mut byte_stream = resp.bytes_stream();
        let (tx, rx) =
            tokio::sync::mpsc::unbounded_channel::<Result<LlmStreamEvent, LlmError>>();
        tokio::spawn(async move {
            let mut line_buf = String::new();
            let mut saw_finished = false;
            let mut had_payload = false;
            while let Some(item) = byte_stream.next().await {
                match item {
                    Ok(bytes) => {
                        let chunk_str = String::from_utf8_lossy(&bytes);
                        line_buf.push_str(&chunk_str);
                        while let Some(pos) = line_buf.find('\n') {
                            let line: String = line_buf.drain(..=pos).collect();
                            for ev in parse_sse_line_events(&line) {
                                if matches!(ev, LlmStreamEvent::Finished { .. }) {
                                    saw_finished = true;
                                }
                                if matches!(
                                    ev,
                                    LlmStreamEvent::ContentDelta { .. }
                                        | LlmStreamEvent::ReasoningDelta { .. }
                                        | LlmStreamEvent::ToolCallDelta { .. }
                                ) {
                                    had_payload = true;
                                }
                                let _ = tx.send(Ok(ev));
                            }
                            if saw_finished {
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        if is_benign_stream_eof(&e) && !line_buf.is_empty() {
                            for ev in flush_buf_events(&mut line_buf) {
                                let _ = tx.send(Ok(ev));
                            }
                            return;
                        }
                        if is_benign_stream_eof(&e) && (saw_finished || had_payload) {
                            if !saw_finished {
                                let _ = tx.send(Ok(LlmStreamEvent::Finished {
                                    finish_reason: None,
                                }));
                            }
                            return;
                        }
                        let _ = tx.send(Err(LlmError::Http(e.to_string())));
                        return;
                    }
                }
            }
            if !line_buf.trim().is_empty() {
                for ev in flush_buf_events(&mut line_buf) {
                    let _ = tx.send(Ok(ev));
                }
            } else if !saw_finished {
                let _ = tx.send(Ok(LlmStreamEvent::Finished {
                    finish_reason: None,
                }));
            }
        });

        Ok(Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            match rx.recv().await {
                Some(item) => Some((item, rx)),
                None => None,
            }
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolCallAssembler;

    #[test]
    fn new_with_proxy_empty_ok() {
        assert!(OpenAiCompatibleProvider::new_with_proxy(
            "https://api.openai.com/v1",
            "sk-test",
            None,
        )
        .is_ok());
        assert!(OpenAiCompatibleProvider::new_with_proxy(
            "https://api.openai.com/v1",
            "sk-test",
            Some("  "),
        )
        .is_ok());
        assert!(OpenAiCompatibleProvider::new_with_proxy(
            "https://api.openai.com/v1",
            "sk-test",
            Some("http://127.0.0.1:7890"),
        )
        .is_ok());
    }

    #[test]
    fn new_with_proxy_invalid_errs() {
        let Err(err) = OpenAiCompatibleProvider::new_with_proxy(
            "https://api.openai.com/v1",
            "sk-test",
            Some("not a url"),
        ) else {
            panic!("expected invalid proxy URL to fail");
        };
        assert!(err.contains("http_proxy") || err.contains("无效"), "{err}");
    }

    #[test]
    fn parse_sse_tool_call_deltas() {
        let line = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"db_query","arguments":"{\"x\":"}}]},"finish_reason":null}]}"#;
        let events = parse_sse_line_events(line);
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmStreamEvent::ToolCallDelta {
                index,
                id,
                name,
                arguments,
            } => {
                assert_eq!(*index, 0);
                assert_eq!(id.as_deref(), Some("call_1"));
                assert_eq!(name.as_deref(), Some("db_query"));
                assert_eq!(arguments.as_deref(), Some(r#"{"x":"#));
            }
            other => panic!("unexpected {other:?}"),
        }

        let line2 = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"1}"}}]},"finish_reason":"tool_calls"}]}"#;
        let events2 = parse_sse_line_events(line2);
        let mut asm = ToolCallAssembler::new();
        for ev in events.into_iter().chain(events2) {
            match ev {
                LlmStreamEvent::ToolCallDelta {
                    index,
                    id,
                    name,
                    arguments,
                } => asm.push(index, id, name, arguments),
                LlmStreamEvent::Finished { finish_reason } => {
                    assert_eq!(finish_reason.as_deref(), Some("tool_calls"));
                }
                _ => {}
            }
        }
        let calls = asm.finish();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.arguments, r#"{"x":1}"#);
    }

    #[test]
    fn parse_sse_reasoning_content() {
        let line = r#"data: {"choices":[{"delta":{"reasoning_content":"先想一步"},"finish_reason":null}]}"#;
        let events = parse_sse_line_events(line);
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmStreamEvent::ReasoningDelta { text } => assert_eq!(text, "先想一步"),
            other => panic!("unexpected {other:?}"),
        }
        let line2 = r#"data: {"choices":[{"delta":{"reasoning":"继续"},"finish_reason":null}]}"#;
        let events2 = parse_sse_line_events(line2);
        match &events2[0] {
            LlmStreamEvent::ReasoningDelta { text } => assert_eq!(text, "继续"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn build_chat_body_merges_temperature_and_extra() {
        let req = LlmRequest {
            messages: vec![crate::ChatMessage::user("hi")],
            model: "m".into(),
            stream: false,
            tools: None,
            temperature: Some(0.4),
            extra_body: Some(serde_json::json!({
                "reasoning_effort": "high",
                "thinking": { "type": "enabled" }
            })),
        };
        let body = build_chat_body(&req, false);
        assert_eq!(body["model"], "m");
        assert_eq!(body["stream"], false);
        assert_eq!(body["temperature"], 0.4);
        assert_eq!(body["reasoning_effort"], "high");
        assert_eq!(body["thinking"]["type"], "enabled");
    }
}
