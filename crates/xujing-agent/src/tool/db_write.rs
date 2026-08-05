//! db_write
use super::*;


/// 写意图摘要：不落库；真正写回由 Writeback / TUI 决策。
pub struct DbWriteTool {
    sandbox: Arc<Mutex<DbSandbox>>,
}

impl DbWriteTool {
    pub fn new(sandbox: Arc<Mutex<DbSandbox>>) -> Self {
        Self { sandbox }
    }
}

#[async_trait]
impl Tool for DbWriteTool {
    fn name(&self) -> &str {
        "db_write"
    }

    fn description(&self) -> &str {
        "请求写世界状态（pending）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "summary": { "type": "string", "description": "写意图自然语言摘要" }
            },
            "required": ["summary"]
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::WriteIntent
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let sandbox = *self
            .sandbox
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        if !sandbox.allows_write() {
            return Err(ToolError::Forbidden(
                "当前沙箱为 read-only，无法写世界状态；请 /mode workspace-write".into(),
            ));
        }
        let s = args
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("更新状态");
        Ok(ToolResult {
            summary: format!("调用了 db_write · {s}（待策略确认后 commit）"),
            data: args,
        })
    }
}
