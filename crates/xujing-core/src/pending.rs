//! Pending 写回：阶段2提取的状态变更，确认前不 commit。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StateChange {
    /// 开放字符串，避免 Rust 穷举封死实体类型。
    pub entity: String,
    pub action: String,
    pub summary: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct StateChanges {
    #[serde(default)]
    pub changes: Vec<StateChange>,
    /// 解析时丢弃的 entity / 未知字段等提示（确认 UI 与 commit 摘要展示）。
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingWriteback {
    pub narrative: String,
    pub state_changes: StateChanges,
    pub committed: bool,
}

impl PendingWriteback {
    pub fn new(narrative: impl Into<String>, state_changes: StateChanges) -> Self {
        Self {
            narrative: narrative.into(),
            state_changes,
            committed: false,
        }
    }

    pub fn change_summaries(&self) -> Vec<String> {
        self.state_changes
            .changes
            .iter()
            .map(change_preview_line)
            .collect()
    }
}

/// 确认 UI 用自然语言预览：摘要 + 类型/标题 + 正文前若干字与字数（非原始 JSON）。
fn change_preview_line(c: &StateChange) -> String {
    let head = if c.summary.is_empty() {
        format!("{} / {}", c.entity, c.action)
    } else {
        c.summary.clone()
    };
    let entry_type = c
        .payload
        .get("entry_type")
        .or_else(|| c.payload.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let title = c
        .payload
        .get("title")
        .or_else(|| c.payload.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let body = c
        .payload
        .get("content")
        .or_else(|| c.payload.get("description"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let n = body.chars().count();
    if n == 0 {
        return head;
    }
    let preview: String = body.chars().take(80).collect();
    let ellipsis = if n > 80 { "…" } else { "" };
    let tag = match (entry_type.is_empty(), title.is_empty()) {
        (true, true) => String::new(),
        (false, true) => format!(" [{entry_type}]"),
        (true, false) => format!(" [{title}]"),
        (false, false) => format!(" [{entry_type}·{title}]"),
    };
    format!("{head}{tag} · {preview}{ellipsis}（共 {n} 字）")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_starts_uncommitted() {
        let p = PendingWriteback::new("正文", StateChanges::default());
        assert!(!p.committed);
    }

    #[test]
    fn change_summaries_include_body_preview() {
        let p = PendingWriteback::new(
            "对话",
            StateChanges {
                changes: vec![StateChange {
                    entity: "lore_entry".into(),
                    action: "upsert".into(),
                    summary: "魔法守恒".into(),
                    payload: serde_json::json!({
                        "entry_type": "world_rule",
                        "title": "守恒律",
                        "content": "魔力总量守恒，不可凭空创造，破例者反噬。此规则限制刷资源并制造冲突。"
                    }),
                }],
                warnings: Vec::new(),
            },
        );
        let lines = p.change_summaries();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("魔法守恒"));
        assert!(lines[0].contains("world_rule"));
        assert!(lines[0].contains("守恒律"));
        assert!(lines[0].contains("共"));
        assert!(lines[0].contains("字"));
    }
}
