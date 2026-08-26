//! io
use super::*;


pub(super) fn load_pending_outline(run_dir: &Path) -> Result<PendingCraftUpdate, EvolutionError> {
    let text = std::fs::read_to_string(run_dir.join("pending_crafts.json"))
        .map_err(|e| EvolutionError::Message(format!("读 pending_crafts 失败：{e}")))?;
    serde_json::from_str(&text)
        .map_err(|e| EvolutionError::Message(format!("解析 pending_crafts 失败：{e}")))
}

pub(super) fn parse_json_value(raw: &str) -> Option<Value> {
    let t = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Some(v);
    }
    let start = t.find('{')?;
    let end = t.rfind('}')?;
    serde_json::from_str(&t[start..=end]).ok()
}

pub(super) fn is_sample_origin_audit_item(s: &str) -> bool {
    let t = s.to_lowercase();
    let keys = [
        "抽样卡",
        "sample_card",
        "sample_summary",
        "回写专名",
        "回写原文",
        "原作",
        "原文专名",
        "情节复述",
        "本书人名",
        "书中角色",
    ];
    keys.iter().any(|k| t.contains(k))
}

/// 去掉指向抽样卡/原作信息的审计条目（人物最终审计只严排 Profile）。
pub(super) fn strip_sample_origin_audit_items(score_val: &mut Value) {
    for key in ["hard_fails", "fix_actions", "revise_hints", "strengths"] {
        if let Some(arr) = score_val.get_mut(key).and_then(|v| v.as_array_mut()) {
            arr.retain(|item| {
                item.as_str()
                    .map(|s| !is_sample_origin_audit_item(s))
                    .unwrap_or(true)
            });
        }
    }
    // tracks.*.notes 里针对抽样卡专名的说明也清掉
    if let Some(tracks) = score_val.get_mut("tracks").and_then(|v| v.as_object_mut()) {
        for (_k, track) in tracks.iter_mut() {
            if let Some(notes) = track.get_mut("notes").and_then(|v| v.as_array_mut()) {
                notes.retain(|item| {
                    item.as_str()
                        .map(|s| !is_sample_origin_audit_item(s))
                        .unwrap_or(true)
                });
            }
        }
    }
}

pub(super) fn normalize_audit_scores(score_val: &Value) -> Value {
    if let Some(scores) = score_val.get("scores") {
        if scores.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            return scores.clone();
        }
    }
    // 人物/大纲分轨审计：tracks.archive.score → 扁平分项
    if let Some(tracks) = score_val.get("tracks").and_then(|v| v.as_object()) {
        let mut flat = serde_json::Map::new();
        for (k, v) in tracks {
            let score = v
                .get("score")
                .and_then(|s| s.as_f64().or_else(|| s.as_u64().map(|u| u as f64)));
            if let Some(n) = score {
                flat.insert(k.clone(), json!(n));
            }
        }
        if !flat.is_empty() {
            return Value::Object(flat);
        }
    }
    json!({})
}

/// 抽样卡人读摘要（禁止 compact 整卡 JSON）。
pub(super) fn format_sample_card_preview(card: &Value) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(hits) = card.get("checklist_hits").and_then(|v| v.as_array()) {
        let items: Vec<&str> = hits.iter().filter_map(|x| x.as_str()).collect();
        if !items.is_empty() {
            lines.push(format!("命中：{}", items.join("、")));
        }
    }
    if let Some(gaps) = card.get("gaps").and_then(|v| v.as_array()) {
        let items: Vec<&str> = gaps.iter().filter_map(|x| x.as_str()).collect();
        if !items.is_empty() {
            lines.push(format!("缺口：{}", items.join("、")));
        }
    }
    if let Some(rc) = card.get("role_coverage").and_then(|v| v.as_object()) {
        let mut parts = Vec::new();
        for (k, v) in rc {
            if k == "notes" {
                continue;
            }
            if let Some(b) = v.as_bool() {
                parts.push(format!("{k}={}", if b { "有" } else { "无" }));
            }
        }
        if !parts.is_empty() {
            lines.push(format!("角色覆盖：{}", parts.join(" · ")));
        }
    }
    if let Some(ok) = card.get("trait_stability_ok").and_then(|v| v.as_bool()) {
        lines.push(format!(
            "特征稳定性：{}",
            if ok { "通过" } else { "未通过" }
        ));
    }
    if let Some(types) = card.get("support_types_used").and_then(|v| v.as_array()) {
        let items: Vec<&str> = types.iter().filter_map(|x| x.as_str()).collect();
        if !items.is_empty() {
            lines.push(format!("配角类型：{}", items.join("、")));
        }
    }
    if let Some(tension) = card.get("tension_used").and_then(|v| v.as_array()) {
        let items: Vec<&str> = tension.iter().filter_map(|x| x.as_str()).collect();
        if !items.is_empty() {
            lines.push(format!("张力：{}", items.join("、")));
        }
    }
    if let Some(ok) = card.get("prompt_ok").and_then(|v| v.as_bool()) {
        lines.push(format!("prompt 可用：{}", if ok { "是" } else { "否" }));
    }
    // 结构卡标题类字段（大纲）
    if let Some(title) = card.get("title").and_then(|v| v.as_str()) {
        if !title.is_empty() {
            lines.push(format!("卡标题：{title}"));
        }
    }
    if lines.is_empty() {
        // 最后手段：pretty 截尾，仍避免单行墙
        let pretty = serde_json::to_string_pretty(card).unwrap_or_default();
        return pretty.lines().take(12).collect::<Vec<_>>().join("\n");
    }
    lines.into_iter().take(12).collect::<Vec<_>>().join("\n")
}

pub(super) fn json_string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|i| i.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    s.chars().take(max).collect::<String>() + "…"
}

pub(super) fn check_cancel(cancel: Option<&Arc<AtomicBool>>) -> Result<(), EvolutionError> {
    if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
        Err(EvolutionError::Message("已取消提取".into()))
    } else {
        Ok(())
    }
}

pub(super) fn prepare_run_dir(
    project_root: &Path,
    source: &str,
    kind: CraftExtractKind,
) -> Result<PathBuf, EvolutionError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = Path::new(source)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("novel");
    let safe: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let dir = project_root
        .join(".xujing")
        .join("extractor_runs")
        .join(format!("{stamp}_{}_{safe}", kind.as_str()));
    std::fs::create_dir_all(dir.join("chunks"))
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    std::fs::create_dir_all(dir.join("partial"))
        .map_err(|e| EvolutionError::Message(format!("创建 partial 目录失败：{e}")))?;
    std::fs::create_dir_all(dir.join("audit"))
        .map_err(|e| EvolutionError::Message(format!("创建 audit 目录失败：{e}")))?;
    Ok(dir)
}

pub(super) fn write_json(path: PathBuf, value: &Value) -> Result<(), EvolutionError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| EvolutionError::Message(format!("创建目录失败：{e}")))?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| EvolutionError::Message(format!("JSON 序列化失败：{e}")))?;
    std::fs::write(&path, text)
        .map_err(|e| EvolutionError::Message(format!("写入 {} 失败：{e}", path.display())))
}

pub(super) fn default_templates_dir() -> Option<PathBuf> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    [
        Some(from_manifest),
        Some(PathBuf::from("templates")),
        Some(PathBuf::from("../templates")),
        xujing_assets::templates_dir(),
    ]
    .into_iter()
    .flatten()
    .find(|p| p.is_dir())
}

/// 根据 checkpoint.kind 或 run 目录名解析提取器种类。
pub fn resolve_extract_kind_from_run(run_dir: &Path) -> CraftExtractKind {
    if let Ok(Some(cp)) = load_checkpoint(run_dir) {
        if !cp.kind.trim().is_empty() {
            if let Some(k) = CraftExtractKind::parse(&cp.kind) {
                return k;
            }
        }
    }
    let name = run_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if name.starts_with("pe_") || name.contains("paragraph_effect") {
        CraftExtractKind::ParagraphEffect
    } else if name.starts_with("co_") || name.contains("chapter_outline") {
        CraftExtractKind::ChapterOutline
    } else if name.starts_with("wv_") || name.contains("worldview") {
        CraftExtractKind::Worldview
    } else if name.starts_with("cc_") || name.contains("character_case") {
        CraftExtractKind::CharacterCase
    } else if name.starts_with("sdc_") || name.contains("shuangdian_case") {
        CraftExtractKind::ShuangdianCase
    } else if name.starts_with("vo_") || name.contains("volume_outline") {
        CraftExtractKind::VolumeOutline
    } else if name.starts_with("wsg_") || name.contains("writing_style_case") {
        CraftExtractKind::WritingStyleCase
    } else if name.starts_with("fh_") || name.contains("foreshadowing") {
        CraftExtractKind::Foreshadowing
    } else if name.starts_with("pl_") || name.contains("plot_loop") {
        CraftExtractKind::PlotLoop
    } else if name.starts_with("all_") {
        // 全量父 run：无对应 CraftExtractKind；调用方应先按前缀分流
        CraftExtractKind::ParagraphEffect
    } else if name.contains("outline_master") {
        CraftExtractKind::OutlineMaster
    } else if name.contains("outline_volume_chapter") {
        CraftExtractKind::OutlineVolumeChapter
    } else if name.contains("outline_beats") {
        CraftExtractKind::OutlineBeats
    } else if name.contains("character") && !name.contains("writing") {
        CraftExtractKind::Character
    } else if name.contains("shuangdian") {
        CraftExtractKind::Shuangdian
    } else if name.contains("custom") {
        CraftExtractKind::Custom
    } else {
        CraftExtractKind::WritingStyle
    }
}

