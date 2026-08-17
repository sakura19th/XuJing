use crate::chapter_outline::extract_json_object;
use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::mpsc;
use xujing_core::PendingCraftUpdate;
use xujing_llm::{ChatMessage, LlmProvider, LlmRequest, LlmStreamEvent};

#[derive(Debug, Error)]
pub enum EvolutionError {
    #[error("{0}")]
    Message(String),
}

impl EvolutionError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Message(m) if m.contains("已取消"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CraftTypeDef {
    pub id: String,
    #[serde(default)]
    pub description: String,
}

/// 提取进度（TUI 展示）。
#[derive(Debug, Clone)]
pub enum ExtractProgress {
    /// 切分完成。`extract_unit`：`/gc` 填按章/装箱；项目 `/extract` 为 `None`（章优先再装箱）。
    Chunked {
        chapters: usize,
        chunks: usize,
        extract_unit: Option<ExtractUnitMode>,
    },
    Analyzing {
        index: usize,
        total: usize,
    },
    Merging,
    AuditingOutline,
    AuditingGenerate,
    AuditingScore,
    Revising,
    /// 阶段标题（流式预览分区）。
    Stage {
        label: String,
    },
    /// LLM 正文增量。
    LlmDelta {
        stage: String,
        text: String,
    },
    /// 思维链进行中（不携带原文；兼容占位动效）。
    Thinking {
        stage: String,
    },
    /// 思维链原文增量（主区尾窗 + 侧栏全文）。
    ReasoningDelta {
        stage: String,
        text: String,
    },
}

#[derive(Debug, Clone)]
pub struct StageLlm {
    pub model: String,
    pub temperature: Option<f64>,
    pub extra_body: Option<serde_json::Value>,
}

impl StageLlm {
    pub fn model_only(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            temperature: None,
            extra_body: None,
        }
    }
}

/// 全局技法（`/gc`）分析单元：按章或按配置 token 装箱。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractUnitMode {
    /// 按编号章拆分（默认）。
    #[default]
    Chapter,
    /// 按 `[extractor].chunk_tokens` 装箱切分。
    TokenChunk,
}

#[derive(Debug, Clone)]
pub struct EvolutionInput {
    /// 小说文件路径。
    pub path: Option<String>,
    pub project_id: String,
    pub craft_types: Vec<CraftTypeDef>,
    /// 若已读入文本可不重复读文件。
    pub text_excerpt: Option<String>,
    /// 切段分析用模型（兼容旧字段名：亦作缺省）。
    pub model: String,
    pub temperature: Option<f64>,
    pub extra_body: Option<serde_json::Value>,
    /// 合并 / 审计 / 修订阶段；None 则回退到 `model` + temperature/extra_body。
    pub merge_llm: Option<StageLlm>,
    pub audit_llm: Option<StageLlm>,
    pub revise_llm: Option<StageLlm>,
    /// 切段 tokens（粗估 chars/4）；缺省用策略默认 100000。
    pub chunk_tokens: Option<u32>,
    /// 全局技法（/gc cc|wv）单元内切窗阈值（token，粗估 chars/4）；
    /// 0=不切窗直接喂；None=用提取器默认。
    pub window_tokens: Option<u32>,
    pub overlap_tokens: Option<u32>,
    pub prefer_chapter_boundary: Option<bool>,
    /// 写入中间产物的项目根（可选）；有则写 `.xujing/extractor_runs/<id>/`。
    pub project_root: Option<String>,
    /// 取消标志（Esc）。
    pub cancel: Option<Arc<AtomicBool>>,
    /// 进度通道（可选）。
    pub progress: Option<mpsc::UnboundedSender<ExtractProgress>>,
    /// `/gc` 分析单元；项目 `/extract` 可忽略（默认按章语义不参与装箱）。
    pub extract_unit: ExtractUnitMode,
    /// 段/装箱切片（1-based）；None=全量。`TokenChunk` 时为装箱段范围；`Chapter` 时可作章内段限（旧行为）。
    pub max_chunks: Option<crate::ExtractSlice>,
    /// 编号正文章切片（跳过「开篇」）；None=不截章。
    pub max_chapters: Option<crate::ExtractSlice>,
    /// 自定义提取意图（custom kind）；可空。
    pub brief: Option<String>,
    /// 全局效果库已有目录摘要（段落效果章 merge 用）；可空。
    pub existing_global_effects_summary: Option<String>,
    /// 人物案例聚焦角色（/gc run cc --character=名字）；空=全书全部角色。
    /// 全量 `/gc run all` 可为逗号分隔多名（主角+重要配角）。
    pub focus_character: Option<String>,
    /// 仅分析这些单元下标（0-based，相对 `build_gc_analysis_units` 结果）；
    /// None=全量。供 `/gc run all` 按箱对齐调度与旧 pe/co 续跑。
    pub unit_indices: Option<Vec<usize>>,
    /// `/gc run all`：分析轮用「正文前缀 + 域任务后缀」三 message，便于前缀缓存。
    pub gc_all_prefix_cache: bool,
    /// `/gc run all`：只跑指定单元并落盘 pool/checkpoint，跳过全书 merge/入库（末尾再 finalize）。
    pub gc_all_defer_finalize: bool,
}

impl EvolutionInput {
    pub fn chunk_llm(&self) -> StageLlm {
        StageLlm {
            model: self.model.clone(),
            temperature: self.temperature,
            extra_body: self.extra_body.clone(),
        }
    }

    pub fn llm_for_merge(&self) -> StageLlm {
        self.merge_llm.clone().unwrap_or_else(|| self.chunk_llm())
    }

    pub fn llm_for_audit(&self) -> StageLlm {
        self.audit_llm.clone().unwrap_or_else(|| self.chunk_llm())
    }

    pub fn llm_for_revise(&self) -> StageLlm {
        self.revise_llm.clone().unwrap_or_else(|| self.chunk_llm())
    }

    /// 分析段的 0-based half-open 区间；无切片时为 `0..chunk_count`。
    pub fn chunk_range(&self, chunk_count: usize) -> std::ops::Range<usize> {
        match self.max_chunks {
            Some(slice) => slice.indices(chunk_count),
            None => 0..chunk_count,
        }
    }

    /// 兼容旧调用：区间终点（不保证从 0 起；优先用 [`Self::chunk_range`]）。
    pub fn analyze_limit(&self, chunk_count: usize) -> usize {
        self.chunk_range(chunk_count).end.max(1).min(chunk_count.max(1))
    }
}

/// 流式收集 LLM 输出；转发增量到 progress，支持 Esc 取消。
pub async fn stream_collect(
    provider: &dyn LlmProvider,
    llm: StageLlm,
    system: &str,
    user: &str,
    progress: &Option<mpsc::UnboundedSender<ExtractProgress>>,
    cancel: Option<&Arc<AtomicBool>>,
    stage_label: &str,
) -> Result<String, EvolutionError> {
    stream_collect_messages(
        provider,
        llm,
        vec![
            ChatMessage::system(system.to_string()),
            ChatMessage::user(user.to_string()),
        ],
        progress,
        cancel,
        stage_label,
    )
    .await
}

/// 多 message 流式收集（`/gc all`：system + 正文 user + 任务 user）。
pub async fn stream_collect_messages(
    provider: &dyn LlmProvider,
    llm: StageLlm,
    messages: Vec<ChatMessage>,
    progress: &Option<mpsc::UnboundedSender<ExtractProgress>>,
    cancel: Option<&Arc<AtomicBool>>,
    stage_label: &str,
) -> Result<String, EvolutionError> {
    if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
        return Err(EvolutionError::Message("已取消提取".into()));
    }

    let request = LlmRequest {
        messages,
        model: llm.model,
        stream: true,
        tools: None,
        temperature: llm.temperature,
        extra_body: llm.extra_body,
    };
    let mut stream = provider
        .stream(&request)
        .await
        .map_err(|e| EvolutionError::Message(e.to_string()))?;

    let mut acc = String::new();
    let mut saw_content = false;
    let mut last_thinking = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    emit_progress(
        progress,
        ExtractProgress::Thinking {
            stage: stage_label.to_string(),
        },
    );
    while let Some(item) = stream.next().await {
        if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err(EvolutionError::Message("已取消提取".into()));
        }
        match item.map_err(|e| EvolutionError::Message(e.to_string()))? {
            LlmStreamEvent::ContentDelta { text } => {
                if !text.is_empty() {
                    saw_content = true;
                    acc.push_str(&text);
                    emit_progress(
                        progress,
                        ExtractProgress::LlmDelta {
                            stage: stage_label.to_string(),
                            text,
                        },
                    );
                }
            }
            LlmStreamEvent::ReasoningDelta { text } => {
                if !text.is_empty() {
                    emit_progress(
                        progress,
                        ExtractProgress::ReasoningDelta {
                            stage: stage_label.to_string(),
                            text,
                        },
                    );
                } else if !saw_content
                    && last_thinking.elapsed() >= std::time::Duration::from_millis(300)
                {
                    last_thinking = std::time::Instant::now();
                    emit_progress(
                        progress,
                        ExtractProgress::Thinking {
                            stage: stage_label.to_string(),
                        },
                    );
                }
            }
            LlmStreamEvent::ToolCallDelta { .. } => {}
            LlmStreamEvent::Finished { .. } => break,
        }
    }
    Ok(acc)
}

/// 流式收集 LLM 输出并解析为 JSON 对象；解析或校验失败时重试（最多 3 次），
/// 全部失败返回 `Ok(None)`。取消逻辑沿用 [`stream_collect`]（置位后直接返回 Err，不再重试）。
pub(crate) async fn stream_json_object_with_retry(
    provider: &dyn LlmProvider,
    llm: StageLlm,
    system: &str,
    user: &str,
    progress: &Option<mpsc::UnboundedSender<ExtractProgress>>,
    cancel: Option<&Arc<AtomicBool>>,
    stage_label: &str,
    validate: Option<&(dyn Fn(&Value) -> bool + Sync)>,
) -> Result<Option<Value>, EvolutionError> {
    stream_json_object_with_retry_messages(
        provider,
        llm,
        vec![
            ChatMessage::system(system.to_string()),
            ChatMessage::user(user.to_string()),
        ],
        progress,
        cancel,
        stage_label,
        validate,
    )
    .await
}

/// 多 message 版 JSON 重试（`/gc all` 前缀缓存布局）。
pub(crate) async fn stream_json_object_with_retry_messages(
    provider: &dyn LlmProvider,
    llm: StageLlm,
    messages: Vec<ChatMessage>,
    progress: &Option<mpsc::UnboundedSender<ExtractProgress>>,
    cancel: Option<&Arc<AtomicBool>>,
    stage_label: &str,
    validate: Option<&(dyn Fn(&Value) -> bool + Sync)>,
) -> Result<Option<Value>, EvolutionError> {
    const MAX_ATTEMPTS: usize = 3;
    for attempt in 1..=MAX_ATTEMPTS {
        if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err(EvolutionError::Message("已取消提取".into()));
        }
        let raw = stream_collect_messages(
            provider,
            llm.clone(),
            messages.clone(),
            progress,
            cancel,
            stage_label,
        )
        .await?;
        let value = extract_json_object(&raw).and_then(|js| serde_json::from_str::<Value>(&js).ok());
        let passed = match (&value, validate) {
            (Some(v), Some(check)) => check(v),
            (Some(_), None) => true,
            (None, _) => false,
        };
        if passed {
            return Ok(value);
        }
        emit_progress(
            progress,
            ExtractProgress::Stage {
                label: format!("{stage_label}解析失败，重试 {attempt}/3"),
            },
        );
    }
    Ok(None)
}

pub fn emit_progress(tx: &Option<mpsc::UnboundedSender<ExtractProgress>>, msg: ExtractProgress) {
    if let Some(tx) = tx {
        let _ = tx.send(msg);
    }
}

/// 技法进化策略。
#[async_trait]
pub trait EvolutionStrategy: Send + Sync {
    fn name(&self) -> &str;

    async fn run(&self, input: EvolutionInput) -> Result<PendingCraftUpdate, EvolutionError>;
}

pub struct NoopEvolution;

#[async_trait]
impl EvolutionStrategy for NoopEvolution {
    fn name(&self) -> &str {
        "noop"
    }

    async fn run(&self, _input: EvolutionInput) -> Result<PendingCraftUpdate, EvolutionError> {
        Ok(PendingCraftUpdate::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;
    use xujing_llm::{LlmCompleteResult, LlmError, LlmStream};

    /// 极简 provider：流式输出固定文本（用于可控地构造合法/非法 JSON）。
    struct FixedProvider {
        text: String,
    }

    #[async_trait]
    impl LlmProvider for FixedProvider {
        fn name(&self) -> &str {
            "fixed"
        }

        async fn complete(&self, _request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
            Ok(LlmCompleteResult {
                content: self.text.clone(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            })
        }

        async fn stream(&self, _request: &LlmRequest) -> Result<LlmStream, LlmError> {
            let events = vec![
                Ok(LlmStreamEvent::ContentDelta {
                    text: self.text.clone(),
                }),
                Ok(LlmStreamEvent::Finished {
                    finish_reason: Some("stop".into()),
                }),
            ];
            Ok(Box::pin(stream::iter(events)))
        }
    }

    #[tokio::test]
    async fn retry_helper_non_json_retries_then_none() {
        let provider = FixedProvider {
            text: "这不是 JSON 文本".into(),
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let out = stream_json_object_with_retry(
            &provider,
            StageLlm::model_only("stub"),
            "system",
            "user",
            &Some(tx),
            None,
            "分析 1/2",
            None,
        )
        .await
        .expect("retry helper should not error");
        assert!(out.is_none());
        let mut retries = 0;
        while let Ok(msg) = rx.try_recv() {
            if let ExtractProgress::Stage { label } = msg {
                if label.contains("解析失败，重试") {
                    retries += 1;
                }
            }
        }
        assert_eq!(retries, 3, "应重试 3 次并各发一次失败进度");
    }

    #[tokio::test]
    async fn retry_helper_valid_json_returns_value() {
        let provider = FixedProvider {
            text: r#"{"characters":[{"name":"甲"}]}"#.into(),
        };
        let out = stream_json_object_with_retry(
            &provider,
            StageLlm::model_only("stub"),
            "system",
            "user",
            &None,
            None,
            "分析",
            None,
        )
        .await
        .expect("retry helper should not error");
        let v = out.expect("合法 JSON 应一次成功");
        assert_eq!(v["characters"][0]["name"].as_str(), Some("甲"));
    }

    #[tokio::test]
    async fn retry_helper_validate_reject_retries_then_none() {
        let provider = FixedProvider {
            text: r#"{"characters":[]}"#.into(),
        };
        let out = stream_json_object_with_retry(
            &provider,
            StageLlm::model_only("stub"),
            "system",
            "user",
            &None,
            None,
            "分析",
            Some(&|v: &Value| {
                v.get("characters")
                    .and_then(|c| c.as_array())
                    .map(|a| !a.is_empty())
                    .unwrap_or(false)
            }),
        )
        .await
        .expect("retry helper should not error");
        assert!(out.is_none(), "校验拒绝应重试后返回 None");
    }

    #[tokio::test]
    async fn retry_helper_cancelled_returns_err() {
        let provider = FixedProvider {
            text: r#"{"characters":[]}"#.into(),
        };
        let cancel = Arc::new(AtomicBool::new(true));
        let err = stream_json_object_with_retry(
            &provider,
            StageLlm::model_only("stub"),
            "system",
            "user",
            &None,
            Some(&cancel),
            "分析",
            None,
        )
        .await
        .expect_err("取消置位应直接返回 Err");
        assert!(err.to_string().contains("取消"));
    }

    #[test]
    fn reasoning_delta_progress_carries_text() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        emit_progress(
            &Some(tx),
            ExtractProgress::ReasoningDelta {
                stage: "分析 1/2".into(),
                text: "先看结构".into(),
            },
        );
        match rx.try_recv().unwrap() {
            ExtractProgress::ReasoningDelta { stage, text } => {
                assert_eq!(stage, "分析 1/2");
                assert_eq!(text, "先看结构");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
