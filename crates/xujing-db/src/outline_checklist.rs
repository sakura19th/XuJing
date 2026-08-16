//! 大纲清单：配置驱动完成度评估。

use crate::{DbError, OutlineState, ProjectRepo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutlineChecklist {
    pub dimensions: Vec<OutlineChecklistDimension>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutlineChecklistDimension {
    pub id: String,
    pub title: String,
    #[serde(default = "default_true")]
    pub required: bool,
    pub satisfy: OutlineSatisfyRule,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutlineSatisfyRule {
    #[serde(default)]
    pub outline_doc: Option<bool>,
    #[serde(default)]
    pub outline_master: Option<bool>,
    #[serde(default)]
    pub outline_volumes_min: Option<usize>,
    #[serde(default)]
    pub outline_chapters_min: Option<usize>,
    #[serde(default)]
    pub outline_beats_min: Option<usize>,
    #[serde(default)]
    pub outline_doc_frozen: Option<bool>,
    #[serde(default)]
    pub outline_status_in: Option<Vec<String>>,
    #[serde(default)]
    pub scenes_min: Option<usize>,
    #[serde(default)]
    pub exclude_placeholder: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutlineChecklistProgress {
    pub dims: HashMap<String, bool>,
    pub warnings: Vec<String>,
}

impl OutlineChecklistProgress {
    pub fn required_complete(&self, checklist: &OutlineChecklist) -> bool {
        checklist
            .dimensions
            .iter()
            .filter(|d| d.required)
            .all(|d| self.dims.get(&d.id).copied().unwrap_or(false))
    }

    pub fn done_required_count(&self, checklist: &OutlineChecklist) -> (usize, usize) {
        let req: Vec<_> = checklist.dimensions.iter().filter(|d| d.required).collect();
        let done = req
            .iter()
            .filter(|d| self.dims.get(&d.id).copied().unwrap_or(false))
            .count();
        (done, req.len())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.dims).unwrap_or_else(|_| "{}".into())
    }
}

pub fn default_outline_checklist() -> OutlineChecklist {
    OutlineChecklist {
        dimensions: vec![
            OutlineChecklistDimension {
                id: "scope".into(),
                title: "范围·平台·路线".into(),
                required: true,
                satisfy: OutlineSatisfyRule {
                    outline_doc: Some(true),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "opening_scene".into(),
                title: "开场场景".into(),
                required: true,
                satisfy: OutlineSatisfyRule {
                    scenes_min: Some(1),
                    exclude_placeholder: Some(true),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "master".into(),
                title: "总纲".into(),
                required: true,
                satisfy: OutlineSatisfyRule {
                    outline_master: Some(true),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "volumes".into(),
                title: "卷纲".into(),
                required: true,
                satisfy: OutlineSatisfyRule {
                    outline_volumes_min: Some(1),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "chapters".into(),
                title: "章纲".into(),
                required: true,
                satisfy: OutlineSatisfyRule {
                    outline_chapters_min: Some(10),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "audit_passed".into(),
                title: "审计通过".into(),
                required: false,
                satisfy: OutlineSatisfyRule {
                    outline_status_in: Some(vec!["reviewing".into(), "frozen".into()]),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "frozen".into(),
                title: "冻结".into(),
                required: false,
                satisfy: OutlineSatisfyRule {
                    outline_doc_frozen: Some(true),
                    ..Default::default()
                },
            },
            OutlineChecklistDimension {
                id: "beats_sample".into(),
                title: "细纲样例".into(),
                required: false,
                satisfy: OutlineSatisfyRule {
                    outline_beats_min: Some(1),
                    ..Default::default()
                },
            },
        ],
    }
}

fn candidate_paths(project_root: &Path) -> Vec<PathBuf> {
    let mut v = vec![
        project_root.join(".xujing").join("outline_checklist.json"),
        project_root.join("config").join("outline_checklist.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config")
            .join("outline_checklist.json"),
    ];
    if let Some(cfg) = xujing_assets::config_dir() {
        v.push(cfg.join("outline_checklist.json"));
    }
    v
}

pub fn load_outline_checklist(project_root: &Path) -> (OutlineChecklist, Vec<String>) {
    let mut warnings = Vec::new();
    for path in candidate_paths(project_root) {
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<OutlineChecklist>(&text) {
                Ok(cl) => return (cl, warnings),
                Err(e) => warnings.push(format!("解析 {} 失败：{e}", path.display())),
            },
            Err(e) => warnings.push(format!("读取 {} 失败：{e}", path.display())),
        }
    }
    warnings.push("使用内置默认大纲清单".into());
    (default_outline_checklist(), warnings)
}

fn active_doc_id(repo: &ProjectRepo<'_>, project_id: &str) -> Result<Option<String>, DbError> {
    if let Some(st) = repo.get_outline_state(project_id)? {
        if st.active_doc_id.is_some() {
            return Ok(st.active_doc_id);
        }
    }
    Ok(repo
        .list_outline_docs(project_id)?
        .into_iter()
        .next()
        .map(|d| d.id))
}

pub fn evaluate_outline_checklist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &OutlineChecklist,
) -> Result<OutlineChecklistProgress, DbError> {
    let mut progress = OutlineChecklistProgress::default();
    let doc_id = active_doc_id(repo, project_id)?;
    for dim in &checklist.dimensions {
        match eval_outline_dim(repo, project_id, doc_id.as_deref(), &dim.satisfy) {
            Ok(done) => {
                progress.dims.insert(dim.id.clone(), done);
            }
            Err(warn) => {
                progress.warnings.push(format!("{}：{warn}", dim.id));
                progress.dims.insert(dim.id.clone(), false);
            }
        }
    }
    Ok(progress)
}

fn eval_outline_dim(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    doc_id: Option<&str>,
    rule: &OutlineSatisfyRule,
) -> Result<bool, String> {
    if rule.outline_doc == Some(true) {
        return Ok(doc_id.is_some());
    }
    // 开场 scene 按项目级计数，不绑 doc_id
    if let Some(min) = rule.scenes_min {
        let exclude_ph = rule.exclude_placeholder.unwrap_or(false);
        let scenes = repo.list_scenes(project_id).map_err(|e| e.to_string())?;
        let n = if exclude_ph {
            scenes.iter().filter(|s| !s.is_placeholder).count()
        } else {
            scenes.len()
        };
        return Ok(n >= min);
    }
    let Some(doc_id) = doc_id else {
        return Ok(false);
    };
    if rule.outline_master == Some(true) {
        let m = repo.get_outline_master(doc_id).map_err(|e| e.to_string())?;
        return Ok(m.map(|x| !x.one_liner.trim().is_empty()).unwrap_or(false));
    }
    if let Some(min) = rule.outline_volumes_min {
        let n = repo
            .count_outline_volumes(doc_id)
            .map_err(|e| e.to_string())?;
        return Ok(n >= min);
    }
    if let Some(min) = rule.outline_chapters_min {
        let n = repo
            .count_outline_chapters(doc_id)
            .map_err(|e| e.to_string())?;
        return Ok(n >= min);
    }
    if let Some(min) = rule.outline_beats_min {
        let n = repo
            .count_outline_beats_for_doc(doc_id)
            .map_err(|e| e.to_string())?;
        return Ok(n >= min);
    }
    if rule.outline_doc_frozen == Some(true) {
        let doc = repo.get_outline_doc(doc_id).map_err(|e| e.to_string())?;
        return Ok(doc.map(|d| d.status == "frozen").unwrap_or(false));
    }
    if let Some(ref statuses) = rule.outline_status_in {
        let st = repo
            .get_outline_state(project_id)
            .map_err(|e| e.to_string())?;
        let status = st.map(|s| s.status).unwrap_or_default();
        let doc_status = repo
            .get_outline_doc(doc_id)
            .map_err(|e| e.to_string())?
            .map(|d| d.status)
            .unwrap_or_default();
        return Ok(statuses.iter().any(|s| s == &status || s == &doc_status));
    }
    Err("未知或空的 outline satisfy 规则".into())
}

pub fn reevaluate_outline_and_persist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &OutlineChecklist,
) -> Result<OutlineChecklistProgress, DbError> {
    let progress = evaluate_outline_checklist(repo, project_id, checklist)?;
    let mut state = repo
        .get_outline_state(project_id)?
        .unwrap_or_else(|| OutlineState {
            project_id: project_id.to_string(),
            status: "in_progress".into(),
            active_doc_id: None,
            progress_json: "{}".into(),
        });
    if state.active_doc_id.is_none() {
        state.active_doc_id = active_doc_id(repo, project_id)?;
    }
    state.progress_json = progress.to_json();
    if let Some(ref doc_id) = state.active_doc_id {
        if let Ok(Some(doc)) = repo.get_outline_doc(doc_id) {
            if doc.status == "frozen" {
                state.status = "frozen".into();
            } else if progress.required_complete(checklist) {
                state.status = "reviewing".into();
            } else if state.status == "frozen" {
                state.status = "in_progress".into();
            }
        }
    }
    repo.upsert_outline_state(&state)?;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open_db, ProjectRepo};
    use tempfile::tempdir;

    #[test]
    fn outline_checklist_requires_chapters() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({"title": "x", "kind": "full", "summary": "主角在乱世中求生并最终改写规则。"}),
            )
            .unwrap();
        repo.upsert_outline_state(&OutlineState {
            project_id: p.id.clone(),
            status: "in_progress".into(),
            active_doc_id: Some(doc_id.clone()),
            progress_json: "{}".into(),
        })
        .unwrap();
        repo.upsert_outline_master(
            &doc_id,
            &serde_json::json!({
                "one_liner": "主角在乱世中求生并最终改写规则，面对权贵压迫。",
                "theme": "通过乱世求生故事，探讨秩序与自由，传达不放弃的立意。",
                "ending_detail": "开放式胜利后重建秩序。"
            }),
        )
        .unwrap();
        let cl = default_outline_checklist();
        let prog = evaluate_outline_checklist(&repo, &p.id, &cl).unwrap();
        assert!(prog.dims["scope"]);
        assert!(prog.dims["master"]);
        assert!(!prog.dims["opening_scene"]);
        assert!(!prog.dims["volumes"]);
        assert!(!prog.required_complete(&cl));
    }
}
