//! LLM Provider trait + Registry + Stub / OpenAI-compatible。

pub mod compare;
pub mod openai_compatible;
pub mod provider_build;
pub mod registry;
pub mod stub;
pub mod types;

pub use compare::{
    fallback_audit_system, fallback_generate_system, parse_batch_audit, parse_compare_score,
    run_compare, BatchAuditCandidate, BatchAuditResult, CandidateSnapshot, CompareAuditor,
    CompareCandidateEngine, CompareError, CompareEvent, CompareGenerateCtx, CompareGenerator,
    CompareInput, CompareScore, MAX_GENERATORS, MIN_GENERATORS,
};
pub use openai_compatible::{build_chat_body, is_benign_stream_eof_msg, OpenAiCompatibleProvider};
pub use provider_build::{build_llm_provider, ProviderBuildError};
pub use registry::LlmProviderRegistry;
pub use stub::StubProvider;
pub use types::{
    ChatMessage, LlmCompleteResult, LlmError, LlmRequest, LlmStreamEvent, Role, ToolCall,
    ToolCallAssembler, ToolCallFunction, ToolFunctionSpec, ToolSpec,
};

use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

pub type LlmStream = Pin<Box<dyn Stream<Item = Result<LlmStreamEvent, LlmError>> + Send>>;

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &str;

    /// 非流式完成；可含 tool_calls（当 request.tools 非空时）。
    async fn complete(&self, request: &LlmRequest) -> Result<LlmCompleteResult, LlmError>;

    async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError>;
}
