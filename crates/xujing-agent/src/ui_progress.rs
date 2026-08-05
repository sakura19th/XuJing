//! Agent 回合 UI 进度桥：把嵌套审计 / 工具预览推到与 Extract 相同的 `ExtractProgress` 通道。

use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc;
use xujing_craft::ExtractProgress;

/// 可在回合开始挂载、结束清空的进度发送端。
#[derive(Clone, Default)]
pub struct UiProgressBridge {
    inner: Arc<Mutex<Option<mpsc::UnboundedSender<ExtractProgress>>>>,
}

impl UiProgressBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// 进程内单例：Tool Loop / 嵌套审计与 TUI 共用。
    pub fn global() -> &'static UiProgressBridge {
        static BRIDGE: OnceLock<UiProgressBridge> = OnceLock::new();
        BRIDGE.get_or_init(UiProgressBridge::new)
    }

    /// 挂上本回合进度通道（覆盖旧值）。
    pub fn attach(&self, tx: mpsc::UnboundedSender<ExtractProgress>) {
        if let Ok(mut g) = self.inner.lock() {
            *g = Some(tx);
        }
    }

    /// 回合结束清空，避免泄漏到下一轮。
    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            *g = None;
        }
    }

    pub fn emit(&self, msg: ExtractProgress) {
        if let Ok(g) = self.inner.lock() {
            if let Some(tx) = g.as_ref() {
                let _ = tx.send(msg);
            }
        }
    }

    pub fn stage(&self, label: impl Into<String>) {
        self.emit(ExtractProgress::Stage {
            label: label.into(),
        });
    }

    pub fn thinking(&self, stage: impl Into<String>) {
        self.emit(ExtractProgress::Thinking {
            stage: stage.into(),
        });
    }

    pub fn reasoning(&self, stage: impl Into<String>, text: impl Into<String>) {
        let text = text.into();
        if text.is_empty() {
            self.thinking(stage);
            return;
        }
        self.emit(ExtractProgress::ReasoningDelta {
            stage: stage.into(),
            text,
        });
    }

    pub fn delta(&self, stage: impl Into<String>, text: impl Into<String>) {
        self.emit(ExtractProgress::LlmDelta {
            stage: stage.into(),
            text: text.into(),
        });
    }

    /// 非流式工具：一次写入完整正文（TUI 仍只显示尾 N 行）。
    pub fn dump_body(&self, stage: impl Into<String>, body: impl Into<String>) {
        let stage = stage.into();
        let body = body.into();
        if body.trim().is_empty() {
            self.stage(stage);
            return;
        }
        self.delta(stage, body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_emits_text_delta() {
        let bridge = UiProgressBridge::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        bridge.attach(tx);
        bridge.reasoning("Agent · 生成中", "想一步");
        match rx.try_recv().unwrap() {
            ExtractProgress::ReasoningDelta { stage, text } => {
                assert!(stage.contains("生成"));
                assert_eq!(text, "想一步");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn empty_reasoning_falls_back_to_thinking() {
        let bridge = UiProgressBridge::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        bridge.attach(tx);
        bridge.reasoning("s", "");
        assert!(matches!(
            rx.try_recv().unwrap(),
            ExtractProgress::Thinking { .. }
        ));
    }
}
