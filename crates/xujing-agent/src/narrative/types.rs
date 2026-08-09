//! types
use super::*;


/// 回合阶段：工具调用 → 主输出流式 → 状态提取。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnPhase {
    ToolCalling,
    Streaming,
    Extracting,
}

pub struct NarrativeTurnResult {
    pub narrative: String,
    pub pending: PendingWriteback,
    pub tool_summaries: Vec<ToolCallSummary>,
    pub context_truncated: bool,
    pub context_note: String,
    pub cancelled: bool,
    /// 粗估 token（chars/4），供 usage_logs。
    pub prompt_tokens_est: u32,
    pub completion_tokens_est: u32,
}

/// 单轮采样覆盖（不改 AgentConfig 常驻值；用于 Drive 正文 `drive_prose` 等）。
#[derive(Debug, Clone, Default)]
pub struct TurnSampling {
    pub model: String,
    pub temperature: Option<f64>,
    pub extra_body: Option<serde_json::Value>,
}

pub struct NarrativeAgent {
    pub(super) config: std::sync::Mutex<AgentConfig>,
    pub(super) project_root: std::path::PathBuf,
}

pub(super) fn is_cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel
        .as_ref()
        .map(|c| c.load(Ordering::SeqCst))
        .unwrap_or(false)
}

pub(super) fn cancelled_turn(
    narrative: String,
    tool_summaries: Vec<ToolCallSummary>,
    context_truncated: bool,
    context_note: String,
    prompt_tokens_est: u32,
) -> NarrativeTurnResult {
    let completion_tokens_est = (narrative.chars().count() / 4) as u32;
    let pending = PendingWriteback::new(narrative.clone(), Default::default());
    NarrativeTurnResult {
        narrative,
        pending,
        tool_summaries,
        context_truncated,
        context_note,
        cancelled: true,
        prompt_tokens_est,
        completion_tokens_est,
    }
}
