//! 按 LlmProfile 构建 LlmProvider（CLI / Web 共用）。

use crate::{LlmProvider, OpenAiCompatibleProvider, StubProvider};
use std::sync::Arc;
use thiserror::Error;
use xujing_core::{resolve_key, LlmProfile};

#[derive(Debug, Error)]
pub enum ProviderBuildError {
    #[error("{0}")]
    Message(String),
}

/// 返回 (provider 类型名, Arc provider)。`http_proxy` 空则直连。
pub fn build_llm_provider(
    profile: &LlmProfile,
    http_proxy: &str,
) -> Result<(String, Arc<dyn LlmProvider>), ProviderBuildError> {
    match profile.provider.as_str() {
        "stub" => Ok(("stub".into(), Arc::new(StubProvider::new()))),
        "openai_compatible" => {
            let Some(key) = resolve_key(profile) else {
                return Err(ProviderBuildError::Message(
                    "provider=openai_compatible 但未找到 API Key。\n\
                     请在 ~/.xujing/llm.toml 对应 [llm.profiles.*] 填写 api_key，\n\
                     或设置环境变量 XUJING_API_KEY / OPENAI_API_KEY"
                        .into(),
                ));
            };
            let proxy = http_proxy.trim();
            let provider = OpenAiCompatibleProvider::new_with_proxy(
                profile.base_url.clone(),
                key,
                if proxy.is_empty() { None } else { Some(proxy) },
            )
            .map_err(ProviderBuildError::Message)?;
            Ok(("openai_compatible".into(), Arc::new(provider)))
        }
        other => Err(ProviderBuildError::Message(format!(
            "未知 provider = \"{other}\"（支持 stub / openai_compatible）"
        ))),
    }
}
