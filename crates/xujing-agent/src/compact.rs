//! Compact：压缩较早 transcript 回合。

use async_trait::async_trait;
use std::sync::Arc;
use xujing_core::{TranscriptEvent, TranscriptKind};
use xujing_llm::{ChatMessage, LlmProvider, LlmRequest};

#[async_trait]
pub trait Compactor: Send + Sync {
    async fn compact(
        &self,
        events: &[TranscriptEvent],
        keep_recent_turns: u32,
        model: &str,
    ) -> Result<Vec<TranscriptEvent>, String>;
}

pub struct LlmCompactor {
    provider: Arc<dyn LlmProvider>,
}

impl LlmCompactor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        Self { provider }
    }
}

#[async_trait]
impl Compactor for LlmCompactor {
    async fn compact(
        &self,
        events: &[TranscriptEvent],
        keep_recent_turns: u32,
        model: &str,
    ) -> Result<Vec<TranscriptEvent>, String> {
        if events.is_empty() {
            return Ok(vec![]);
        }
        let max_turn = events.iter().map(|e| e.turn).max().unwrap_or(0);
        let cutoff = max_turn.saturating_sub(keep_recent_turns);

        let old: Vec<_> = events
            .iter()
            .filter(|e| e.turn <= cutoff)
            .cloned()
            .collect();
        let recent: Vec<_> = events.iter().filter(|e| e.turn > cutoff).cloned().collect();

        if old.is_empty() {
            return Ok(events.to_vec());
        }

        let blob = old
            .iter()
            .map(|e| format!("[turn {}][{:?}] {}", e.turn, e.kind, e.text))
            .collect::<Vec<_>>()
            .join("\n");

        let request = LlmRequest {
            messages: vec![
                ChatMessage::system(
                    "你是会话压缩器。用中文简洁摘要下列较早回合，保留关键剧情与状态线索。"
                        .to_string(),
                ),
                ChatMessage::user(blob),
            ],
            model: model.to_string(),
            stream: false,
            tools: None,
            temperature: None,
            extra_body: None,
        };
        let summary = self
            .provider
            .complete(&request)
            .await
            .map_err(|e| e.to_string())?
            .content;

        let mut out = Vec::new();
        out.push(TranscriptEvent::new(
            cutoff.max(1),
            TranscriptKind::CompactMarker,
            format!("【已 compact】{summary}"),
        ));
        // 保留旧回合中最后的 snapshot 绑定
        if let Some(snap) = old.iter().rev().find_map(|e| e.snapshot_id.clone()) {
            if let Some(last) = out.last_mut() {
                last.snapshot_id = Some(snap);
            }
        }
        out.extend(recent);
        Ok(out)
    }
}

/// 粗估 transcript tokens（chars/4）。
pub fn estimate_transcript_tokens(events: &[TranscriptEvent]) -> usize {
    let n: usize = events.iter().map(|e| e.text.chars().count()).sum();
    n.div_ceil(4).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_llm::StubProvider;

    #[tokio::test]
    async fn compact_shrinks_events() {
        let c = LlmCompactor::new(Arc::new(StubProvider::new()));
        let mut events = Vec::new();
        for t in 1..=8 {
            events.push(TranscriptEvent::new(
                t,
                TranscriptKind::User,
                format!("用户{t}"),
            ));
            events.push(TranscriptEvent::new(
                t,
                TranscriptKind::AssistantNarrative,
                format!("叙事{t}"),
            ));
        }
        let out = c.compact(&events, 4, "stub").await.unwrap();
        assert!(out.len() < events.len());
        assert!(out
            .iter()
            .any(|e| matches!(e.kind, TranscriptKind::CompactMarker)));
    }
}
