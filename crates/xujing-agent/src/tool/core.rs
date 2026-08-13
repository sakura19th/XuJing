//! core
use super::*;


#[derive(Debug, Error)]
pub enum ToolError {
    #[error("{0}")]
    Message(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
}

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub summary: String,
    pub data: Value,
}

/// 工具类别：为日后审批门预留；一期只读自动执行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    WriteIntent,
    /// 需暂停 Tool Loop、向用户弹出问答卡片（如 request_user_input）。
    Elicit,
    /// 需暂停 Tool Loop、由编排层处理协作委派（spawn/wait/list）。
    Dispatch,
}

/// 工具接口；写操作走审批策略，不直接 COMMIT。
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    /// JSON Schema（parameters 对象）。
    fn schema(&self) -> Value;
    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError>;

    fn to_spec(&self) -> ToolSpec {
        ToolSpec::function(self.name(), self.description(), self.schema())
    }
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// 按 AgentConfig.tools 白名单导出 LLM ToolSpec。
    pub fn specs_for(&self, names: &[String]) -> Vec<ToolSpec> {
        names
            .iter()
            .filter_map(|n| self.tools.get(n).map(|t| t.to_spec()))
            .collect()
    }

    pub fn filtered(&self, names: &[String]) -> Vec<Arc<dyn Tool>> {
        names
            .iter()
            .filter_map(|n| self.tools.get(n).cloned())
            .collect()
    }
}
