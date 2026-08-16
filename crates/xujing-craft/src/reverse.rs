//! `/extract reverse`：切段 extract → LLM 合并叠加 → 写 reverse 蓝本表。

use crate::chunk::{chunk_text_with_chapter_limit, ChunkOptions};
use crate::custom::design_extract_schema;
use crate::writing_style::{normalize_extract_source, read_novel_file};
use crate::{
    emit_progress, stream_collect, EvolutionError, EvolutionInput, ExtractProgress,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use xujing_core::ReverseKind;
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 读库快照 + 应用 LLM 合并结果（由 CLI 注入）。
pub trait ReverseWorldMerger: Send + Sync {
    fn snapshot(&self, kind: ReverseKind) -> Result<Value, String>;
    fn apply_merged(
        &self,
        kind: ReverseKind,
        merged: &Value,
    ) -> Result<ReverseChunkMergeReport, String>;
}

#[derive(Debug, Clone, Default)]
pub struct ReverseChunkMergeReport {
    pub applied: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ReverseRunResult {
    pub kind: ReverseKind,
    pub source_path: String,
    pub chunks_analyzed: usize,
    pub chunks_total: usize,
    pub applied_total: usize,
    pub warnings: Vec<String>,
    pub run_dir: PathBuf,
}

pub struct WorldReverseExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl WorldReverseExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }

    pub async fn run_kind(
        &self,
        kind: ReverseKind,
        input: EvolutionInput,
        merger: &dyn ReverseWorldMerger,
    ) -> Result<ReverseRunResult, EvolutionError> {
        let path_str = input
            .path
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
        if kind == ReverseKind::Custom {
            let brief = input.brief.as_deref().unwrap_or("").trim();
            if brief.is_empty() {
                return Err(EvolutionError::Message(
                    "自定义逆向需要意图：请加 --brief \"…\"".into(),
                ));
            }
        }
        let project_root = input
            .project_root
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少 project_root".into()))?;
        let abs = resolve_novel_path(&project_root, &path_str)?;
        let text = read_novel_file(&abs)?;
        let source = normalize_extract_source(Some(&project_root), &path_str);

        let base_overlap = input.overlap_tokens.unwrap_or(2_000);
        let overlap_tokens = if kind == ReverseKind::OutlineVolumeChapter {
            base_overlap.max(8_000)
        } else {
            base_overlap
        };
        let opts = ChunkOptions {
            chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
            overlap_tokens,
            prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
        };
        let (_chapters, chunks) =
            chunk_text_with_chapter_limit(&text, &opts, input.max_chapters);
        let chunk_range = input.chunk_range(chunks.len());
        let analyze_count = chunk_range.len().max(1).min(chunks.len().max(1));

        let run_dir = prepare_run_dir(Path::new(&project_root), kind, &source)?;
        emit_progress(
            &input.progress,
            ExtractProgress::Chunked {
                chapters: 0,
                chunks: analyze_count,
                extract_unit: None,
            },
        );

        let mut applied_total = 0usize;
        let mut warnings = Vec::new();
        let mut last_boundary_notes = String::new();
        let llm = input.chunk_llm();
        let merge_llm = input.llm_for_merge();

        let mut schema_text = String::new();
        if kind == ReverseKind::Custom {
            let brief = input.brief.clone().unwrap_or_default();
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: "自定义逆向 · 定格式".into(),
                },
            );
            let (extract_schema, schema_summary) = design_extract_schema(
                self.provider.as_ref(),
                self.templates.as_ref(),
                llm.clone(),
                "extractor_reverse_custom_schema.jinja",
                FALLBACK_CUSTOM_SCHEMA,
                brief.trim(),
                &source,
                &text,
                &input.progress,
                input.cancel.as_ref(),
                "自定义逆向 · 定格式",
            )
            .await?;
            let _ = std::fs::write(
                run_dir.join("extract_schema.json"),
                serde_json::to_string_pretty(&extract_schema).unwrap_or_default(),
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("自定义逆向 · 格式：{schema_summary}"),
                },
            );
            schema_text =
                serde_json::to_string_pretty(&extract_schema).unwrap_or_else(|_| "{}".into());
        }

        for (idx, chunk) in chunks.iter().enumerate() {
            if idx < chunk_range.start {
                continue;
            }
            if idx >= chunk_range.end {
                break;
            }
            if input
                .cancel
                .as_ref()
                .map(|c| c.load(std::sync::atomic::Ordering::SeqCst))
                .unwrap_or(false)
            {
                return Err(EvolutionError::Message("已取消逆向提取".into()));
            }

            let existing = match merger.snapshot(kind) {
                Ok(v) => v,
                Err(e) => {
                    warnings.push(format!("段{} 读库快照失败：{e}", idx + 1));
                    continue;
                }
            };
            let _ = std::fs::write(
                run_dir.join(format!("chunk_{idx:03}_existing.json")),
                serde_json::to_string_pretty(&existing).unwrap_or_default(),
            );

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "{} · 分析 {}/{}",
                        kind.label(),
                        idx + 1,
                        chunks.len()
                    ),
                },
            );

            let digest_str = match kind {
                ReverseKind::OutlineVolumeChapter => {
                    let d = volume_digest_for_extract(&existing, &last_boundary_notes);
                    serde_json::to_string_pretty(&d).unwrap_or_else(|_| "{}".into())
                }
                ReverseKind::Character => {
                    let d = character_digest_for_extract(&existing);
                    serde_json::to_string_pretty(&d).unwrap_or_else(|_| "{}".into())
                }
                _ => String::new(),
            };
            let style_reference = if kind == ReverseKind::WritingStyle {
                xujing_templates::style_reference_for_extract(Some(Path::new(&project_root)))
            } else {
                String::new()
            };
            let system = render_or_fallback(
                self.templates.as_ref(),
                kind.template_chunk(),
                &json!({
                    "source_path": source,
                    "chunk_index": idx + 1,
                    "chunk_total": chunks.len(),
                    "kind": kind.as_str(),
                    "existing_digest": digest_str,
                    "brief": input.brief.clone().unwrap_or_default(),
                    "extract_schema": schema_text,
                    "style_reference": style_reference,
                }),
                fallback_system(kind),
            );
            let user = build_extract_user(
                kind,
                idx,
                chunks.len(),
                chunk.index,
                &chunk.text,
                &existing,
                &last_boundary_notes,
            );
            let raw = stream_collect(
                self.provider.as_ref(),
                llm.clone(),
                &system,
                &user,
                &input.progress,
                input.cancel.as_ref(),
                kind.label(),
            )
            .await
            .unwrap_or_default();

            let _ = std::fs::write(run_dir.join(format!("chunk_{idx:03}_raw.txt")), &raw);
            let Some(delta) = parse_delta_json(&raw) else {
                warnings.push(format!("段{} extract JSON 解析失败，跳过写库", idx + 1));
                let _ = std::fs::write(
                    run_dir.join(format!("chunk_{idx:03}_delta.json")),
                    "{\"error\":\"parse_failed\"}\n",
                );
                emit_progress(
                    &input.progress,
                    ExtractProgress::Stage {
                        label: format!("{} · 段{} 解析失败跳过", kind.label(), idx + 1),
                    },
                );
                continue;
            };
            let _ = std::fs::write(
                run_dir.join(format!("chunk_{idx:03}_delta.json")),
                serde_json::to_string_pretty(&delta).unwrap_or_default(),
            );

            if !delta_looks_valid(kind, &delta) {
                warnings.push(format!("段{} 结构不完整，跳过入库", idx + 1));
                emit_progress(
                    &input.progress,
                    ExtractProgress::Stage {
                        label: format!("{} · 段{} 跳过", kind.label(), idx + 1),
                    },
                );
                continue;
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("{} · 合并中 {}/{}", kind.label(), idx + 1, chunks.len()),
                },
            );

            let style_reference = if kind == ReverseKind::WritingStyle {
                xujing_templates::style_reference_for_extract(Some(Path::new(&project_root)))
            } else {
                String::new()
            };
            let merge_system = render_or_fallback(
                self.templates.as_ref(),
                kind.template_merge(),
                &json!({
                    "source_path": source,
                    "chunk_index": idx + 1,
                    "chunk_total": chunks.len(),
                    "kind": kind.as_str(),
                    "brief": input.brief.clone().unwrap_or_default(),
                    "extract_schema": schema_text,
                    "style_reference": style_reference,
                }),
                fallback_merge_system(kind),
            );
            let merge_user = format!(
                "【已有（库快照）】\n{}\n\n【本段增量 delta】\n{}\n\n请输出合并后的完整 JSON。",
                serde_json::to_string_pretty(&existing).unwrap_or_else(|_| "{}".into()),
                serde_json::to_string_pretty(&delta).unwrap_or_else(|_| "{}".into()),
            );
            let merge_raw = stream_collect(
                self.provider.as_ref(),
                merge_llm.clone(),
                &merge_system,
                &merge_user,
                &input.progress,
                input.cancel.as_ref(),
                &format!("{} · 合并", kind.label()),
            )
            .await
            .unwrap_or_default();
            let _ = std::fs::write(
                run_dir.join(format!("chunk_{idx:03}_merge_raw.txt")),
                &merge_raw,
            );

            let mut merged = match parse_delta_json(&merge_raw) {
                Some(v) if delta_looks_valid(kind, &v) => v,
                Some(_) | None => {
                    warnings.push(format!("段{} 合并结果无效，跳过写库", idx + 1));
                    emit_progress(
                        &input.progress,
                        ExtractProgress::Stage {
                            label: format!("{} · 段{} 合并跳过", kind.label(), idx + 1),
                        },
                    );
                    continue;
                }
            };
            if kind == ReverseKind::Custom {
                let brief = input.brief.clone().unwrap_or_default();
                if let Some(obj) = merged.as_object_mut() {
                    if !brief.trim().is_empty() {
                        obj.entry("brief".to_string())
                            .or_insert_with(|| json!(brief));
                    }
                    obj.entry("scope_json".to_string()).or_insert_with(|| {
                        json!(serde_json::to_string(&json!({
                            "max_chapters": input.max_chapters,
                            "max_chunks": input.max_chunks,
                        }))
                        .unwrap_or_else(|_| "{}".into()))
                    });
                }
            }
            let _ = std::fs::write(
                run_dir.join(format!("chunk_{idx:03}_merged.json")),
                serde_json::to_string_pretty(&merged).unwrap_or_default(),
            );

            if let Some(notes) = merged.get("boundary_notes").and_then(|v| v.as_str()) {
                last_boundary_notes = notes.trim().to_string();
            } else if let Some(notes) = delta.get("boundary_notes").and_then(|v| v.as_str()) {
                last_boundary_notes = notes.trim().to_string();
            }

            match merger.apply_merged(kind, &merged) {
                Ok(rep) => {
                    applied_total += rep.applied;
                    for w in rep.warnings {
                        warnings.push(format!("段{}: {w}", idx + 1));
                    }
                    emit_progress(
                        &input.progress,
                        ExtractProgress::Stage {
                            label: format!(
                                "{} · 段{} 已写回 applied={}",
                                kind.label(),
                                idx + 1,
                                rep.applied
                            ),
                        },
                    );
                }
                Err(e) => {
                    warnings.push(format!("段{} 写库失败：{e}", idx + 1));
                }
            }
        }

        Ok(ReverseRunResult {
            kind,
            source_path: source,
            chunks_analyzed: analyze_count,
            chunks_total: chunks.len(),
            applied_total,
            warnings,
            run_dir,
        })
    }
}

/// 压缩已有卷清单，供 extract 续卷。
pub fn volume_digest_for_extract(existing: &Value, boundary_notes: &str) -> Value {
    let vols = existing
        .get("volumes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut items = Vec::new();
    for v in vols {
        let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let volume_no = v.get("volume_no").and_then(|x| x.as_i64()).unwrap_or(0);
        let complete = infer_volume_complete(&v, boundary_notes);
        let last_stage = v
            .get("structure_json")
            .and_then(|s| s.as_array())
            .and_then(|a| a.last())
            .map(|s| {
                format!(
                    "{}: {}",
                    s.get("title").and_then(|t| t.as_str()).unwrap_or(""),
                    s.get("summary")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .chars()
                        .take(80)
                        .collect::<String>()
                )
            })
            .unwrap_or_default();
        items.push(json!({
            "volume_no": volume_no,
            "title": title,
            "complete": complete,
            "last_stage": last_stage,
        }));
    }
    json!({
        "volumes": items,
        "max_volume_no": items
            .iter()
            .filter_map(|x| x.get("volume_no").and_then(|n| n.as_i64()))
            .max()
            .unwrap_or(0),
        "boundary_notes": boundary_notes,
        "incomplete_titles": items
            .iter()
            .filter(|x| x.get("complete").and_then(|c| c.as_bool()) == Some(false))
            .filter_map(|x| x.get("title").and_then(|t| t.as_str()).map(|s| s.to_string()))
            .collect::<Vec<_>>(),
    })
}

fn infer_volume_complete(v: &Value, boundary_notes: &str) -> bool {
    if let Some(c) = v.get("complete").and_then(|x| x.as_bool()) {
        return c;
    }
    if let Some(meta) = v.get("meta_json") {
        if let Some(c) = meta.get("complete").and_then(|x| x.as_bool()) {
            return c;
        }
        if let Some(s) = meta.as_str() {
            if let Ok(m) = serde_json::from_str::<Value>(s) {
                if let Some(c) = m.get("complete").and_then(|x| x.as_bool()) {
                    return c;
                }
            }
        }
    }
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
    let residual = ["初入", "终局", "结尾", "未完", "开幕", "收束前"]
        .iter()
        .any(|k| title.contains(k));
    if residual {
        return false;
    }
    if !boundary_notes.is_empty()
        && !title.is_empty()
        && boundary_notes.contains(title)
        && (boundary_notes.contains("未完")
            || boundary_notes.contains("尚未结束")
            || boundary_notes.contains("待后续"))
    {
        return false;
    }
    true
}

/// 压缩已有人物清单，供 extract 别名归并。
pub fn character_digest_for_extract(existing: &Value) -> Value {
    let chars = existing
        .get("characters")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut items = Vec::new();
    for c in chars {
        let name = c.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let tier = c
            .get("tier")
            .or_else(|| c.get("role_type"))
            .and_then(|x| x.as_str())
            .unwrap_or("extra")
            .to_string();
        let aliases = c
            .get("aliases")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let desc = c
            .get("description")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .chars()
            .take(60)
            .collect::<String>();
        items.push(json!({
            "name": name,
            "tier": tier,
            "aliases": aliases,
            "description_brief": desc,
        }));
    }
    json!({ "characters": items, "count": items.len() })
}

fn build_extract_user(
    kind: ReverseKind,
    idx: usize,
    chunk_total: usize,
    chunk_index: usize,
    text: &str,
    existing: &Value,
    boundary_notes: &str,
) -> String {
    let mut out = format!(
        "【段 {}/{} · index={}】\n",
        idx + 1,
        chunk_total,
        chunk_index
    );
    if kind == ReverseKind::OutlineVolumeChapter {
        let digest = volume_digest_for_extract(existing, boundary_notes);
        out.push_str("【蓝本已有卷清单（须先续 incomplete，再开新卷；volume_no 沿用或 max+1）】\n");
        out.push_str(&serde_json::to_string_pretty(&digest).unwrap_or_else(|_| "{}".into()));
        out.push_str("\n\n");
    }
    if kind == ReverseKind::Character {
        let digest = character_digest_for_extract(existing);
        out.push_str("【蓝本已有人物（同人别名须归到 canonical name；本段新人再新增）】\n");
        out.push_str(&serde_json::to_string_pretty(&digest).unwrap_or_else(|_| "{}".into()));
        out.push_str("\n\n");
    }
    out.push_str("<<<\n");
    out.push_str(text);
    out.push_str("\n>>>");
    out
}

fn is_placeholder_character_name(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() {
        return true;
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() < 2 || chars[0] != '角' || chars[1] != '色' {
        return false;
    }
    chars[2..].iter().all(|c| c.is_ascii_digit())
}

fn delta_looks_valid(kind: ReverseKind, delta: &Value) -> bool {
    match kind {
        ReverseKind::WritingStyle => {
            delta
                .get("content")
                .and_then(|v| v.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
                || delta.get("meta_json").map(|v| !v.is_null()).unwrap_or(false)
        }
        ReverseKind::OutlineMaster => {
            delta.get("master").is_some()
                || delta.get("theme").is_some()
                || delta.get("one_liner").is_some()
                || delta.get("conflict_primary").is_some()
        }
        ReverseKind::OutlineVolumeChapter => delta
            .get("volumes")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        ReverseKind::OutlineBeats => delta
            .get("beats")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        ReverseKind::Character => {
            let Some(arr) = delta.get("characters").and_then(|v| v.as_array()) else {
                return false;
            };
            if arr.is_empty() {
                return false;
            }
            // 全是「角色N」占位则视为无效
            !arr.iter().all(|c| {
                c.get("name")
                    .and_then(|n| n.as_str())
                    .map(is_placeholder_character_name)
                    .unwrap_or(true)
            })
        }
        ReverseKind::Shuangdian => {
            let catalog_ok = delta
                .get("catalog")
                .and_then(|v| v.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            catalog_ok
                || delta.get("volumes").is_some()
                || delta.get("chapters").is_some()
                || delta.get("volume_shuangdian").is_some()
                || delta.get("chapter_shuangdian").is_some()
                || delta
                    .get("overview")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
        }
        ReverseKind::Custom => {
            delta.get("summary").is_some()
                || delta.get("findings").is_some()
                || delta.get("examples").is_some()
                || delta.get("prompt_block").is_some()
                || delta.get("notes").is_some()
                || !delta.as_object().map(|o| o.is_empty()).unwrap_or(true)
        }
    }
}

fn parse_delta_json(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let json_str = extract_json_object(trimmed).unwrap_or(trimmed);
    if let Ok(v) = serde_json::from_str::<Value>(json_str) {
        return Some(v);
    }
    let repaired = repair_json_loose(json_str);
    serde_json::from_str(&repaired).ok()
}

/// 轻量修复：字符串内裸引号 →「」交替；去掉对象/数组尾逗号。
fn repair_json_loose(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut flip_corner = false;
    while i < chars.len() {
        let c = chars[i];
        if !in_string {
            if c == '"' {
                in_string = true;
                flip_corner = false;
                out.push(c);
            } else {
                out.push(c);
            }
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '"' {
            let next_sig = chars[i + 1..]
                .iter()
                .copied()
                .find(|x| !x.is_whitespace());
            let is_end = matches!(next_sig, None | Some(',' | '}' | ']' | ':'));
            if is_end {
                in_string = false;
                out.push('"');
            } else {
                out.push(if flip_corner { '」' } else { '「' });
                flip_corner = !flip_corner;
            }
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    // 尾逗号：,} / ,]
    let mut cleaned = String::with_capacity(out.len());
    let oc: Vec<char> = out.chars().collect();
    let mut j = 0usize;
    while j < oc.len() {
        if oc[j] == ',' {
            let next_sig = oc[j + 1..].iter().copied().find(|x| !x.is_whitespace());
            if matches!(next_sig, Some('}' | ']')) {
                j += 1;
                continue;
            }
        }
        cleaned.push(oc[j]);
        j += 1;
    }
    cleaned
}

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end > start {
        Some(&s[start..=end])
    } else {
        None
    }
}

/// 仅测试用：构造占位 delta（生产路径 parse 失败时跳过写库，不用此函数）。
#[cfg(test)]
#[allow(dead_code)]
fn fallback_delta(kind: ReverseKind, idx: usize) -> Value {
    match kind {
        ReverseKind::WritingStyle => json!({
            "title": "本书文风",
            "content": format!("（段{}占位：模型未返回有效 JSON）", idx + 1),
            "meta_json": {}
        }),
        ReverseKind::OutlineMaster => json!({
            "title": "逆向大纲",
            "one_liner": "占位总纲",
            "master": {
                "theme": "成长",
                "conflict_primary": "主角与旧秩序的冲突",
                "conflict_secondary_json": [],
                "development_arc": "从弱势到站稳脚跟",
                "structure_json": [
                    {"stage_no": 1, "title": "开端", "summary": "开端"},
                    {"stage_no": 2, "title": "发展", "summary": "发展"},
                    {"stage_no": 3, "title": "收束", "summary": "收束"}
                ],
                "ending_detail": "达成目标"
            }
        }),
        ReverseKind::OutlineVolumeChapter => json!({
            "volumes": [{
                "volume_no": 1,
                "title": "第一卷",
                "theme": "立人设",
                "role_in_book": "开篇定调",
                "core_conflict": "主线",
                "development_arc": "从入局到站稳",
                "structure_json": [{"stage_no": 1, "title": "入局", "summary": "主线"}],
                "cast_json": [],
                "shuangdian_json": [],
                "foreshadow_json": [],
                "complete": false
            }],
            "boundary_notes": "占位：模型未返回有效 JSON，本卷未完"
        }),
        ReverseKind::OutlineBeats => json!({
            "beats": [{
                "chapter_no": (idx + 1) as i64,
                "beat_no": 1,
                "function": "开场",
                "summary": "占位 beat",
                "emotion": "",
                "pace": "中",
                "cause": null,
                "conflict": null
            }],
            "hard_rules": [],
            "causal_chain": [],
            "foreshadows": [],
            "terms": [],
            "tone_channels": { "system_text": null, "character_inner": null },
            "chapters": []
        }),
        ReverseKind::Character => json!({
            "characters": [{
                "name": format!("角色{}", idx + 1),
                "tier": "extra",
                "role_in_story": "本段出现",
                "relation_to_protagonist": "未知"
            }]
        }),
        ReverseKind::Shuangdian => json!({
            "overview": "本段有推进类节奏点",
            "catalog": [{
                "type": "推进",
                "frequency": 1,
                "density": "低",
                "examples": ["本段节奏点"],
                "pattern": "本段",
                "mode": "小高潮"
            }],
            "volumes": [{
                "volume_no": 1,
                "items": [{
                    "type": "推进",
                    "frequency": 1,
                    "density": "低",
                    "examples": ["本段节奏点"],
                    "pattern": "本段",
                    "mode": "小高潮"
                }]
            }],
            "chapters": [{
                "chapter_no": (idx + 1) as i64,
                "shuangdian": "本段节奏点"
            }]
        }),
        ReverseKind::Custom => json!({
            "summary": format!("段{}占位", idx + 1),
            "findings": [],
            "examples": []
        }),
    }
}

fn fallback_system(kind: ReverseKind) -> &'static str {
    match kind {
        ReverseKind::WritingStyle => {
            "你是网文文风逆向器。结果写入 reverse 蓝本表（writing_style），不写世界 lore / 技法表。只输出一个合法 JSON：{title, content, meta_json}。title 固定「本书文风」；content 为本段文风观察；meta_json 为结构化键值。禁止 markdown 围栏。"
        }
        ReverseKind::OutlineMaster => {
            "你是总纲逆向器。结果写入 reverse 蓝本表（outline_master），不写世界 outline_master。只输出一个合法 JSON：{title, one_liner, master:{theme,conflict_primary,conflict_secondary_json,development_arc,structure_json,ending_detail,…}}。structure_json 按时间线/stage_no 有序；不限段数；禁止 act1–3。禁止 markdown 围栏。"
        }
        ReverseKind::OutlineVolumeChapter => {
            "你是卷纲逆向器。结果写入 reverse 蓝本表（outline_volume_chapter），不写世界卷纲。只输出一个合法 JSON：{volumes:[{volume_no,title,theme,role_in_book,core_conflict,development_arc,structure_json,cast_json,shuangdian_json,foreshadow_json,complete}], boundary_notes}。先续蓝本未完卷再开新卷；volume_no 沿用或 max+1；禁止 chapters；未完则 complete=false；volumes 按 volume_no 升序。禁止 markdown 围栏。"
        }
        ReverseKind::OutlineBeats => {
            "你是细纲逆向器。结果写入 reverse 蓝本表（outline_beats），不写世界细纲。信息保真：专名/数值原样；原文缺省填 null+note，禁止自造。只输出一个合法 JSON：{beats:[{chapter_no,beat_no,function,summary,emotion,pace,cause,conflict}], hard_rules:[{rule,value,first_seen_at,verify,note?}], causal_chain:[{effect,causes,revealed_at}], foreshadows:[{item,planted_at,hint}], terms:[{name,kind}], tone_channels:{system_text,character_inner}, chapters?:[{chapter_no,volume_no,title,core_event,emotion_arc,ending_hook}]}。beats 按 chapter_no+beat_no 升序；ending_hook 须具体对象。禁止 markdown 围栏。"
        }
        ReverseKind::Character => {
            "你是人物逆向器。结果写入 reverse 蓝本表（character），不写世界 characters。只输出一个合法 JSON：{characters:[{name,tier,role,description,role_in_story,relation_to_protagonist,appearance,voice,drive,trauma,growth_arc,aliases}], relationships:[{from_name,to_name,relation_type,description}]}。对照蓝本 digest 归并别名；字符串禁用 ASCII 裸引号改用「」；禁止角色N占位。禁止 markdown 围栏。"
        }
        ReverseKind::Shuangdian => {
            "你是爽点逆向器。结果写入 reverse 蓝本表（shuangdian），不写世界/技法爽点表。只输出一个合法 JSON：{overview, catalog:[{type,frequency,density,examples,pattern,mode}], volumes, chapters}。先 overview 归纳类型，再 catalog 穷尽本段有证据的类型（禁止只挑3条）；frequency=可点数，density=频率评价，examples=出现情况短列举。禁止 markdown 围栏。"
        }
        ReverseKind::Custom => {
            "你是自定义逆向器。按约定格式输出宽松 JSON。写入 reverse_custom。禁止 markdown 围栏。"
        }
    }
}

const FALLBACK_CUSTOM_SCHEMA: &str = r#"你是虚静自定义逆向格式设计师。按意图与抽样约定 JSON 字段（title/fields[{name,label,hint}]/notes）。
只输出合法 JSON；禁止既有逆向强制 schema；宁少勿滥。"#;

fn fallback_merge_system(kind: ReverseKind) -> &'static str {
    match kind {
        ReverseKind::WritingStyle => {
            "你是文风蓝本合并器。输入 existing（蓝本快照）与 delta（本段）。只输出与 extract 同 schema 的完整 JSON：{title, content, meta_json}。写入 reverse，不写世界表。保留已有、并入新增、去重叠加；禁止无依据删改与 markdown 围栏。"
        }
        ReverseKind::OutlineMaster => {
            "你是总纲蓝本合并器。输入 existing 与 delta。只输出完整 JSON：{title, one_liner, master:{theme,conflict_primary,development_arc,structure_json,…}}。写入 reverse；structure_json 按 stage_no/时间线重排对齐；保留已有、并入新增；禁止 act1–3、无依据删改与 markdown 围栏。"
        }
        ReverseKind::OutlineVolumeChapter => {
            "你是卷纲蓝本合并器。输入 existing 与 delta。只输出完整 JSON：{volumes:[…], boundary_notes}。写入 reverse。按 title（短名）合并而非本段 volume_no；合并后按叙事顺序重编号 1..n；拼接 structure/cast；未完+续写则 complete=true；消费 boundary_notes；忽略 chapters；禁止丢卷、无依据删改与 markdown 围栏。"
        }
        ReverseKind::OutlineBeats => {
            "你是细纲蓝本合并器。输入 existing 与 delta。只输出完整 JSON（与 extract 同 schema）：{beats,hard_rules,causal_chain,foreshadows,terms,tone_channels,chapters}。写入 reverse。beats 按 chapter_no+beat_no 去重升序；hard_rules/terms/foreshadows 按键去重，数值冲突并列并 verify=冲突；causal_chain causes 并集；禁止无依据删改与 markdown 围栏。"
        }
        ReverseKind::Character => {
            "你是人物蓝本合并器。输入 existing 与 delta。只输出完整 JSON（含 appearance/voice/drive/trauma/growth_arc/aliases）。写入 reverse。按 canonical name+aliases 合并；保留已有非空深字段并入新增；禁止角色N占位、无依据删改与 markdown 围栏。"
        }
        ReverseKind::Shuangdian => {
            "你是爽点蓝本合并器。输入 existing 与 delta。只输出完整 JSON：{overview, catalog:[{type,frequency,density,examples,pattern,mode}], volumes, chapters}。写入 reverse。catalog 按 type 合并、frequency 累加、examples 去重追加；禁止无依据删类型；数组按编号升序。禁止 markdown 围栏。"
        }
        ReverseKind::Custom => {
            "你是自定义逆向合并器。输入 existing 与 delta。只输出宽松完整 JSON（summary/findings/examples/prompt_block 可选）。写入 reverse_custom；保留已有、并入新增；禁止强制既有逆向 schema 与 markdown 围栏。"
        }
    }
}

fn render_or_fallback(
    templates: Option<&TemplateEngine>,
    name: &str,
    ctx: &Value,
    fallback: &str,
) -> String {
    if let Some(eng) = templates {
        if let Ok(s) = eng.render(name, ctx) {
            return s;
        }
    }
    fallback.to_string()
}

fn resolve_novel_path(project_root: &str, path_str: &str) -> Result<PathBuf, EvolutionError> {
    let p = PathBuf::from(path_str);
    if p.is_absolute() && p.is_file() {
        return Ok(p);
    }
    let cand = Path::new(project_root).join(path_str);
    if cand.is_file() {
        return Ok(cand);
    }
    Err(EvolutionError::Message(format!(
        "找不到小说文件：{path_str}"
    )))
}

fn prepare_run_dir(
    project_root: &Path,
    kind: ReverseKind,
    source: &str,
) -> Result<PathBuf, EvolutionError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let safe: String = source
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(32)
        .collect();
    let dir = project_root
        .join(".xujing")
        .join("extractor_runs")
        .join(format!("reverse_{}_{safe}_{stamp}", kind.as_str()));
    std::fs::create_dir_all(&dir).map_err(|e| EvolutionError::Message(e.to_string()))?;
    Ok(dir)
}

fn default_templates_dir() -> Option<PathBuf> {
    let candidates = [
        Some(PathBuf::from("templates")),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("templates")),
        xujing_assets::templates_dir(),
    ];
    candidates.into_iter().flatten().find(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_delta_strips_fence() {
        let raw = "```json\n{\"title\":\"本书文风\",\"content\":\"短句\",\"meta_json\":{}}\n```";
        let v = parse_delta_json(raw).unwrap();
        assert_eq!(v.get("title").and_then(|x| x.as_str()), Some("本书文风"));
    }

    #[test]
    fn merge_fallback_mentions_title_merge() {
        let s = fallback_merge_system(ReverseKind::OutlineVolumeChapter);
        assert!(s.contains("volumes"));
        assert!(s.contains("按 title"));
        assert!(s.contains("无依据删改"));
    }

    #[test]
    fn volume_digest_lists_incomplete() {
        let existing = json!({
            "volumes": [
                {"volume_no": 1, "title": "疗养院", "complete": true, "structure_json": [{"title":"尾","summary":"通关"}]},
                {"volume_no": 2, "title": "金典社区", "complete": false, "structure_json": [{"title":"初探","summary":"入局"}]}
            ]
        });
        let dig = volume_digest_for_extract(&existing, "金典社区尚未结束");
        assert_eq!(dig["max_volume_no"], 2);
        let incomplete = dig["incomplete_titles"].as_array().unwrap();
        assert!(incomplete.iter().any(|t| t.as_str() == Some("金典社区")));
        let user = build_extract_user(
            ReverseKind::OutlineVolumeChapter,
            0,
            3,
            0,
            "正文",
            &existing,
            "金典社区尚未结束",
        );
        assert!(user.contains("金典社区"));
        assert!(user.contains("蓝本已有卷清单"));
    }

    #[test]
    fn parse_repairs_naked_quotes_in_string() {
        let raw = r#"{
  "characters": [
    {
      "name": "鱼含秀",
      "tier": "support",
      "role_in_story": "提供关于 " 普通人/弱者 " 在死亡游戏中的挣扎视角"
    },
    {
      "name": "江歧",
      "tier": "support"
    }
  ]
}"#;
        let v = parse_delta_json(raw).expect("should repair and parse");
        let names: Vec<_> = v["characters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c.get("name").and_then(|n| n.as_str()))
            .collect();
        assert!(names.contains(&"江歧"));
        assert!(names.contains(&"鱼含秀"));
    }

    #[test]
    fn character_digest_and_user_include_names() {
        let existing = json!({
            "characters": [
                {"name": "银苏", "tier": "protagonist", "description": "主角疯批", "aliases": ["苏悯人"]}
            ]
        });
        let dig = character_digest_for_extract(&existing);
        assert_eq!(dig["count"], 1);
        let user = build_extract_user(ReverseKind::Character, 0, 2, 0, "正文", &existing, "");
        assert!(user.contains("银苏"));
        assert!(user.contains("蓝本已有人物"));
    }

    #[test]
    fn placeholder_character_delta_invalid() {
        let d = json!({"characters":[{"name":"角色2","tier":"extra"}]});
        assert!(!delta_looks_valid(ReverseKind::Character, &d));
        assert!(is_placeholder_character_name("角色2"));
        assert!(!is_placeholder_character_name("银苏"));
    }

    #[test]
    fn template_merge_names() {
        assert!(ReverseKind::WritingStyle
            .template_merge()
            .contains("writing_style_merge"));
        assert!(ReverseKind::Character
            .template_merge()
            .contains("character_merge"));
    }

    #[test]
    fn infer_complete_from_residual_title() {
        let v = json!({"title": "筑梦公司（第三周期·终局）", "structure_json": []});
        assert!(!infer_volume_complete(&v, ""));
    }
}
