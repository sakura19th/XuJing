//! 可热切换的 LLM 句柄：审计 tool 嵌套调用需跟上 `/model` 切换。

use std::sync::{Arc, Mutex};
use xujing_llm::LlmProvider;

#[derive(Clone)]
pub struct SharedLlmHandle {
    provider: Arc<Mutex<Arc<dyn LlmProvider>>>,
    model: Arc<Mutex<String>>,
    temperature: Arc<Mutex<Option<f64>>>,
    extra_body: Arc<Mutex<Option<serde_json::Value>>>,
}

impl SharedLlmHandle {
    pub fn new(provider: Arc<dyn LlmProvider>, model: impl Into<String>) -> Self {
        Self::with_sampling(provider, model, None, None)
    }

    pub fn with_sampling(
        provider: Arc<dyn LlmProvider>,
        model: impl Into<String>,
        temperature: Option<f64>,
        extra_body: Option<serde_json::Value>,
    ) -> Self {
        Self {
            provider: Arc::new(Mutex::new(provider)),
            model: Arc::new(Mutex::new(model.into())),
            temperature: Arc::new(Mutex::new(temperature)),
            extra_body: Arc::new(Mutex::new(extra_body)),
        }
    }

    pub fn set(&self, provider: Arc<dyn LlmProvider>, model: impl Into<String>) {
        self.set_with_sampling(provider, model, None, None);
    }

    pub fn set_with_sampling(
        &self,
        provider: Arc<dyn LlmProvider>,
        model: impl Into<String>,
        temperature: Option<f64>,
        extra_body: Option<serde_json::Value>,
    ) {
        if let Ok(mut p) = self.provider.lock() {
            *p = provider;
        }
        if let Ok(mut m) = self.model.lock() {
            *m = model.into();
        }
        if let Ok(mut t) = self.temperature.lock() {
            *t = temperature;
        }
        if let Ok(mut e) = self.extra_body.lock() {
            *e = extra_body;
        }
    }

    pub fn provider(&self) -> Result<Arc<dyn LlmProvider>, String> {
        self.provider
            .lock()
            .map(|g| g.clone())
            .map_err(|e| e.to_string())
    }

    pub fn model(&self) -> Result<String, String> {
        self.model
            .lock()
            .map(|g| g.clone())
            .map_err(|e| e.to_string())
    }

    pub fn temperature(&self) -> Result<Option<f64>, String> {
        self.temperature
            .lock()
            .map(|g| *g)
            .map_err(|e| e.to_string())
    }

    pub fn extra_body(&self) -> Result<Option<serde_json::Value>, String> {
        self.extra_body
            .lock()
            .map(|g| g.clone())
            .map_err(|e| e.to_string())
    }
}
