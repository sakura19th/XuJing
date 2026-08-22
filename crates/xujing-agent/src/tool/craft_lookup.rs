//! craft_lookup
use super::*;

pub struct StubCraftLookup;

#[async_trait]
impl Tool for StubCraftLookup {
    fn name(&self) -> &str {
        "craft_lookup"
    }

    fn description(&self) -> &str {
        "查询叙事技法（stub）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "summary": { "type": "string" }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let s = args
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("技法检索");
        Ok(ToolResult {
            summary: format!("调用了 craft_lookup · {s}"),
            data: args,
        })
    }
}

/// 真实技法查询：自然语言摘要，不暴露 SQL。
pub struct CraftLookupTool {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
}

impl CraftLookupTool {
    pub fn new(conn: Arc<Mutex<Connection>>, project_id: impl Into<String>) -> Self {
        Self {
            conn,
            project_id: project_id.into(),
        }
    }
}

#[async_trait]
impl Tool for CraftLookupTool {
    fn name(&self) -> &str {
        "craft_lookup"
    }

    fn description(&self) -> &str {
        "查询叙事技法库（含自定义 crafts_custom；query 可含 custom/标题关键词）"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "技法关键词（可含 custom / 标题）" },
                "type": { "type": "string", "description": "可选：限定技法 type（如 writing_style、custom）" }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
        let type_filter = args
            .get("type")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let conn = self
            .conn
            .lock()
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let repo = ProjectRepo::new(&conn);
        let found = repo
            .lookup_crafts(&self.project_id, query)
            .map_err(|e| ToolError::Message(e.to_string()))?;
        let found: Vec<_> = if let Some(ref t) = type_filter {
            found
                .into_iter()
                .filter(|c| c.craft_type.to_ascii_lowercase() == *t)
                .collect()
        } else {
            found
        };
        if found.is_empty() {
            return Ok(ToolResult {
                summary: if query.is_empty() && type_filter.is_none() {
                    "调用了 craft_lookup · 技法库为空".into()
                } else {
                    format!(
                        "调用了 craft_lookup · 未找到匹配「{}」的技法",
                        if query.is_empty() {
                            type_filter.as_deref().unwrap_or("")
                        } else {
                            query
                        }
                    )
                },
                data: serde_json::json!({ "count": 0 }),
            });
        }
        let titles: Vec<_> = found
            .iter()
            .take(8)
            .map(|c| {
                format!(
                    "[{}]{}v{}·{}",
                    c.craft_type, c.title, c.version, c.source_path
                )
            })
            .collect();
        Ok(ToolResult {
            summary: format!(
                "调用了 craft_lookup · 命中 {} 条：{}",
                found.len(),
                titles.join("；")
            ),
            data: serde_json::json!({
                "count": found.len(),
                "titles": titles,
            }),
        })
    }
}
