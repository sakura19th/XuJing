//! reference_read：项目 `reference/` 参考文档按需阅读（只读）。
//! list 列目录清单；read 按相对路径读单篇全文（UTF-8/GBK，超限截断）。

use super::*;
use std::path::PathBuf;
use xujing_templates::{list_reference_docs, load_reference_doc};

/// reference_read 工具：`project_root` 下 `reference/` 目录。
pub struct ReferenceReadTool {
    project_root: PathBuf,
}

impl ReferenceReadTool {
    pub fn new(project_root: impl Into<PathBuf>) -> Self {
        Self {
            project_root: project_root.into(),
        }
    }

    /// 查询执行；project_root 由调用方提供（invoke 用实例字段，测试可传临时目录）。
    pub(super) fn run_with(
        project_root: &std::path::Path,
        action: &str,
        file: Option<&str>,
    ) -> Result<ToolResult, ToolError> {
        match action {
            "read" => {
                let file = file
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ToolError::Message("read 须提供 file（reference/ 下的文件名）".into())
                    })?;
                let text =
                    load_reference_doc(Some(project_root), file).map_err(ToolError::Message)?;
                let first = text.lines().find(|l| !l.is_empty()).unwrap_or("");
                let summary = if first.chars().count() > 60 {
                    first.chars().take(60).collect::<String>() + "…"
                } else {
                    first.to_string()
                };
                Ok(ToolResult {
                    summary: format!("调用了 reference_read · {summary}"),
                    data: serde_json::json!({
                        "action": "read",
                        "file": file,
                        "text": text,
                    }),
                })
            }
            _ => {
                let docs = list_reference_docs(Some(project_root));
                let names: Vec<&str> = docs.iter().map(|d| d.name.as_str()).take(8).collect();
                Ok(ToolResult {
                    summary: format!(
                        "调用了 reference_read · list · {}/{} 篇：{}",
                        docs.len(),
                        docs.len(),
                        names.join("；")
                    ),
                    data: serde_json::json!({
                        "action": "list",
                        "docs": docs,
                    }),
                })
            }
        }
    }
}

#[async_trait]
impl Tool for ReferenceReadTool {
    fn name(&self) -> &str {
        "reference_read"
    }

    fn description(&self) -> &str {
        "读项目 reference/ 参考文档（世界观/设定/时间线等，文档直接放在该目录下）。action=list 列目录清单（默认）；action=read + file=文件名 读单篇全文并分析。当用户提及或写作需要核对设定时调用。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "read"],
                    "description": "list 列目录清单（默认）；read 读单篇全文"
                },
                "file": {
                    "type": "string",
                    "description": "action=read 时必填：reference/ 下的文件名（如 势力.md）"
                },
                "summary": {
                    "type": "string",
                    "description": "仅 LLM 意图备注，不作为文件名"
                }
            }
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("list")
            .trim()
            .to_string();
        let file = args
            .get("file")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        Self::run_with(&self.project_root, &action, file)
    }
}
