//! 正文写作清单：配置驱动完成度评估。

use crate::{DbError, ProjectRepo, WritingState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyChecklist {
    pub dimensions: Vec<BodyChecklistDimension>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyChecklistDimension {
    pub id: String,
    pub title: String,
    #[serde(default = "default_true")]
    pub required: bool,
    pub satisfy: BodySatisfyRule,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BodySatisfyRule {
    #[serde(default)]
    pub has_writing_pointer: Option<bool>,
    #[serde(default)]
    pub has_outline_chapter: Option<bool>,
    #[serde(default)]
    pub has_beats: Option<bool>,
    #[serde(default)]
    pub chapters_min: Option<usize>,
    #[serde(default)]
    pub writing_status_in: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BodyChecklistProgress {
    pub dims: HashMap<String, bool>,
    pub warnings: Vec<String>,
}

impl BodyChecklistProgress {
    pub fn required_complete(&self, checklist: &BodyChecklist) -> bool {
        checklist
            .dimensions
            .iter()
            .filter(|d| d.required)
            .all(|d| self.dims.get(&d.id).copied().unwrap_or(false))
    }

    pub fn done_required_count(&self, checklist: &BodyChecklist) -> (usize, usize) {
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

pub fn default_body_checklist() -> BodyChecklist {
    BodyChecklist {
        dimensions: vec![
            BodyChecklistDimension {
                id: "pointer".into(),
                title: "当前章指针".into(),
                required: true,
                satisfy: BodySatisfyRule {
                    has_writing_pointer: Some(true),
                    ..Default::default()
                },
            },
            BodyChecklistDimension {
                id: "outline_chapter".into(),
                title: "章纲就绪".into(),
                required: true,
                satisfy: BodySatisfyRule {
                    has_outline_chapter: Some(true),
                    ..Default::default()
                },
            },
            BodyChecklistDimension {
                id: "beats".into(),
                title: "细纲 beats".into(),
                required: false,
                satisfy: BodySatisfyRule {
                    has_beats: Some(true),
                    ..Default::default()
                },
            },
            BodyChecklistDimension {
                id: "written".into(),
                title: "已有正文".into(),
                required: false,
                satisfy: BodySatisfyRule {
                    chapters_min: Some(1),
                    ..Default::default()
                },
            },
        ],
    }
}

pub fn load_body_checklist(project_root: &Path) -> (BodyChecklist, Vec<String>) {
    let mut warnings = Vec::new();
    let mut candidates = vec![
        project_root.join(".xujing").join("body_checklist.json"),
        project_root.join("config").join("body_checklist.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config")
            .join("body_checklist.json"),
    ];
    if let Some(cfg) = xujing_assets::config_dir() {
        candidates.push(cfg.join("body_checklist.json"));
    }
    for path in &candidates {
        if path.exists() {
            match fs::read_to_string(path) {
                Ok(text) => match serde_json::from_str::<BodyChecklist>(&text) {
                    Ok(c) => return (c, warnings),
                    Err(e) => warnings.push(format!("解析 {} 失败: {e}", path.display())),
                },
                Err(e) => warnings.push(format!("读取 {} 失败: {e}", path.display())),
            }
        }
    }
    (default_body_checklist(), warnings)
}

pub fn evaluate_body_checklist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &BodyChecklist,
) -> Result<BodyChecklistProgress, DbError> {
    let st = repo.ensure_writing_state(project_id)?;
    let doc_id = st.active_doc_id.clone().or_else(|| {
        repo.get_outline_state(project_id)
            .ok()
            .flatten()
            .and_then(|o| o.active_doc_id)
    });
    let outline_ch = match (&doc_id, st.current_outline_chapter_id.as_ref()) {
        (_, Some(oid)) => repo.get_outline_chapter(oid)?,
        (Some(doc), None) => repo.find_outline_chapter_by_no(doc, st.current_chapter_no)?,
        _ => None,
    };
    let beats_ok = if let Some(ref ch) = outline_ch {
        !repo.list_beats_for_chapter(&ch.id)?.is_empty()
    } else {
        false
    };
    let ch_count = repo.count_chapters(project_id)?;

    let mut dims = HashMap::new();
    let mut warnings = Vec::new();
    for d in &checklist.dimensions {
        let ok = dim_satisfied(&d.satisfy, &st, outline_ch.is_some(), beats_ok, ch_count);
        dims.insert(d.id.clone(), ok);
        if !ok && d.required {
            warnings.push(format!("未完成：{}", d.title));
        }
    }
    Ok(BodyChecklistProgress { dims, warnings })
}

fn dim_satisfied(
    rule: &BodySatisfyRule,
    st: &WritingState,
    has_outline: bool,
    has_beats: bool,
    ch_count: usize,
) -> bool {
    if rule.has_writing_pointer == Some(true) && st.current_chapter_no < 1 {
        return false;
    }
    if rule.has_outline_chapter == Some(true) && !has_outline {
        return false;
    }
    if rule.has_beats == Some(true) && !has_beats {
        return false;
    }
    if let Some(min) = rule.chapters_min {
        if ch_count < min {
            return false;
        }
    }
    if let Some(ref statuses) = rule.writing_status_in {
        if !statuses.iter().any(|s| s == &st.status) {
            return false;
        }
    }
    true
}

pub fn reevaluate_body_and_persist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &BodyChecklist,
) -> Result<BodyChecklistProgress, DbError> {
    let progress = evaluate_body_checklist(repo, project_id, checklist)?;
    let mut st = repo.ensure_writing_state(project_id)?;
    st.progress_json = progress.to_json();
    repo.upsert_writing_state(&st)?;
    Ok(progress)
}
