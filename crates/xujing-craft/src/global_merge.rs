//! 全局效果卡智能合并：LLM 提出相似簇草案。

use crate::{stream_collect, EvolutionError, StageLlm};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use xujing_db::{DOMAIN_PARAGRAPH_EFFECT, DOMAIN_WORLDVIEW};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

const BATCH_SIZE: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EffectsMergeCluster {
    pub keep_id: String,
    #[serde(default)]
    pub merge_ids: Vec<String>,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub when_to_use: String,
    #[serde(default)]
    pub prompt_block: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EffectsMergeProposal {
    pub clusters: Vec<EffectsMergeCluster>,
    pub warnings: Vec<String>,
}

/// 对已拉齐的目录行分批调用模型，合并草案并去掉 id 冲突簇。
pub async fn propose_effects_merge(
    provider: Arc<dyn LlmProvider>,
    llm: StageLlm,
    domain: &str,
    catalog_lines: &[String],
    templates: Option<&TemplateEngine>,
) -> Result<EffectsMergeProposal, EvolutionError> {
    let domain = if domain.trim().is_empty() {
        DOMAIN_PARAGRAPH_EFFECT
    } else {
        domain.trim()
    };
    if domain == DOMAIN_WORLDVIEW {
        return Ok(EffectsMergeProposal {
            clusters: Vec::new(),
            warnings: vec!["世界观为一书一卡，不支持相似簇智能合并".into()],
        });
    }
    if catalog_lines.len() < 2 {
        return Ok(EffectsMergeProposal {
            clusters: Vec::new(),
            warnings: vec!["效果卡不足 2 条，无需合并".into()],
        });
    }

    let mut all_clusters = Vec::new();
    let mut warnings = Vec::new();
    let mut batch_idx = 0usize;
    for chunk in catalog_lines.chunks(BATCH_SIZE) {
        batch_idx += 1;
        let catalog = chunk.join("\n");
        let known_ids: HashSet<String> = chunk
            .iter()
            .filter_map(|l| {
                l.strip_prefix("- id=")
                    .and_then(|rest| rest.split(" | ").next())
                    .map(|s| s.trim().to_string())
            })
            .collect();
        let user = render_merge_prompt(templates, domain, &catalog, batch_idx)?;
        let raw = stream_collect(
            provider.as_ref(),
            llm.clone(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &None,
            None,
            "全局效果合并",
        )
        .await?;
        let parsed = parse_merge_proposal(&raw);
        for c in parsed.clusters {
            if !known_ids.contains(&c.keep_id) {
                warnings.push(format!("丢弃簇：keep_id 不在本批目录 {}", c.keep_id));
                continue;
            }
            if c.merge_ids.is_empty() {
                continue;
            }
            if c.merge_ids.iter().any(|id| !known_ids.contains(id)) {
                warnings.push(format!(
                    "丢弃簇：merge_ids 含未知 id（keep={}）",
                    c.keep_id
                ));
                continue;
            }
            if c.merge_ids.iter().any(|id| id == &c.keep_id) {
                warnings.push(format!("丢弃簇：merge_ids 含 keep_id {}", c.keep_id));
                continue;
            }
            all_clusters.push(c);
        }
        warnings.extend(parsed.warnings);
    }

    let (clusters, conflict_warnings) = dedupe_clusters(all_clusters);
    warnings.extend(conflict_warnings);
    Ok(EffectsMergeProposal { clusters, warnings })
}

fn dedupe_clusters(
    clusters: Vec<EffectsMergeCluster>,
) -> (Vec<EffectsMergeCluster>, Vec<String>) {
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for c in clusters {
        let mut ids = vec![c.keep_id.clone()];
        ids.extend(c.merge_ids.iter().cloned());
        if ids.iter().any(|id| used.contains(id)) {
            warnings.push(format!(
                "丢弃冲突簇 keep={}（与其它簇共享效果卡 id）",
                c.keep_id
            ));
            continue;
        }
        for id in &ids {
            used.insert(id.clone());
        }
        out.push(c);
    }
    (out, warnings)
}

fn render_merge_prompt(
    templates: Option<&TemplateEngine>,
    domain: &str,
    catalog: &str,
    batch_index: usize,
) -> Result<String, EvolutionError> {
    let ctx = json!({
        "domain": domain,
        "catalog": catalog,
        "batch_index": batch_index,
    });
    if let Some(eng) = templates {
        if let Ok(s) = eng.render("global_crafts_effects_merge.jinja", &ctx) {
            return Ok(s);
        }
    }
    Ok(format!(
        "你是全局段落效果技法库整理员。domain={domain} 第{batch_index}批。\n\
         阅读目录，把同族相近的效果卡合成簇（适度偏粗：同族/同读者目标尽量并入一张卡）。只输出 JSON：\n\
         {{\"clusters\":[{{\"keep_id\":\"...\",\"merge_ids\":[\"...\"],\"reason\":\"...\",\"name\":\"...\",\"when_to_use\":\"...\",\"prompt_block\":\"...\"}}]}}\n\
         规则：同族即可合并；禁止把半库糊成一簇；keep_id/merge_ids 必须来自目录。\n\n【目录】\n{catalog}"
    ))
}

fn parse_merge_proposal(raw: &str) -> EffectsMergeProposal {
    let Some(js) = extract_json_object(raw) else {
        return EffectsMergeProposal {
            clusters: Vec::new(),
            warnings: vec!["模型输出无法解析为 JSON".into()],
        };
    };
    let v: Value = match serde_json::from_str(&js) {
        Ok(v) => v,
        Err(e) => {
            return EffectsMergeProposal {
                clusters: Vec::new(),
                warnings: vec![format!("JSON 解析失败：{e}")],
            };
        }
    };
    let arr = v
        .get("clusters")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let mut clusters = Vec::new();
    for item in arr {
        let keep_id = item
            .get("keep_id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if keep_id.is_empty() {
            continue;
        }
        let merge_ids = item
            .get("merge_ids")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        clusters.push(EffectsMergeCluster {
            keep_id,
            merge_ids,
            reason: item
                .get("reason")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            name: item
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            when_to_use: item
                .get("when_to_use")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            prompt_block: item
                .get("prompt_block")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    EffectsMergeProposal {
        clusters,
        warnings: Vec::new(),
    }
}

fn extract_json_object(raw: &str) -> Option<String> {
    let t = raw.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t).trim();
    let start = t.find('{')?;
    let end = t.rfind('}')?;
    if end <= start {
        return None;
    }
    Some(t[start..=end].to_string())
}

pub fn default_templates_engine() -> Option<TemplateEngine> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return TemplateEngine::from_dir(&from_manifest).ok();
    }
    xujing_assets::templates_dir().and_then(|d| TemplateEngine::from_dir(&d).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_clusters_json() {
        let raw = r#"{"clusters":[{"keep_id":"a","merge_ids":["b","c"],"reason":"同效","name":"合","when_to_use":"","prompt_block":""}]}"#;
        let p = parse_merge_proposal(raw);
        assert_eq!(p.clusters.len(), 1);
        assert_eq!(p.clusters[0].keep_id, "a");
        assert_eq!(p.clusters[0].merge_ids, vec!["b", "c"]);
    }

    #[test]
    fn dedupe_drops_overlap() {
        let (out, warnings) = dedupe_clusters(vec![
            EffectsMergeCluster {
                keep_id: "a".into(),
                merge_ids: vec!["b".into()],
                ..Default::default()
            },
            EffectsMergeCluster {
                keep_id: "b".into(),
                merge_ids: vec!["c".into()],
                ..Default::default()
            },
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].keep_id, "a");
        assert!(!warnings.is_empty());
    }
}
