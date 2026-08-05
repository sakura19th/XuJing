use crate::LlmProvider;
use std::collections::HashMap;
use std::sync::Arc;

/// 启动时注册，运行时按名查找。
#[derive(Default)]
pub struct LlmProviderRegistry {
    providers: HashMap<String, Arc<dyn LlmProvider>>,
}

impl LlmProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, provider: Arc<dyn LlmProvider>) {
        self.providers
            .insert(provider.name().to_string(), provider);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn LlmProvider>> {
        self.providers.get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        self.providers.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StubProvider;

    #[test]
    fn register_and_lookup() {
        let mut reg = LlmProviderRegistry::new();
        reg.register(Arc::new(StubProvider::new()));
        assert!(reg.get("stub").is_some());
        assert!(reg.get("missing").is_none());
    }
}
