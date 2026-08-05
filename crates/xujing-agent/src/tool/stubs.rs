//! stubs
use super::*;


/// 测试用 stub 查询。
pub struct StubDbQuery;

#[async_trait]
impl Tool for StubDbQuery {
    fn name(&self) -> &str {
        "db_query"
    }

    fn description(&self) -> &str {
        "查询世界状态（stub）"
    }

    fn schema(&self) -> Value {
        empty_object_schema()
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let q = args
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("当前场景");
        Ok(ToolResult {
            summary: format!("调用了 db_query · {q}"),
            data: args,
        })
    }
}

pub struct StubDbWrite;

#[async_trait]
impl Tool for StubDbWrite {
    fn name(&self) -> &str {
        "db_write"
    }

    fn description(&self) -> &str {
        "写世界状态（stub，pending）"
    }

    fn schema(&self) -> Value {
        empty_object_schema()
    }

    fn kind(&self) -> ToolKind {
        ToolKind::WriteIntent
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let s = args
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("更新状态");
        Ok(ToolResult {
            summary: format!("调用了 db_write · {s}"),
            data: args,
        })
    }
}

