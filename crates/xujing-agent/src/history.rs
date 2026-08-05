//! 会话 transcript → LLM chat history。

use xujing_core::{TranscriptEvent, TranscriptKind};
use xujing_llm::{ChatMessage, Role};

/// 将 transcript 事件转为多轮 chat messages（不含本轮尚未去重的逻辑）。
///
/// 映射：User → user；AssistantNarrative → assistant；CompactMarker → system（摘要前缀）；
/// Tool / System / SnapshotBound 跳过。
pub fn transcript_to_chat_history(events: &[TranscriptEvent]) -> Vec<ChatMessage> {
    let mut out = Vec::new();
    for e in events {
        match e.kind {
            TranscriptKind::User | TranscriptKind::GoalNudge => {
                if !e.text.trim().is_empty() {
                    out.push(ChatMessage::user(e.text.clone()));
                }
            }
            TranscriptKind::AssistantNarrative => {
                if !e.text.trim().is_empty() {
                    out.push(ChatMessage::assistant(e.text.clone()));
                }
            }
            TranscriptKind::CompactMarker => {
                if !e.text.trim().is_empty() {
                    out.push(ChatMessage::system(format!("[对话摘要]\n{}", e.text)));
                }
            }
            TranscriptKind::ToolSummary
            | TranscriptKind::System
            | TranscriptKind::SnapshotBound => {}
        }
    }
    out
}

/// 若 history 末尾是与 `current_user` 相同的 user 消息，则去掉（避免本轮刚 append 的重复）。
pub fn drop_trailing_current_user(history: &mut Vec<ChatMessage>, current_user: &str) {
    if let Some(last) = history.last() {
        if last.role == Role::User && last.content == current_user {
            history.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_user_assistant_compact_skips_tool() {
        let events = vec![
            TranscriptEvent::new(1, TranscriptKind::User, "你好"),
            TranscriptEvent::new(1, TranscriptKind::AssistantNarrative, "你好呀"),
            TranscriptEvent::new(1, TranscriptKind::ToolSummary, "调用了 db_query"),
            TranscriptEvent::new(1, TranscriptKind::System, "系统提示"),
            TranscriptEvent::new(1, TranscriptKind::CompactMarker, "早先回合摘要"),
            TranscriptEvent::new(2, TranscriptKind::User, "继续"),
            TranscriptEvent::new(2, TranscriptKind::SnapshotBound, "snap"),
        ];
        let hist = transcript_to_chat_history(&events);
        assert_eq!(hist.len(), 4);
        assert_eq!(hist[0].role, Role::User);
        assert_eq!(hist[0].content, "你好");
        assert_eq!(hist[1].role, Role::Assistant);
        assert_eq!(hist[1].content, "你好呀");
        assert_eq!(hist[2].role, Role::System);
        assert!(hist[2].content.contains("[对话摘要]"));
        assert!(hist[2].content.contains("早先回合摘要"));
        assert_eq!(hist[3].role, Role::User);
        assert_eq!(hist[3].content, "继续");
    }

    #[test]
    fn drop_trailing_current_user_works() {
        let mut hist = vec![
            ChatMessage::user("上一轮"),
            ChatMessage::assistant("回复"),
            ChatMessage::user("本轮"),
        ];
        drop_trailing_current_user(&mut hist, "本轮");
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[1].role, Role::Assistant);
        drop_trailing_current_user(&mut hist, "本轮");
        assert_eq!(hist.len(), 2);
    }
}
