//! 文风提取断点：阶段、落盘与回退。

use crate::EvolutionError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 提取流水线阶段（可 resume / back）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractStage {
    Analyzing,
    Merged,
    Audit,
    Confirm,
    Done,
}

impl ExtractStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Analyzing => "analyzing",
            Self::Merged => "merged",
            Self::Audit => "audit",
            Self::Confirm => "confirm",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "analyzing" => Some(Self::Analyzing),
            "merged" => Some(Self::Merged),
            "audit" => Some(Self::Audit),
            "confirm" => Some(Self::Confirm),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractCheckpoint {
    pub stage: ExtractStage,
    #[serde(default)]
    pub next_chunk_index: usize,
    #[serde(default)]
    pub round: u32,
    pub source_path: String,
    /// writing_style | outline_* | paragraph_effect | …
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub updated_at: u64,
}

impl ExtractCheckpoint {
    pub fn new(stage: ExtractStage, source_path: impl Into<String>) -> Self {
        Self {
            stage,
            next_chunk_index: 0,
            round: 0,
            source_path: source_path.into(),
            kind: String::new(),
            updated_at: now_secs(),
        }
    }

    pub fn with_kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = kind.into();
        self
    }
}

#[derive(Debug, Clone)]
pub struct ExtractRunInfo {
    pub id: String,
    pub path: PathBuf,
    pub stage: ExtractStage,
    pub source_path: String,
    pub updated_at: u64,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_json(path: &Path, value: &Value) -> Result<(), EvolutionError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| EvolutionError::Message(format!("创建目录失败：{e}")))?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| EvolutionError::Message(format!("JSON 序列化失败：{e}")))?;
    std::fs::write(path, text)
        .map_err(|e| EvolutionError::Message(format!("写入 {} 失败：{e}", path.display())))
}

pub fn runs_root(project_root: &Path) -> PathBuf {
    project_root.join(".xujing").join("extractor_runs")
}

pub fn write_checkpoint(run_dir: &Path, cp: &ExtractCheckpoint) -> Result<(), EvolutionError> {
    let mut cp = cp.clone();
    cp.updated_at = now_secs();
    let v = serde_json::to_value(&cp)
        .map_err(|e| EvolutionError::Message(e.to_string()))?;
    write_json(&run_dir.join("checkpoint.json"), &v)
}

pub fn load_checkpoint(run_dir: &Path) -> Result<Option<ExtractCheckpoint>, EvolutionError> {
    let p = run_dir.join("checkpoint.json");
    if !p.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&p)
        .map_err(|e| EvolutionError::Message(format!("读 checkpoint 失败：{e}")))?;
    let cp: ExtractCheckpoint = serde_json::from_str(&text)
        .map_err(|e| EvolutionError::Message(format!("解析 checkpoint 失败：{e}")))?;
    Ok(Some(cp))
}

pub fn write_sample_chapter(
    run_dir: &Path,
    title: &str,
    text: &str,
) -> Result<(), EvolutionError> {
    write_json(
        &run_dir.join("sample_chapter.json"),
        &serde_json::json!({ "title": title, "text": text }),
    )
}

pub fn load_sample_chapter(run_dir: &Path) -> Result<(String, String), EvolutionError> {
    let p = run_dir.join("sample_chapter.json");
    let text = std::fs::read_to_string(&p)
        .map_err(|e| EvolutionError::Message(format!("读 sample_chapter 失败：{e}")))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| EvolutionError::Message(format!("解析 sample_chapter 失败：{e}")))?;
    Ok((
        v.get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("抽样章")
            .to_string(),
        v.get("text")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    ))
}

pub fn mark_stage(run_dir: &Path, stage: ExtractStage) -> Result<(), EvolutionError> {
    let mut cp = load_checkpoint(run_dir)?.unwrap_or_else(|| ExtractCheckpoint::new(stage, String::new()));
    cp.stage = stage;
    write_checkpoint(run_dir, &cp)
}

/// 删除 `stage` 及之后产物，准备从该阶段重跑。
pub fn invalidate_from(run_dir: &Path, stage: ExtractStage) -> Result<(), EvolutionError> {
    let prev = load_checkpoint(run_dir)?;
    let source = prev
        .as_ref()
        .map(|c| c.source_path.clone())
        .or_else(|| {
            std::fs::read_to_string(run_dir.join("chunks_meta.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| {
                    v.get("source")
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string())
                })
        })
        .unwrap_or_default();
    let next_chunk = prev.as_ref().map(|c| c.next_chunk_index).unwrap_or(0);
    let round = prev.as_ref().map(|c| c.round).unwrap_or(0);

    let remove = |rel: &str| {
        let p = run_dir.join(rel);
        if p.is_file() {
            let _ = std::fs::remove_file(&p);
        } else if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        }
    };

    match stage {
        ExtractStage::Analyzing => {
            remove("partial");
            let _ = std::fs::create_dir_all(run_dir.join("partial"));
            remove("merge_raw.json");
            remove("style_profile.json");
            remove("pending_crafts.json");
            remove("ui_pending.json");
            remove("sample_chapter.json");
            remove("audit");
            let _ = std::fs::create_dir_all(run_dir.join("audit"));
        }
        ExtractStage::Merged => {
            remove("merge_raw.json");
            remove("style_profile.json");
            remove("pending_crafts.json");
            remove("ui_pending.json");
            remove("sample_chapter.json");
            remove("audit");
            let _ = std::fs::create_dir_all(run_dir.join("audit"));
        }
        ExtractStage::Audit => {
            remove("pending_crafts.json");
            remove("ui_pending.json");
            remove("audit");
            let _ = std::fs::create_dir_all(run_dir.join("audit"));
        }
        ExtractStage::Confirm | ExtractStage::Done => {}
    }

    let mut cp = ExtractCheckpoint::new(stage, source);
    cp.next_chunk_index = if stage == ExtractStage::Analyzing {
        0
    } else {
        next_chunk
    };
    cp.round = round;
    write_checkpoint(run_dir, &cp)
}

pub fn infer_stage(run_dir: &Path) -> ExtractStage {
    if let Ok(Some(cp)) = load_checkpoint(run_dir) {
        return cp.stage;
    }
    if run_dir.join("ui_pending.json").is_file() {
        return ExtractStage::Audit;
    }
    if run_dir.join("ui_pending_global.json").is_file()
        || run_dir.join("paragraph_effect_pending.json").is_file()
    {
        return ExtractStage::Confirm;
    }
    if run_dir.join("style_profile.json").is_file() {
        return ExtractStage::Merged;
    }
    ExtractStage::Analyzing
}

pub fn list_extractor_runs(project_root: &Path) -> Result<Vec<ExtractRunInfo>, EvolutionError> {
    let root = runs_root(project_root);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let entries = std::fs::read_dir(&root).map_err(|e| {
        EvolutionError::Message(format!("无法读取 {}：{e}", root.display()))
    })?;
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let id = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let mut stage = infer_stage(&p);
        // 旧八域 `all_` 完成账的 generic checkpoint 仍是 Done，但缺 plot_loop 槽。
        // 列表/无参 resume 必须以补槽后的父账为准，否则会漏掉补跑。
        if id.starts_with("all_") {
            if let Some(cp) = crate::load_all_checkpoint(&p) {
                if !crate::all_checkpoint_is_complete(&cp) && stage == ExtractStage::Done {
                    stage = ExtractStage::Analyzing;
                }
            }
        }
        let checkpoint = load_checkpoint(&p)?;
        let source_path = checkpoint
            .as_ref()
            .map(|c| c.source_path.clone())
            .or_else(|| {
                std::fs::read_to_string(p.join("chunks_meta.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                    .and_then(|v| {
                        v.get("source")
                            .and_then(|s| s.as_str())
                            .map(|s| s.to_string())
                    })
            })
            .unwrap_or_default();
        // 更新时刻优先取 checkpoint（每次写入都会刷新）；无则回退目录 mtime。
        let updated_at = checkpoint
            .as_ref()
            .and_then(|c| (c.updated_at > 0).then_some(c.updated_at))
            .or_else(|| {
                ent.metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
            })
            .unwrap_or(0);
        out.push(ExtractRunInfo {
            id,
            path: p,
            stage,
            source_path,
            updated_at,
        });
    }
    out.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(out)
}

pub fn resolve_run_dir(project_root: &Path, run_id: &str) -> Result<PathBuf, EvolutionError> {
    let run_id = run_id.trim();
    let root = runs_root(project_root);
    if run_id.is_empty() {
        return latest_incomplete_run(project_root)?.ok_or_else(|| {
            EvolutionError::Message("没有可续跑的提取记录（均为 done 或为空）".into())
        });
    }
    let exact = root.join(run_id);
    if exact.is_dir() {
        return Ok(exact);
    }
    let runs = list_extractor_runs(project_root)?;
    let matches: Vec<_> = runs
        .into_iter()
        .filter(|r| r.id.starts_with(run_id))
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.path.clone()),
        [] => Err(EvolutionError::Message(format!(
            "未找到 run：{run_id}。用 /extract runs 查看。"
        ))),
        _ => Err(EvolutionError::Message(format!(
            "run 前缀歧义，请写更长：{}",
            matches
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

pub fn latest_incomplete_run(project_root: &Path) -> Result<Option<PathBuf>, EvolutionError> {
    let runs = list_extractor_runs(project_root)?;
    Ok(runs
        .into_iter()
        .find(|r| r.stage != ExtractStage::Done)
        .map(|r| r.path))
}

/// 在满足过滤条件的 run 中取最新未完成的一个（列表已按时间降序）。
pub fn latest_incomplete_run_where(
    project_root: &Path,
    keep: impl Fn(&ExtractRunInfo) -> bool,
) -> Result<Option<PathBuf>, EvolutionError> {
    let runs = list_extractor_runs(project_root)?;
    Ok(runs
        .into_iter()
        .filter(keep)
        .find(|r| r.stage != ExtractStage::Done)
        .map(|r| r.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn stage_roundtrip() {
        assert_eq!(ExtractStage::parse("audit"), Some(ExtractStage::Audit));
        assert_eq!(ExtractStage::Merged.as_str(), "merged");
    }

    #[test]
    fn invalidate_analyzing_clears_partials() {
        let dir = tempdir().unwrap();
        let run = dir.path().join("run1");
        std::fs::create_dir_all(run.join("partial")).unwrap();
        std::fs::write(run.join("partial").join("writing_style_000.json"), "{}").unwrap();
        std::fs::write(run.join("style_profile.json"), "{}").unwrap();
        write_checkpoint(
            &run,
            &ExtractCheckpoint::new(ExtractStage::Merged, "a.txt"),
        )
        .unwrap();
        invalidate_from(&run, ExtractStage::Analyzing).unwrap();
        assert!(!run.join("style_profile.json").is_file());
        assert!(!run.join("partial").join("writing_style_000.json").is_file());
        let cp = load_checkpoint(&run).unwrap().unwrap();
        assert_eq!(cp.stage, ExtractStage::Analyzing);
        assert_eq!(cp.source_path, "a.txt");
    }

    #[test]
    fn list_runs_sorts_by_updated_at_and_filters_by_domain() {
        let dir = tempdir().unwrap();
        let root = runs_root(dir.path());
        let global_old = root.join("pe_old");
        let global_new = root.join("pe_new");
        let project_old = root.join("writing_style_old");
        for p in [&global_old, &global_new, &project_old] {
            std::fs::create_dir_all(p).unwrap();
        }

        let mut cp = ExtractCheckpoint::new(ExtractStage::Merged, "a.txt");
        cp.updated_at = 100;
        write_json(
            &global_old.join("checkpoint.json"),
            &serde_json::to_value(&cp).unwrap(),
        )
        .unwrap();

        let mut cp = ExtractCheckpoint::new(ExtractStage::Merged, "a.txt");
        cp.updated_at = 300;
        write_json(
            &global_new.join("checkpoint.json"),
            &serde_json::to_value(&cp).unwrap(),
        )
        .unwrap();

        let mut cp = ExtractCheckpoint::new(ExtractStage::Merged, "b.txt");
        cp.updated_at = 200;
        write_json(
            &project_old.join("checkpoint.json"),
            &serde_json::to_value(&cp).unwrap(),
        )
        .unwrap();

        let runs = list_extractor_runs(dir.path()).unwrap();
        let ids: Vec<_> = runs.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["pe_new", "writing_style_old", "pe_old"]);

        let is_global = |r: &ExtractRunInfo| {
            r.id.starts_with("pe_") || r.id.starts_with("co_") || r.id.starts_with("wv_")
        };
        // 全局域只选全局 run：即便项目 run 更新时间更近，也不串域。
        let global_latest = latest_incomplete_run_where(dir.path(), is_global)
            .unwrap()
            .unwrap();
        assert!(global_latest.ends_with("pe_new"));

        // 项目域只选项目 run。
        let project_latest = latest_incomplete_run_where(dir.path(), |r| !is_global(r))
            .unwrap()
            .unwrap();
        assert!(project_latest.ends_with("writing_style_old"));
    }
}
