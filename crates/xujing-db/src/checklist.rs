//! 建设定清单：配置驱动完成度评估。

use crate::{DbError, ProjectRepo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldbuildChecklist {
    pub dimensions: Vec<ChecklistDimension>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistDimension {
    pub id: String,
    pub title: String,
    #[serde(default = "default_true")]
    pub required: bool,
    pub satisfy: SatisfyRule,
}

fn default_true() -> bool {
    true
}

/// 声明式满足条件；未知字段由 serde 忽略，未知组合在 evaluate 中告警跳过。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SatisfyRule {
    #[serde(default)]
    pub lore_type: Option<String>,
    #[serde(default)]
    pub lore_types_any: Option<Vec<String>>,
    #[serde(default)]
    pub min_count: Option<usize>,
    #[serde(default)]
    pub characters_min: Option<usize>,
    #[serde(default)]
    pub scenes_min: Option<usize>,
    #[serde(default)]
    pub exclude_placeholder: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChecklistProgress {
    /// dimension id → done
    pub dims: HashMap<String, bool>,
    pub warnings: Vec<String>,
}

impl ChecklistProgress {
    pub fn required_complete(&self, checklist: &WorldbuildChecklist) -> bool {
        checklist
            .dimensions
            .iter()
            .filter(|d| d.required)
            .all(|d| self.dims.get(&d.id).copied().unwrap_or(false))
    }

    pub fn done_required_count(&self, checklist: &WorldbuildChecklist) -> (usize, usize) {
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

pub fn default_checklist() -> WorldbuildChecklist {
    WorldbuildChecklist {
        dimensions: vec![
            ChecklistDimension {
                id: "premise".into(),
                title: "类型·卖点·主旨".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_type: Some("premise".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "power_system".into(),
                title: "力量体系".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_type: Some("power_system".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "world_rules".into(),
                title: "世界规则".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_type: Some("world_rule".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "society".into(),
                title: "社会与经济".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_type: Some("society".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "geography_factions".into(),
                title: "地理与势力".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_types_any: Some(vec!["geography".into(), "faction".into()]),
                    min_count: Some(2),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "conflict_seed".into(),
                title: "冲突种子".into(),
                required: true,
                satisfy: SatisfyRule {
                    lore_type: Some("conflict_seed".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "core_chars".into(),
                title: "核心角色".into(),
                required: true,
                satisfy: SatisfyRule {
                    characters_min: Some(2),
                    exclude_placeholder: Some(true),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "style".into(),
                title: "文风锚（从零必问；题材种子兜底）".into(),
                required: false,
                satisfy: SatisfyRule {
                    lore_type: Some("premise".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "background".into(),
                title: "初始背景".into(),
                required: false,
                satisfy: SatisfyRule {
                    lore_type: Some("background".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
            ChecklistDimension {
                id: "timeline".into(),
                title: "大事年表".into(),
                required: false,
                satisfy: SatisfyRule {
                    lore_type: Some("timeline".into()),
                    min_count: Some(1),
                    ..Default::default()
                },
            },
        ],
    }
}

/// 近路径优先：项目 `.xujing/` → 项目 `config/` → 仓库 `config/` → 内置默认。
pub fn load_checklist(project_root: &Path) -> (WorldbuildChecklist, Vec<String>) {
    let mut warnings = Vec::new();
    let mut candidates = vec![
        project_root.join(".xujing").join("worldbuild_checklist.json"),
        project_root.join("config").join("worldbuild_checklist.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config")
            .join("worldbuild_checklist.json"),
    ];
    if let Some(cfg) = xujing_assets::config_dir() {
        candidates.push(cfg.join("worldbuild_checklist.json"));
    }
    for path in &candidates {
        if !path.is_file() {
            continue;
        }
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<WorldbuildChecklist>(&raw) {
                Ok(c) if !c.dimensions.is_empty() => return (c, warnings),
                Ok(_) => warnings.push(format!("{} 维度为空，尝试下一候选", path.display())),
                Err(e) => warnings.push(format!("解析 {} 失败：{e}，尝试下一候选", path.display())),
            },
            Err(e) => warnings.push(format!("读取 {} 失败：{e}", path.display())),
        }
    }
    warnings.push("使用内置默认建设定清单".into());
    (default_checklist(), warnings)
}

pub fn evaluate_checklist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &WorldbuildChecklist,
) -> Result<ChecklistProgress, DbError> {
    let mut progress = ChecklistProgress::default();
    for dim in &checklist.dimensions {
        match eval_dimension(repo, project_id, &dim.satisfy) {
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

fn eval_dimension(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    rule: &SatisfyRule,
) -> Result<bool, String> {
    let min = rule.min_count.unwrap_or(1);
    let exclude_ph = rule.exclude_placeholder.unwrap_or(false);

    if let Some(ref t) = rule.lore_type {
        let n = repo
            .count_lore_entries(project_id, Some(t.as_str()))
            .map_err(|e| e.to_string())?;
        return Ok(n >= min);
    }
    if let Some(ref types) = rule.lore_types_any {
        let mut total = 0usize;
        for t in types {
            total += repo
                .count_lore_entries(project_id, Some(t.as_str()))
                .map_err(|e| e.to_string())?;
        }
        return Ok(total >= min);
    }
    if let Some(need) = rule.characters_min {
        let chars = repo.list_characters(project_id).map_err(|e| e.to_string())?;
        let n = if exclude_ph {
            chars.iter().filter(|c| !c.is_placeholder).count()
        } else {
            chars.len()
        };
        return Ok(n >= need);
    }
    if let Some(need) = rule.scenes_min {
        let scenes = repo.list_scenes(project_id).map_err(|e| e.to_string())?;
        let n = if exclude_ph {
            scenes.iter().filter(|s| !s.is_placeholder).count()
        } else {
            scenes.len()
        };
        return Ok(n >= need);
    }
    Err("未知或空的 satisfy 规则，已跳过".into())
}

/// 评估并写回 `worldbuild_state.progress_json`；若 required 全满足则 status→complete（不覆盖 deferred，除非已完成）。
pub fn reevaluate_and_persist(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    checklist: &WorldbuildChecklist,
) -> Result<ChecklistProgress, DbError> {
    let progress = evaluate_checklist(repo, project_id, checklist)?;
    let mut state = repo
        .get_worldbuild_state(project_id)?
        .unwrap_or_else(|| crate::WorldbuildState {
            project_id: project_id.to_string(),
            status: "in_progress".into(),
            progress_json: "{}".into(),
        });
    state.progress_json = progress.to_json();
    if progress.required_complete(checklist) {
        state.status = "complete".into();
    } else if state.status == "complete" {
        // 设定被删导致倒退
        state.status = "in_progress".into();
    }
    repo.upsert_worldbuild_state(&state)?;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open_db, ProjectRepo};
    use tempfile::tempdir;

    #[test]
    fn placeholder_does_not_satisfy() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene_ex(&p.id, "开场", "故事开始的地方", true)
            .unwrap();
        repo.insert_character_ex(&p.id, "主角", "protagonist", "待塑造", true)
            .unwrap();
        let cl = default_checklist();
        let prog = evaluate_checklist(&repo, &p.id, &cl).unwrap();
        assert!(!prog.dims["core_chars"]);
        assert!(!prog.dims.contains_key("opening_scene"));
        assert!(!prog.required_complete(&cl));
    }

    #[test]
    fn lore_and_upsert_clear_placeholder_completes() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene_ex(&p.id, "开场", "故事开始的地方", true)
            .unwrap();
        repo.insert_character_ex(&p.id, "主角", "protagonist", "待塑造", true)
            .unwrap();
        repo.upsert_lore_entry(&p.id, "premise", "核心卖点", "类型仙侠；卖点复制道种；主旨底层逆袭", "{}")
            .unwrap();
        repo.upsert_lore_entry(
            &p.id,
            "power_system",
            "修炼阶梯",
            "炼气/筑基/金丹/元婴/化神，突破需资源与心魔代价",
            "{}",
        )
        .unwrap();
        repo.upsert_lore_entry(&p.id, "world_rule", "魔法守恒", "魔力不灭", "{}")
            .unwrap();
        repo.upsert_lore_entry(
            &p.id,
            "society",
            "金钱修仙",
            "灵石决定资源；穷人无正统上升通道",
            "{}",
        )
        .unwrap();
        repo.upsert_lore_entry(&p.id, "geography", "北境", "寒冷高原", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "faction", "三宗", "鼎足制衡", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "conflict_seed", "王位之争", "两派争夺", "{}")
            .unwrap();
        repo.upsert_character(&p.id, "主角", Some("protagonist"), Some("流浪剑客"), None)
            .unwrap();
        repo.upsert_character(&p.id, "对手", Some("antagonist"), Some("权贵少主"), None)
            .unwrap();

        let cl = default_checklist();
        let prog = evaluate_checklist(&repo, &p.id, &cl).unwrap();
        assert!(prog.dims["premise"]);
        assert!(prog.dims["power_system"]);
        assert!(prog.dims["world_rules"]);
        assert!(prog.dims["society"]);
        assert!(prog.dims["geography_factions"]);
        assert!(prog.dims["conflict_seed"]);
        assert!(prog.dims["core_chars"]);
        assert!(!prog.dims.contains_key("opening_scene"));
        assert!(prog.required_complete(&cl));
        let (done, total) = prog.done_required_count(&cl);
        assert_eq!((done, total), (7, 7));
    }

    #[test]
    fn one_character_does_not_complete_core_chars() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("t.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();
        repo.upsert_character(&p.id, "主角", Some("protagonist"), Some("流浪剑客"), None)
            .unwrap();
        let cl = default_checklist();
        let prog = evaluate_checklist(&repo, &p.id, &cl).unwrap();
        assert!(!prog.dims["core_chars"]);
    }

    #[test]
    fn load_damaged_falls_back() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".xujing")).unwrap();
        fs::write(
            dir.path().join(".xujing").join("worldbuild_checklist.json"),
            "{not json",
        )
        .unwrap();
        let (cl, warnings) = load_checklist(dir.path());
        assert!(!cl.dimensions.is_empty());
        assert!(!warnings.is_empty());
    }
}
