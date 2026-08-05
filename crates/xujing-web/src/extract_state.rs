//! 全局段效 Web 提取 job（进程内 + 可选落盘 pending）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use xujing_db::PendingGlobalEffectsUpdate;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GlobalExtractStatus {
    Running,
    AwaitingConfirm,
    Failed,
    Committed,
    Discarded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalExtractSummary {
    pub effects: usize,
    pub variants: usize,
    pub paragraphs: usize,
    pub chapters_analyzed: usize,
    pub source_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalExtractJob {
    pub id: String,
    pub status: GlobalExtractStatus,
    pub file: String,
    pub chapters: Option<String>,
    pub chunks: Option<String>,
    pub progress: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<GlobalExtractSummary>,
    /// 仅内存持有；落盘用旁路文件。
    #[serde(skip)]
    pub pending: Option<PendingGlobalEffectsUpdate>,
}

#[derive(Clone, Default)]
pub struct GlobalExtractStore {
    inner: Arc<Mutex<HashMap<String, GlobalExtractJob>>>,
    /// 同时只允许一个 running。
    running: Arc<Mutex<Option<String>>>,
}

impl GlobalExtractStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn try_start(&self, id: &str) -> Result<(), String> {
        let mut g = self.running.lock().map_err(|e| e.to_string())?;
        if g.is_some() {
            return Err("已有段效分析在进行，请等待完成或稍后重试".into());
        }
        *g = Some(id.to_string());
        Ok(())
    }

    pub fn clear_running(&self, id: &str) {
        if let Ok(mut g) = self.running.lock() {
            if g.as_deref() == Some(id) {
                *g = None;
            }
        }
    }

    pub fn insert(&self, job: GlobalExtractJob) {
        self.inner.lock().unwrap().insert(job.id.clone(), job);
    }

    pub fn get(&self, id: &str) -> Option<GlobalExtractJob> {
        self.inner.lock().unwrap().get(id).cloned()
    }

    pub fn update<F>(&self, id: &str, f: F)
    where
        F: FnOnce(&mut GlobalExtractJob),
    {
        if let Some(job) = self.inner.lock().unwrap().get_mut(id) {
            f(job);
        }
    }

    pub fn take_pending(&self, id: &str) -> Option<PendingGlobalEffectsUpdate> {
        self.inner
            .lock()
            .unwrap()
            .get_mut(id)
            .and_then(|j| j.pending.take())
    }
}

pub fn jobs_dir(xujing_dir: &Path) -> PathBuf {
    xujing_dir.join("global_extract_jobs")
}

pub fn persist_pending(
    xujing_dir: &Path,
    job_id: &str,
    pending: &PendingGlobalEffectsUpdate,
) -> Result<(), String> {
    let dir = jobs_dir(xujing_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{job_id}.json"));
    let body = serde_json::to_string_pretty(pending).map_err(|e| e.to_string())?;
    fs::write(path, body).map_err(|e| e.to_string())
}

pub fn load_pending(
    xujing_dir: &Path,
    job_id: &str,
) -> Result<Option<PendingGlobalEffectsUpdate>, String> {
    let path = jobs_dir(xujing_dir).join(format!("{job_id}.json"));
    if !path.is_file() {
        return Ok(None);
    }
    let t = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let p: PendingGlobalEffectsUpdate =
        serde_json::from_str(&t).map_err(|e| e.to_string())?;
    Ok(Some(p))
}

pub fn remove_pending_file(xujing_dir: &Path, job_id: &str) {
    let path = jobs_dir(xujing_dir).join(format!("{job_id}.json"));
    let _ = fs::remove_file(path);
}
