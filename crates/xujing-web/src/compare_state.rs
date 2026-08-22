//! 模型对照运行态（进程内）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use xujing_llm::{CandidateSnapshot, CompareEvent};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompareRunStatus {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CompareRunSnapshot {
    pub id: String,
    pub status: CompareRunStatus,
    pub prompt: String,
    pub system: String,
    pub auditor: String,
    pub generators: Vec<String>,
    pub candidates: Vec<CandidateSnapshot>,
    pub ranking: Vec<usize>,
    /// 汇总横评选出的最佳 generator index。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_index: Option<usize>,
    /// 汇总总评理由。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub verdict: String,
    /// 是否正在汇总横评。
    #[serde(default)]
    pub auditing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// 对照模式（body / free / …）；旧快照缺省为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// body/polish 等用到的章号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_no: Option<u32>,
    /// 本轮是否开放只读 tool；旧快照缺省为 false。
    #[serde(default)]
    pub enable_tools: bool,
    /// 创建时间（毫秒 epoch 字符串，与会话一致）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created_at: String,
}

pub struct CompareRunLive {
    pub snapshot: CompareRunSnapshot,
    pub tx: broadcast::Sender<CompareEvent>,
}

#[derive(Clone, Default)]
pub struct CompareStore {
    inner: Arc<Mutex<HashMap<String, CompareRunLive>>>,
}

impl CompareStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, id: String, live: CompareRunLive) {
        self.inner.lock().unwrap().insert(id, live);
    }

    pub fn get_snapshot(&self, id: &str) -> Option<CompareRunSnapshot> {
        self.inner
            .lock()
            .unwrap()
            .get(id)
            .map(|r| r.snapshot.clone())
    }

    pub fn subscribe(
        &self,
        id: &str,
    ) -> Option<(CompareRunSnapshot, broadcast::Receiver<CompareEvent>)> {
        let guard = self.inner.lock().unwrap();
        let live = guard.get(id)?;
        Some((live.snapshot.clone(), live.tx.subscribe()))
    }

    pub fn update<F: FnOnce(&mut CompareRunLive)>(&self, id: &str, f: F) {
        if let Some(live) = self.inner.lock().unwrap().get_mut(id) {
            f(live);
        }
    }
}
