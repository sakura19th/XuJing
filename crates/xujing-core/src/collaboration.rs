//! 多人协作预留（noop stub）。

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;

/// 协作中枢预留接口；M5 仅 noop。
#[async_trait]
pub trait CollaborationHub: Send + Sync {
    fn name(&self) -> &str;
    async fn status(&self) -> String;
}

pub struct NoopCollaborationHub;

#[async_trait]
impl CollaborationHub for NoopCollaborationHub {
    fn name(&self) -> &str {
        "noop"
    }

    async fn status(&self) -> String {
        "collaboration reserved — 多人协作未实现".into()
    }
}

#[derive(Default)]
pub struct CollaborationRegistry {
    items: HashMap<String, Arc<dyn CollaborationHub>>,
}

impl CollaborationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, hub: Arc<dyn CollaborationHub>) {
        self.items.insert(hub.name().to_string(), hub);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn CollaborationHub>> {
        self.items.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn noop_hub() {
        let mut r = CollaborationRegistry::new();
        r.register(Arc::new(NoopCollaborationHub));
        let h = r.get("noop").unwrap();
        assert!(h.status().await.contains("reserved"));
    }
}
