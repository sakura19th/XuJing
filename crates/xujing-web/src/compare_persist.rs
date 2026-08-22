//! 模型对照结果快照落盘（项目 `.xujing/compare_runs/`，不写 world.db）。

use crate::compare_state::CompareRunSnapshot;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const PREVIEW_MAX_CHARS: usize = 48;

#[derive(Debug, Clone, Serialize)]
pub struct CompareRunListItem {
    pub id: String,
    pub status: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter_no: Option<u32>,
    pub created_at: String,
    pub created_at_fmt: String,
    pub auditor: String,
    pub generators: Vec<String>,
    pub preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_profile: Option<String>,
}

pub fn compare_runs_dir(xujing_dir: &Path) -> PathBuf {
    xujing_dir.join("compare_runs")
}

fn run_path(xujing_dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !xujing_core::is_safe_path_id(id) {
        return Err("非法对照快照 id：须为 UUID 形态（仅 0-9a-f 与 -）".into());
    }
    Ok(compare_runs_dir(xujing_dir).join(format!("{id}.json")))
}

fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{millis}")
}

fn truncate_preview(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        if i >= PREVIEW_MAX_CHARS {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn status_str(status: &crate::compare_state::CompareRunStatus) -> String {
    match status {
        crate::compare_state::CompareRunStatus::Running => "running".into(),
        crate::compare_state::CompareRunStatus::Done => "done".into(),
        crate::compare_state::CompareRunStatus::Failed => "failed".into(),
    }
}

fn to_list_item(snap: &CompareRunSnapshot) -> CompareRunListItem {
    let best_profile = snap
        .best_index
        .and_then(|i| snap.candidates.get(i))
        .map(|c| c.profile.clone());
    CompareRunListItem {
        id: snap.id.clone(),
        status: status_str(&snap.status),
        mode: snap.mode.clone(),
        chapter_no: snap.chapter_no,
        created_at: snap.created_at.clone(),
        created_at_fmt: xujing_core::format_session_time(&snap.created_at),
        auditor: snap.auditor.clone(),
        generators: snap.generators.clone(),
        preview: truncate_preview(&snap.prompt),
        best_profile,
    }
}

/// 将完成态快照写入磁盘。缺 `created_at` 时补当前时间。
pub fn save_run(xujing_dir: &Path, snap: &CompareRunSnapshot) -> Result<(), String> {
    let dir = compare_runs_dir(xujing_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建对照快照目录失败: {e}"))?;
    let mut to_save = snap.clone();
    if to_save.created_at.is_empty() {
        to_save.created_at = now_millis();
    }
    let path = run_path(xujing_dir, &to_save.id)?;
    let json =
        serde_json::to_string_pretty(&to_save).map_err(|e| format!("序列化对照快照失败: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("写入对照快照失败: {e}"))?;
    Ok(())
}

pub fn load_run(xujing_dir: &Path, id: &str) -> Result<Option<CompareRunSnapshot>, String> {
    let path = run_path(xujing_dir, id)?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("读取对照快照失败: {e}"))?;
    let snap: CompareRunSnapshot =
        serde_json::from_str(&raw).map_err(|e| format!("解析对照快照失败: {e}"))?;
    Ok(Some(snap))
}

/// 按 `created_at` 新→旧列出快照。
pub fn list_runs(xujing_dir: &Path) -> Result<Vec<CompareRunListItem>, String> {
    let dir = compare_runs_dir(xujing_dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let entries = fs::read_dir(&dir).map_err(|e| format!("列出对照快照失败: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取对照快照目录项失败: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let snap: CompareRunSnapshot = match serde_json::from_str(&raw) {
            Ok(s) => s,
            Err(_) => continue,
        };
        items.push(to_list_item(&snap));
    }
    items.sort_by(|a, b| {
        let ta = a.created_at.parse::<u128>().unwrap_or(0);
        let tb = b.created_at.parse::<u128>().unwrap_or(0);
        tb.cmp(&ta).then_with(|| b.id.cmp(&a.id))
    });
    Ok(items)
}

/// 供创建 run 时填入。
pub fn now_created_at() -> String {
    now_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare_state::CompareRunStatus;
    use tempfile::tempdir;
    use xujing_llm::CandidateSnapshot;

    fn sample_snap(id: &str, created_at: &str) -> CompareRunSnapshot {
        CompareRunSnapshot {
            id: id.into(),
            status: CompareRunStatus::Done,
            prompt: "写一段夜色开场，约四百字测试预览截断用的超长提示词内容".into(),
            system: String::new(),
            auditor: "audit".into(),
            generators: vec!["a".into(), "b".into()],
            candidates: vec![
                CandidateSnapshot {
                    index: 0,
                    profile: "a".into(),
                    model: "m1".into(),
                    text: "正文A".into(),
                    done: true,
                    ..Default::default()
                },
                CandidateSnapshot {
                    index: 1,
                    profile: "b".into(),
                    model: "m2".into(),
                    text: "正文B".into(),
                    done: true,
                    ..Default::default()
                },
            ],
            ranking: vec![0, 1],
            best_index: Some(0),
            verdict: "A 更好".into(),
            auditing: false,
            error: None,
            mode: "body".into(),
            chapter_no: Some(3),
            enable_tools: false,
            created_at: created_at.into(),
        }
    }

    #[test]
    fn save_list_load_roundtrip() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        fs::create_dir_all(&xujing).unwrap();

        let s1 = sample_snap("aaaaaaaa-bbbb-cccc-dddd-000000000001", "1000");
        let s2 = sample_snap("aaaaaaaa-bbbb-cccc-dddd-000000000002", "2000");
        save_run(&xujing, &s1).unwrap();
        save_run(&xujing, &s2).unwrap();

        let list = list_runs(&xujing).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "aaaaaaaa-bbbb-cccc-dddd-000000000002");
        assert_eq!(list[1].id, "aaaaaaaa-bbbb-cccc-dddd-000000000001");
        assert_eq!(list[0].mode, "body");
        assert_eq!(list[0].chapter_no, Some(3));
        assert_eq!(list[0].best_profile.as_deref(), Some("a"));
        assert!(!list[0].preview.is_empty());
        assert!(list[0].preview.chars().count() <= PREVIEW_MAX_CHARS + 1);

        let loaded = load_run(&xujing, "aaaaaaaa-bbbb-cccc-dddd-000000000002")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.id, "aaaaaaaa-bbbb-cccc-dddd-000000000002");
        assert_eq!(loaded.verdict, "A 更好");
        assert_eq!(loaded.candidates.len(), 2);
        assert_eq!(loaded.best_index, Some(0));
    }

    #[test]
    fn reject_path_traversal_id() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        fs::create_dir_all(&xujing).unwrap();
        match load_run(&xujing, "../etc/passwd") {
            Err(err) => assert!(err.contains("非法"), "{err}"),
            Ok(_) => panic!("expected path traversal id to fail"),
        }
    }

    #[test]
    fn load_missing_returns_none() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        fs::create_dir_all(&xujing).unwrap();
        assert!(load_run(&xujing, "aaaaaaaa-bbbb-cccc-dddd-ffffffffffff")
            .unwrap()
            .is_none());
        assert!(list_runs(&xujing).unwrap().is_empty());
    }
}
