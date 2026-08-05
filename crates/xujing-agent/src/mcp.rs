//! MCP 桥接预留（noop）。

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;

#[async_trait]
pub trait McpBridge: Send + Sync {
    fn name(&self) -> &str;
    /// 列出虚拟工具名；noop 返回空。
    async fn list_tools(&self) -> Vec<String>;
}

pub struct NoopMcpBridge;

#[async_trait]
impl McpBridge for NoopMcpBridge {
    fn name(&self) -> &str {
        "noop"
    }

    async fn list_tools(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Default)]
pub struct McpRegistry {
    items: HashMap<String, Arc<dyn McpBridge>>,
}

impl McpRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, bridge: Arc<dyn McpBridge>) {
        self.items.insert(bridge.name().to_string(), bridge);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn McpBridge>> {
        self.items.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn noop_mcp() {
        let mut r = McpRegistry::new();
        r.register(Arc::new(NoopMcpBridge));
        assert!(r.get("noop").unwrap().list_tools().await.is_empty());
    }
}
