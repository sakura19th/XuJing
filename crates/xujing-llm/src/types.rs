use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// OpenAI function-calling 的单次调用。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    #[serde(default = "default_tool_call_type")]
    pub r#type: String,
    pub function: ToolCallFunction,
}

fn default_tool_call_type() -> String {
    "function".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallFunction {
    pub name: String,
    /// JSON 字符串形式的参数对象。
    pub arguments: String,
}

/// 发给模型的工具定义（Chat Completions `tools[]`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    #[serde(rename = "type", default = "default_tool_spec_type")]
    pub r#type: String,
    pub function: ToolFunctionSpec,
}

fn default_tool_spec_type() -> String {
    "function".into()
}

impl ToolSpec {
    pub fn function(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: serde_json::Value,
    ) -> Self {
        Self {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunctionSpec {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    #[serde(default)]
    pub content: String,
    /// assistant 发起的 tool_calls。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// role=tool 时对应的 call id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// role=tool 时的工具名（部分网关需要）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant_tool_calls(content: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_calls: Some(tool_calls),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn tool(
        tool_call_id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub messages: Vec<ChatMessage>,
    pub model: String,
    /// 若 true，期望流式；阶段2提取仍用非流式 complete。
    pub stream: bool,
    /// 可供模型调用的工具；None/空 = 不启用 function calling。
    pub tools: Option<Vec<ToolSpec>>,
    /// 采样温度；None = 不传。
    pub temperature: Option<f64>,
    /// 厂商扩展字段，合并进请求 JSON。
    pub extra_body: Option<serde_json::Value>,
}

impl LlmRequest {
    pub fn simple(messages: Vec<ChatMessage>, model: impl Into<String>, stream: bool) -> Self {
        Self {
            messages,
            model: model.into(),
            stream,
            tools: None,
            temperature: None,
            extra_body: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LlmCompleteResult {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
}

impl LlmCompleteResult {
    pub fn has_tool_calls(&self) -> bool {
        !self.tool_calls.is_empty()
    }
}

/// 流式事件：正文增量、思维链增量、工具调用增量、结束。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamEvent {
    ContentDelta {
        text: String,
    },
    /// 思考/推理增量（可不展示原文，仅作心跳）。
    ReasoningDelta {
        text: String,
    },
    ToolCallDelta {
        index: u32,
        id: Option<String>,
        name: Option<String>,
        /// 参数 JSON 片段，由调用方拼接。
        arguments: Option<String>,
    },
    Finished {
        finish_reason: Option<String>,
    },
}

/// 把流式 ToolCallDelta 按 index 拼成完整 ToolCall 列表。
#[derive(Debug, Default)]
pub struct ToolCallAssembler {
    slots: Vec<PartialToolCall>,
}

#[derive(Debug, Default, Clone)]
struct PartialToolCall {
    id: String,
    name: String,
    arguments: String,
}

impl ToolCallAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(
        &mut self,
        index: u32,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    ) {
        let i = index as usize;
        while self.slots.len() <= i {
            self.slots.push(PartialToolCall::default());
        }
        let slot = &mut self.slots[i];
        if let Some(id) = id {
            if !id.is_empty() {
                slot.id = id;
            }
        }
        if let Some(name) = name {
            if !name.is_empty() {
                slot.name = name;
            }
        }
        if let Some(args) = arguments {
            slot.arguments.push_str(&args);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|s| s.name.is_empty())
    }

    pub fn finish(self) -> Vec<ToolCall> {
        self.slots
            .into_iter()
            .filter(|s| !s.name.is_empty())
            .enumerate()
            .map(|(i, s)| ToolCall {
                id: if s.id.is_empty() {
                    format!("call_{i}")
                } else {
                    s.id
                },
                r#type: "function".into(),
                function: ToolCallFunction {
                    name: s.name,
                    arguments: if s.arguments.is_empty() {
                        "{}".into()
                    } else {
                        s.arguments
                    },
                },
            })
            .collect()
    }
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("provider error: {0}")]
    Provider(String),
    #[error("http error: {0}")]
    Http(String),
    #[error("not configured: {0}")]
    NotConfigured(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembler_joins_argument_fragments() {
        let mut a = ToolCallAssembler::new();
        a.push(
            0,
            Some("c1".into()),
            Some("db_query".into()),
            Some(r#"{"a":"#.into()),
        );
        a.push(0, None, None, Some(r#"1}"#.into()));
        let calls = a.finish();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "c1");
        assert_eq!(calls[0].function.name, "db_query");
        assert_eq!(calls[0].function.arguments, r#"{"a":1}"#);
    }
}
