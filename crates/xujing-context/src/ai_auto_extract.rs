//! 预留：AI 自动提取组装（未实现）。

use crate::{AssembleRequest, AssembledContext, ContextAssembler, ContextError};
use async_trait::async_trait;

/// 注册名 `ai_auto_extract`；assemble 返回明确未实现错误。
pub struct AiAutoExtractAssembler;

#[async_trait]
impl ContextAssembler for AiAutoExtractAssembler {
    fn name(&self) -> &str {
        "ai_auto_extract"
    }

    async fn assemble(&self, _req: AssembleRequest) -> Result<AssembledContext, ContextError> {
        Err(ContextError::Message(
            "ai_auto_extract 未实现（M5 仅预留接口）；请使用 sql_template".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stub_errors() {
        let a = AiAutoExtractAssembler;
        assert_eq!(a.name(), "ai_auto_extract");
        let err = a
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: "p".into(),
                window_tokens: 1000,
                budget_ratio: 0.5,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "narrative".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap_err();
        assert!(err.to_string().contains("未实现"));
    }
}
