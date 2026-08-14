use xujing_core::{PendingWriteback, StateChanges};

/// 工具调用展示摘要（禁止含代码/SQL）。
#[derive(Debug, Clone)]
pub struct ToolCallSummary {
    pub text: String,
    /// 触发本次调用的工具名（如 `outline_audit`）；供消费方区分审计工具结果与普通叙事/工具输出。
    pub tool: Option<String>,
}

pub trait OutputHandler: Send + Sync {
    fn name(&self) -> &str;

    /// 将阶段2原始文本解析为 pending；失败时保留 raw narrative。
    fn parse_phase2(
        &self,
        narrative: &str,
        phase2_raw: &str,
    ) -> Result<PendingWriteback, String>;
}

/// 首版：阶段2返回 JSON `StateChanges`。
pub struct Phase2JsonHandler;

impl OutputHandler for Phase2JsonHandler {
    fn name(&self) -> &str {
        "phase2_json"
    }

    fn parse_phase2(
        &self,
        narrative: &str,
        phase2_raw: &str,
    ) -> Result<PendingWriteback, String> {
        let trimmed = phase2_raw.trim();
        // 允许模型包一层 markdown code fence
        let json_str = extract_json(trimmed);
        let changes: StateChanges = serde_json::from_str(json_str)
            .map_err(|e| format!("phase2 parse: {e}; raw retained"))?;
        Ok(PendingWriteback::new(narrative, changes))
    }
}

fn extract_json(s: &str) -> &str {
    // 从首个 `{` 开始做括号配对，避免 rfind('}') 把尾部散文中的 `}` 误纳入。
    let start = match s.find('{') {
        Some(i) => i,
        None => return s,
    };
    let bytes = s.as_bytes();
    let mut depth: i32 = 0;
    let mut in_string = false;
    let mut escape = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_string {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return &s[start..=i];
                }
            }
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_phase2_json() {
        let h = Phase2JsonHandler;
        let pending = h
            .parse_phase2(
                "叙事",
                r#"{"changes":[{"entity":"character","action":"move","summary":"艾伦去酒馆","payload":{}}]}"#,
            )
            .unwrap();
        assert_eq!(pending.state_changes.changes.len(), 1);
        assert!(!pending.committed);
    }
}
