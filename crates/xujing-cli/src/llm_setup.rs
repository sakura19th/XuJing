//! 按 LlmProfile 构建 LlmProvider。

use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use xujing_agent::AgentConfig;
use xujing_core::{LlmProfile, LlmSection};
use xujing_llm::{build_llm_provider as build_llm_provider_inner, LlmProvider};

/// 返回 (provider 类型名, Arc provider)。`http_proxy` 空则直连。
pub fn build_llm_provider(
    profile: &LlmProfile,
    http_proxy: &str,
) -> Result<(String, Arc<dyn LlmProvider>)> {
    build_llm_provider_inner(profile, http_proxy).map_err(|e| anyhow::anyhow!("{e}"))
}

/// 将 profile 采样参数写入 AgentConfig。
pub fn apply_profile_to_agent(cfg: &mut AgentConfig, profile: &LlmProfile, provider_name: &str) {
    cfg.model = profile.model.clone();
    cfg.provider = provider_name.to_string();
    cfg.temperature = profile.temperature;
    cfg.extra_body = profile.extra_body_json();
}

/// 按用途解析 profile，构建/缓存 provider，并写回 AgentConfig。
pub fn resolve_agent_llm(
    llm: &LlmSection,
    purpose: &str,
    cfg: &mut AgentConfig,
    cache: &mut HashMap<String, Arc<dyn LlmProvider>>,
) -> Result<(String, Arc<dyn LlmProvider>)> {
    let profile_name = llm.resolve_profile_name(purpose).to_string();
    let profile = llm.resolve_profile(purpose)?.clone();
    // 缓存键含代理，避免改代理后仍用旧 Client
    let cache_key = format!("{profile_name}\0{}", llm.http_proxy.trim());
    let (pname, provider) = if let Some(p) = cache.get(&cache_key) {
        (profile.provider.clone(), p.clone())
    } else {
        let built = build_llm_provider(&profile, &llm.http_proxy)?;
        cache.insert(cache_key, built.1.clone());
        built
    };
    apply_profile_to_agent(cfg, &profile, &pname);
    Ok((pname, provider))
}

pub fn shared_handle_for(
    llm: &LlmSection,
    purpose: &str,
    cache: &mut HashMap<String, Arc<dyn LlmProvider>>,
) -> Result<xujing_agent::SharedLlmHandle> {
    let profile = llm.resolve_profile(purpose)?.clone();
    let name = llm.resolve_profile_name(purpose).to_string();
    let cache_key = format!("{name}\0{}", llm.http_proxy.trim());
    let provider = if let Some(p) = cache.get(&cache_key) {
        p.clone()
    } else {
        let (_, p) = build_llm_provider(&profile, &llm.http_proxy)?;
        cache.insert(cache_key, p.clone());
        p
    };
    Ok(xujing_agent::SharedLlmHandle::with_sampling(
        provider,
        profile.model.clone(),
        profile.temperature,
        profile.extra_body_json(),
    ))
}
