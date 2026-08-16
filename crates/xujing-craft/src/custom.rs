//! 自定义技法 / 自定义逆向提取：无强制 schema，按 brief 意图分析。

use crate::chunk::{chunk_text_with_chapter_limit, ChunkOptions};
use crate::writing_style::{
    normalize_extract_source, read_novel_file, StyleAuditReport, WritingStyleExtractResult,
};
use crate::{
    emit_progress, stream_collect, EvolutionError, EvolutionInput, EvolutionStrategy,
    ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use xujing_core::{CraftExtractKind, CraftProfileRow, PendingCraftUpdate};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 自定义技法提取器 → crafts_custom（无强制字段 / 无抽样审计）。
pub struct CustomCraftExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl CustomCraftExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for CustomCraftExtractor {
    fn name(&self) -> &str {
        CraftExtractKind::Custom.strategy_name()
    }

    async fn run(&self, input: EvolutionInput) -> Result<PendingCraftUpdate, EvolutionError> {
        Ok(self.run_full(input).await?.pending)
    }
}

impl CustomCraftExtractor {
    pub async fn run_full(
        &self,
        input: EvolutionInput,
    ) -> Result<WritingStyleExtractResult, EvolutionError> {
        let path_str = input
            .path
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
        let project_root = input.project_root.clone();
        let abs = resolve_novel_path(project_root.as_deref(), &path_str)?;
        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_file(&abs)?
        };
        let source = normalize_extract_source(project_root.as_deref(), &path_str);
        let brief = input.brief.clone().unwrap_or_default();
        let brief_trim = brief.trim().to_string();
        if brief_trim.is_empty() {
            return Err(EvolutionError::Message(
                "自定义提取需要意图：请加 --brief \"…\" 或在 Goal 中写清要提取什么".into(),
            ));
        }

        let opts = ChunkOptions {
            chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
            overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
            prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
        };
        let (chapters, chunks) =
            chunk_text_with_chapter_limit(&text, &opts, input.max_chapters);
        if chunks.is_empty() {
            return Err(EvolutionError::Message("切段结果为空".into()));
        }
        let chunk_range = input.chunk_range(chunks.len());
        let analyze_count = chunk_range.len().max(1);
        let run_dir = project_root
            .as_ref()
            .map(|root| prepare_run_dir(Path::new(root), &source))
            .transpose()?;

        emit_progress(
            &input.progress,
            ExtractProgress::Chunked {
                chapters: chapters.len(),
                chunks: analyze_count,
                extract_unit: None,
            },
        );

        let llm = input.chunk_llm();
        let merge_llm = input.llm_for_merge();

        emit_progress(
            &input.progress,
            ExtractProgress::Stage {
                label: "自定义技法 · 定格式".into(),
            },
        );
        let (extract_schema, schema_summary) = design_extract_schema(
            self.provider.as_ref(),
            self.templates.as_ref(),
            llm.clone(),
            "extractor_custom_schema.jinja",
            FALLBACK_SCHEMA,
            &brief_trim,
            &source,
            &text,
            &input.progress,
            input.cancel.as_ref(),
            "自定义技法 · 定格式",
        )
        .await?;
        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("extract_schema.json"),
                serde_json::to_string_pretty(&extract_schema).unwrap_or_default(),
            );
        }
        emit_progress(
            &input.progress,
            ExtractProgress::Stage {
                label: format!("自定义技法 · 格式：{schema_summary}"),
            },
        );
        let schema_text =
            serde_json::to_string_pretty(&extract_schema).unwrap_or_else(|_| "{}".into());

        let mut partials: Vec<Value> = Vec::new();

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
                return Err(EvolutionError::Message("已取消提取".into()));
            }
            emit_progress(
                &input.progress,
                ExtractProgress::Analyzing {
                    index: idx + 1,
                    total: chunks.len(),
                },
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("自定义技法 · 分析 {}/{}", idx + 1, chunks.len()),
                },
            );

            let system = render_or_fallback(
                self.templates.as_ref(),
                "extractor_custom_chunk.jinja",
                &json!({
                    "brief": brief_trim,
                    "extract_schema": schema_text,
                    "source_path": source,
                    "chunk_index": idx,
                    "chunk_total": chunks.len(),
                    "approx_tokens": chunk.approx_tokens,
                    "chunk_text": chunk.text,
                }),
                FALLBACK_CHUNK,
            );
            let user = format!(
                "意图：{brief_trim}\n格式约定：\n{schema_text}\n来源：{source}\n段 {}/{}（约 {} tokens）\n---\n{}\n---\n只输出合法 JSON。",
                idx + 1,
                chunks.len(),
                chunk.approx_tokens,
                chunk.text
            );
            let raw = stream_collect(
                self.provider.as_ref(),
                llm.clone(),
                &system,
                &user,
                &input.progress,
                input.cancel.as_ref(),
                "自定义技法",
            )
            .await
            .unwrap_or_default();
            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(dir.join(format!("chunk_{idx:03}_raw.txt")), &raw);
            }
            if let Some(v) = parse_loose_json(&raw) {
                if let Some(ref dir) = run_dir {
                    let _ = std::fs::write(
                        dir.join(format!("chunk_{idx:03}_partial.json")),
                        serde_json::to_string_pretty(&v).unwrap_or_default(),
                    );
                }
                partials.push(v);
            }
        }

        if partials.is_empty() {
            return Err(EvolutionError::Message(
                "各段均未解析出 JSON，请重试或缩小范围".into(),
            ));
        }

        emit_progress(&input.progress, ExtractProgress::Merging);
        emit_progress(
            &input.progress,
            ExtractProgress::Stage {
                label: "自定义技法 · 合并".into(),
            },
        );

        let merge_system = render_or_fallback(
            self.templates.as_ref(),
            "extractor_custom_merge.jinja",
            &json!({
                "brief": brief_trim,
                "extract_schema": schema_text,
                "source_path": source,
                "partials_json": serde_json::to_string_pretty(&partials).unwrap_or_else(|_| "[]".into()),
            }),
            FALLBACK_MERGE,
        );
        let merge_user = format!(
            "意图：{brief_trim}\n格式约定：\n{schema_text}\n分段结果：\n{}\n\n请合并为一份符合约定的 JSON。",
            serde_json::to_string_pretty(&partials).unwrap_or_else(|_| "[]".into())
        );
        let merge_raw = stream_collect(
            self.provider.as_ref(),
            merge_llm,
            &merge_system,
            &merge_user,
            &input.progress,
            input.cancel.as_ref(),
            "自定义技法 · 合并",
        )
        .await
        .unwrap_or_default();
        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(dir.join("merge_raw.txt"), &merge_raw);
        }

        let mut profile = parse_loose_json(&merge_raw).unwrap_or_else(|| {
            json!({
                "summary": brief_trim,
                "findings": partials,
                "prompt_block": brief_trim,
            })
        });
        if let Some(obj) = profile.as_object_mut() {
            obj.insert("extract_schema".into(), extract_schema.clone());
        }
        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("custom_profile.json"),
                serde_json::to_string_pretty(&profile).unwrap_or_default(),
            );
        }

        let prompt_block = profile
            .get("prompt_block")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                profile
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| brief_trim.clone());

        let title = custom_title(&brief_trim, &source);
        let scope_json = serde_json::to_string(&json!({
            "max_chapters": input.max_chapters,
            "max_chunks": input.max_chunks,
        }))
        .unwrap_or_else(|_| "{}".into());

        let row = CraftProfileRow {
            title: title.clone(),
            source_path: source.clone(),
            // 借位：one_liner=scope_json；style_path=brief
            one_liner: scope_json,
            style_path: brief_trim.clone(),
            prompt_block: prompt_block.clone(),
            profile_json: serde_json::to_string_pretty(&profile)
                .unwrap_or_else(|_| "{}".into()),
            ..Default::default()
        };
        let pending = PendingCraftUpdate::new(CraftExtractKind::Custom, row, source.clone());

        let audit = StyleAuditReport {
            chapter_title: title,
            overall: 1.0,
            suggest_pass: true,
            scores: json!({}),
            hard_fails: Vec::new(),
            strengths: vec!["自定义提取无强制审计".into()],
            fix_actions: Vec::new(),
            comment: format!("意图：{brief_trim} · 格式：{schema_summary}"),
            generated_preview: prompt_block.chars().take(200).collect(),
            outline_summary: String::new(),
        };

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("pending_craft.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
        }

        Ok(WritingStyleExtractResult {
            pending,
            profile,
            audit,
            run_dir,
            sample_chapter_title: String::new(),
            sample_chapter_text: String::new(),
        })
    }
}

/// 自定义标题：brief 前 40 字，空则用 source。
pub fn custom_title(brief: &str, source: &str) -> String {
    let t: String = brief.chars().take(40).collect();
    if t.trim().is_empty() {
        source.to_string()
    } else {
        t
    }
}

/// 先 LLM 定提取格式，再切段抽取。返回 (schema JSON, 短摘要给人读)。
pub async fn design_extract_schema(
    provider: &dyn LlmProvider,
    templates: Option<&TemplateEngine>,
    llm: crate::strategy::StageLlm,
    template_name: &str,
    fallback: &str,
    brief: &str,
    source_path: &str,
    novel_text: &str,
    progress: &Option<tokio::sync::mpsc::UnboundedSender<ExtractProgress>>,
    cancel: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
    stage_label: &str,
) -> Result<(Value, String), EvolutionError> {
    let sample: String = novel_text.chars().take(6000).collect();
    let system = render_or_fallback(
        templates,
        template_name,
        &json!({
            "brief": brief,
            "source_path": source_path,
            "sample_text": sample,
        }),
        fallback,
    );
    let user = format!(
        "意图：{brief}\n来源：{source_path}\n抽样：\n---\n{sample}\n---\n只输出格式约定 JSON。"
    );
    let raw = stream_collect(
        provider,
        llm,
        &system,
        &user,
        progress,
        cancel,
        stage_label,
    )
    .await
    .unwrap_or_default();
    let schema = parse_loose_json(&raw).unwrap_or_else(|| {
        json!({
            "title": "自定义笔记",
            "fields": [
                {"name": "summary", "label": "总述", "hint": brief},
                {"name": "findings", "label": "发现", "hint": "与意图相关的列表"},
                {"name": "examples", "label": "短例", "hint": "可匿名化"},
                {"name": "prompt_block", "label": "简述", "hint": "给人读的短注"}
            ],
            "notes": "模型未返回有效格式，已用默认字段"
        })
    });
    Ok((schema.clone(), schema_summary_line(&schema)))
}

/// 格式约定一句话摘要（TUI 阶段行）。
pub fn schema_summary_line(schema: &Value) -> String {
    if let Some(t) = schema.get("title").and_then(|v| v.as_str()) {
        let t = t.trim();
        if !t.is_empty() {
            return t.chars().take(48).collect();
        }
    }
    if let Some(arr) = schema.get("fields").and_then(|v| v.as_array()) {
        let names: Vec<&str> = arr
            .iter()
            .filter_map(|f| f.get("name").and_then(|n| n.as_str()))
            .take(6)
            .collect();
        if !names.is_empty() {
            return names.join(",");
        }
    }
    "自定义字段".into()
}

const FALLBACK_SCHEMA: &str = r#"你是虚静自定义提取格式设计师。按意图与抽样约定 JSON 字段（title/fields[{name,label,hint}]/notes）。
只输出合法 JSON；禁止九维/十二维必填；宁少勿滥。"#;

const FALLBACK_CHUNK: &str = r#"你是虚静的自定义提取分析师。按用户意图与约定格式从小说片段中提炼笔记。
只输出合法 JSON（勿代码围栏）；样本不足可少写。禁止编造。"#;

const FALLBACK_MERGE: &str = r#"你是虚静的自定义提取合并器。合并各段 JSON 为一份，尽量符合约定格式。
可含 prompt_block。只输出合法 JSON；禁止 markdown 围栏。"#;

fn parse_loose_json(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let json_str = extract_json_object(trimmed).unwrap_or(trimmed);
    if let Ok(v) = serde_json::from_str::<Value>(json_str) {
        return Some(v);
    }
    None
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

fn resolve_novel_path(project_root: Option<&str>, path_str: &str) -> Result<PathBuf, EvolutionError> {
    let p = PathBuf::from(path_str);
    if p.is_absolute() && p.is_file() {
        return Ok(p);
    }
    if let Some(root) = project_root {
        let cand = Path::new(root).join(path_str);
        if cand.is_file() {
            return Ok(cand);
        }
    }
    if p.is_file() {
        return Ok(p);
    }
    Err(EvolutionError::Message(format!(
        "找不到小说文件：{path_str}"
    )))
}

fn prepare_run_dir(project_root: &Path, source: &str) -> Result<PathBuf, EvolutionError> {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    "custom".hash(&mut hasher);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!("custom_{:x}_{stamp}", hasher.finish());
    let dir = project_root.join(".xujing").join("extractor_runs").join(id);
    std::fs::create_dir_all(&dir).map_err(|e| EvolutionError::Message(e.to_string()))?;
    Ok(dir)
}

fn default_templates_dir() -> Option<PathBuf> {
    let candidates = [
        Some(PathBuf::from("templates")),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates")),
        xujing_assets::templates_dir(),
    ];
    candidates.into_iter().flatten().find(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_title_truncates() {
        let t = custom_title("分析前三章对话节奏与冲突升级手法", "extractor/a.txt");
        assert!(t.chars().count() <= 40);
        assert!(t.contains("对话"));
    }

    #[test]
    fn schema_summary_from_title() {
        let s = schema_summary_line(&json!({"title": "对话节奏卡", "fields": []}));
        assert!(s.contains("对话"));
    }
}
