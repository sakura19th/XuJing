//! 章纲技法提取：逐章归纳主旨/内容类型 → 按类型 merge → 写入全局库 domain=chapter_outline。

use crate::checkpoint::{load_checkpoint, write_checkpoint, ExtractCheckpoint, ExtractStage};
use crate::chunk::{analysis_windows, build_gc_analysis_units, derive_window_chars, ChapterSpan, ChunkOptions};
use crate::failed_units::{load_failed_unit_nos, should_process_unit, write_failed_unit_labels};
use crate::gc_meta::{gc_unit_base, load_gc_run_meta, unit_index_included, write_gc_run_meta, GcRunMeta};
use crate::paragraph_effect::{PeAutoCommitTotals, ParagraphEffectExtractResult};
use crate::writing_style::read_novel_file;
use crate::{
    emit_progress, stream_collect, EvolutionError, EvolutionInput, EvolutionStrategy,
    ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use xujing_db::{
    open_global_crafts_db, GcEffectInput, GcParagraphInput, GcVariantInput, GlobalCommitStats,
    GlobalCraftsRepo, PendingGlobalEffectsUpdate, DOMAIN_CHAPTER_OUTLINE,
    GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 与世界观同款：TokenChunk 超阈切窗默认 token。
const DEFAULT_WINDOW_TOKENS: u32 = 80_000;

pub struct ChapterOutlineExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl ChapterOutlineExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for ChapterOutlineExtractor {
    fn name(&self) -> &str {
        "extractor_chapter_outline"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "章纲技法请使用 ChapterOutlineExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl ChapterOutlineExtractor {
    pub async fn run_full(
        &self,
        input: EvolutionInput,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let path_str = input
            .path
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_file(Path::new(&path_str))?
        };
        let run_dir = input
            .project_root
            .as_ref()
            .map(|root| prepare_run_dir(Path::new(root), &path_str, "co"))
            .transpose()?;
        self.run_full_prepared(input, path_str, text, run_dir).await
    }

    /// 在指定目录开跑（`/gc run all` 嵌套子目录）。
    pub async fn run_full_in(
        &self,
        input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let path_str = input
            .path
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_file(Path::new(&path_str))?
        };
        std::fs::create_dir_all(&run_dir).map_err(|e| {
            EvolutionError::Message(format!("创建章纲 run 目录失败：{e}"))
        })?;
        self.run_full_prepared(input, path_str, text, Some(run_dir))
            .await
    }

    async fn run_full_prepared(
        &self,
        input: EvolutionInput,
        path_str: String,
        text: String,
        run_dir: Option<PathBuf>,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        if let Some(ref dir) = run_dir {
            write_co_checkpoint(
                dir,
                &path_str,
                ExtractStage::Analyzing,
                gc_unit_base(&input),
            )?;
            write_gc_run_meta(dir, &GcRunMeta::from_input(path_str.clone(), &input))?;
        }

        self.run_pipeline(
            input,
            path_str,
            text,
            run_dir,
            HashSet::new(),
            Vec::new(),
            Vec::new(),
            HashSet::new(),
            false,
        )
        .await
    }

    /// 断点续跑：跳过已有 merge 产物的单元；若有 `co_failed_units` 则整单元补跑。
    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let cp = load_checkpoint(&run_dir)?.ok_or_else(|| {
            EvolutionError::Message(format!(
                "章纲 run 缺少 checkpoint.json：{}",
                run_dir.display()
            ))
        })?;
        let meta = load_gc_run_meta(&run_dir).unwrap_or_else(|| GcRunMeta {
            source_path: cp.source_path.clone(),
            max_chapters: None,
            max_chunks: None,
            extract_unit: crate::ExtractUnitMode::Chapter,
            chunk_tokens: None,
            focus_character: None,
            unit_indices: None,
            window_tokens: None,
        });
        let path_str = input
            .path
            .take()
            .filter(|p| !p.trim().is_empty())
            .or_else(|| {
                let p = cp.source_path.trim();
                if p.is_empty() {
                    None
                } else {
                    Some(p.to_string())
                }
            })
            .or_else(|| {
                let p = meta.source_path.trim();
                if p.is_empty() {
                    None
                } else {
                    Some(p.to_string())
                }
            })
            .ok_or_else(|| {
                EvolutionError::Message(
                    "章纲续跑缺少小说路径，请重新 /gc run co <文件>".into(),
                )
            })?;
        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());

        let retry_units = load_failed_unit_nos(&run_dir, "co_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;
        if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "章纲 run 已完成：{}",
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
        }

        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_file(Path::new(&path_str)).or_else(|_| {
                // 相对路径回退
                if let Some(root) = input.project_root.as_deref() {
                    let cand = Path::new(root).join(&path_str);
                    if cand.is_file() {
                        return read_novel_file(&cand);
                    }
                    let leaf = Path::new(&path_str)
                        .file_name()
                        .map(PathBuf::from)
                        .unwrap_or_default();
                    let cand2 = Path::new(root).join("extractor").join(leaf);
                    if cand2.is_file() {
                        return read_novel_file(&cand2);
                    }
                }
                Err(EvolutionError::Message(format!(
                    "找不到小说文件：{path_str}（章纲续跑）"
                )))
            })?
        };

        strip_co_unit_artifacts(&run_dir, &retry_units);
        let (done, paras, effects) = load_completed_co_artifacts(&run_dir)?;
        let retry_only = was_done && !retry_units.is_empty();
        let next = cp.next_chunk_index.max(1);
        write_co_checkpoint(&run_dir, &path_str, ExtractStage::Analyzing, next)?;
        write_gc_run_meta(&run_dir, &GcRunMeta::from_input(path_str.clone(), &input))?;

        self.run_pipeline(
            input,
            path_str,
            text,
            Some(run_dir),
            done,
            effects,
            paras,
            retry_units,
            retry_only,
        )
        .await
    }

    async fn run_pipeline(
        &self,
        input: EvolutionInput,
        path_str: String,
        text: String,
        run_dir: Option<PathBuf>,
        done: HashSet<i64>,
        mut merged_effects: Vec<GcEffectInput>,
        mut all_paragraphs: Vec<GcParagraphInput>,
        retry_units: HashSet<i64>,
        retry_only: bool,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let opts = ChunkOptions {
            chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
            overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
            prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
        };
        let (chapters, chapter_base) = build_gc_analysis_units(
            &text,
            input.extract_unit,
            input.max_chapters,
            input.max_chunks,
            &opts,
        )
        .map_err(EvolutionError::Message)?;

        emit_progress(
            &input.progress,
            ExtractProgress::Chunked {
                chapters: chapters.len(),
                chunks: chapters.len(),
                extract_unit: Some(input.extract_unit),
            },
        );

        let unit_word = match input.extract_unit {
            crate::ExtractUnitMode::TokenChunk => "装箱",
            crate::ExtractUnitMode::Chapter => "章",
        };

        let window_chars = derive_window_chars(input.window_tokens, DEFAULT_WINDOW_TOKENS);

        let mut catalog = if merged_effects.is_empty() {
            input
                .existing_global_effects_summary
                .clone()
                .unwrap_or_else(|| "（全局章纲库为空）".into())
        } else {
            catalog_from_effects(&merged_effects)
        };
        let mut chapters_analyzed = 0usize;
        let mut auto_commit = PeAutoCommitTotals::default();
        let mut failed_units: Vec<String> = Vec::new();

        for (ci, ch) in chapters.iter().enumerate() {
            if cancelled(&input.cancel) {
                return Err(EvolutionError::Message("已取消提取".into()));
            }
            let chapter_no = (chapter_base + ci) as i64;
            if !should_process_unit(
                chapter_no,
                Some(&done),
                None,
                &retry_units,
                retry_only,
            ) {
                continue;
            }

            if !unit_index_included(&input.unit_indices, ci) {
                continue;
            }

            if ch.text.trim().is_empty() {
                continue;
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("章纲 · 第{chapter_no}{unit_word}分析"),
                },
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Analyzing {
                    index: ci + 1,
                    total: chapters.len(),
                },
            );
            let windows = analysis_windows(&ch.text, input.extract_unit, window_chars);
            let window_total = windows.len().max(1);
            let mut drafts = Vec::new();
            for (wi, wtext) in windows.iter().enumerate() {
                match self
                    .analyze_chapter(
                        ch,
                        chapter_no,
                        wtext,
                        wi + 1,
                        window_total,
                        &input,
                        ci + 1,
                        chapters.len(),
                    )
                    .await
                {
                    Ok(mut part) => drafts.append(&mut part),
                    Err(e) if e.is_cancelled() => return Err(e),
                    Err(_) => {
                        if window_total == 1 {
                            failed_units.push(format!("单元{chapter_no}"));
                        } else {
                            failed_units.push(format!("单元{chapter_no}/窗{}", wi + 1));
                        }
                    }
                }
            }

            if matches!(input.extract_unit, crate::ExtractUnitMode::Chapter) {
                if let Some(slice) = input.max_chunks {
                    drafts = slice.apply(&drafts);
                }
            }
            if drafts.is_empty() {
                continue;
            }

            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(
                    dir.join(format!("chapter_outline_ch{chapter_no:03}.json")),
                    serde_json::to_string_pretty(&drafts).unwrap_or_default(),
                );
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("章纲 · 第{chapter_no}{unit_word}合并"),
                },
            );
            emit_progress(&input.progress, ExtractProgress::Merging);

            let chapter_effects = self
                .merge_chapter(ch, chapter_no, &drafts, &catalog, &input)
                .await?;

            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(
                    dir.join(format!("chapter_outline_merge_ch{chapter_no:03}.json")),
                    serde_json::to_string_pretty(&chapter_effects).unwrap_or_default(),
                );
            }

            let paras = drafts_as_paragraphs(chapter_no, &drafts);
            let stats =
                auto_commit_domain(&path_str, run_dir.as_deref(), &chapter_effects, &paras)?;
            auto_commit.add(stats);
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "章纲 · 第{chapter_no}{unit_word}已入库（效果 {} · +{}/~{}）",
                        stats.effects_upserted, stats.variants_inserted, stats.variants_updated
                    ),
                },
            );

            if let Some(ref dir) = run_dir {
                write_co_checkpoint(
                    dir,
                    &path_str,
                    ExtractStage::Analyzing,
                    (chapter_no + 1) as usize,
                )?;
            }

            merge_effect_lists(&mut merged_effects, chapter_effects);
            catalog = reload_catalog(DOMAIN_CHAPTER_OUTLINE)
                .unwrap_or_else(|| catalog_from_effects(&merged_effects));
            all_paragraphs.extend(paras);
            chapters_analyzed += 1;
        }

        if let Some(ref dir) = run_dir {
            if input.unit_indices.is_some() {
                let processed: Vec<i64> = input
                    .unit_indices
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|ci| (chapter_base + *ci) as i64)
                    .collect();
                crate::failed_units::merge_failed_unit_labels(dir, "co_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "co_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "章纲 · {} 个窗口解析失败，见 co_failed_units.json",
                        failed_units.len()
                    ),
                },
            );
        }

        if input.gc_all_defer_finalize {
            return Ok(ParagraphEffectExtractResult {
                paragraphs_analyzed: chapters_analyzed.max(chapters.len()),
                chapters_analyzed: chapters_analyzed.max(chapters.len()),
                pending: PendingGlobalEffectsUpdate {
                    source_path: normalize_extract_source(&path_str),
                    source_title: Path::new(&path_str)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("novel")
                        .to_string(),
                    effects: vec![],
                    paragraphs: vec![],
                    run_checkpoint_path: run_dir
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    committed: false,
                },
                run_dir,
                auto_commit: PeAutoCommitTotals::default(),
            });
        }

        let source_title = Path::new(&path_str)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("novel")
            .to_string();
        let pending = PendingGlobalEffectsUpdate {
            source_path: normalize_extract_source(&path_str),
            source_title,
            effects: merged_effects,
            paragraphs: all_paragraphs.clone(),
            run_checkpoint_path: run_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            committed: true,
        };

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("chapter_outline_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            write_co_checkpoint(
                dir,
                &path_str,
                ExtractStage::Done,
                chapter_base + chapters.len(),
            )?;
        }

        Ok(ParagraphEffectExtractResult {
            paragraphs_analyzed: all_paragraphs.len(),
            chapters_analyzed,
            pending,
            run_dir,
            auto_commit,
        })
    }

    async fn analyze_chapter(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        window_text: &str,
        window_index: usize,
        window_total: usize,
        input: &EvolutionInput,
        unit_index: usize,
        unit_total: usize,
    ) -> Result<Vec<Value>, EvolutionError> {
        if input.gc_all_prefix_cache {
            let eng = self.templates.as_ref().ok_or_else(|| {
                EvolutionError::Message("全量前缀缓存布局需要模板引擎".into())
            })?;
            let ch_span = ChapterSpan {
                title: ch.title.clone(),
                text: window_text.to_string(),
                start_char: 0,
                end_char: window_text.chars().count(),
            };
            let msgs = crate::gc_all::prompt::build_analyze_messages(
                eng,
                xujing_core::CraftExtractKind::ChapterOutline,
                &ch_span,
                chapter_no,
                unit_index,
                unit_total,
                window_text,
                &json!({}),
            )?;
            let raw = crate::strategy::stream_collect_messages(
                self.provider.as_ref(),
                input.chunk_llm(),
                msgs,
                &input.progress,
                input.cancel.as_ref(),
                "章纲分析",
            )
            .await?;
            return Ok(parse_chapter_types(&raw));
        }
        let user = self.render_chunk(ch, chapter_no, window_text, window_index, window_total)?;
        let raw = stream_collect(
            self.provider.as_ref(),
            input.chunk_llm(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "章纲分析",
        )
        .await?;
        Ok(parse_chapter_types(&raw))
    }

    async fn merge_chapter(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        drafts: &[Value],
        catalog: &str,
        input: &EvolutionInput,
    ) -> Result<Vec<GcEffectInput>, EvolutionError> {
        let chapter_types_json =
            serde_json::to_string_pretty(drafts).unwrap_or_else(|_| "[]".into());
        let user = self.render_merge(ch, chapter_no, &chapter_types_json, catalog)?;
        let raw = stream_collect(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "章纲合并",
        )
        .await?;
        Ok(parse_effects_merge(&raw, DOMAIN_CHAPTER_OUTLINE))
    }

    fn render_chunk(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        chapter_text: &str,
        window_index: usize,
        window_total: usize,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "chapter_title": ch.title,
            "chapter_no": chapter_no,
            "chapter_text": chapter_text,
            "window_index": window_index,
            "window_total": window_total,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_chapter_outline_chunk.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "分析章主旨与内容类型（去专名）。章：{} #{} 窗{}/{}\n\n{}",
            ch.title, chapter_no, window_index, window_total, chapter_text
        ))
    }

    fn render_merge(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        chapter_types_json: &str,
        catalog: &str,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "existing_catalog": catalog,
            "chapter_title": ch.title,
            "chapter_no": chapter_no,
            "chapter_types_json": chapter_types_json,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_chapter_outline_merge.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "按章类型合并为 chapter_outline。目录：\n{catalog}\n章：{} #{chapter_no}\n{chapter_types_json}",
            ch.title
        ))
    }
}

fn drafts_as_paragraphs(chapter_no: i64, drafts: &[Value]) -> Vec<GcParagraphInput> {
    drafts
        .iter()
        .enumerate()
        .map(|(i, d)| GcParagraphInput {
            chapter_no,
            seq: (i + 1) as i64,
            text_anon: d
                .get("example_anon")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .chars()
                .take(80)
                .collect(),
            factors: vec![],
            driven: String::new(),
            enrich_subtype: String::new(),
            anchor: String::new(),
            purpose: d
                .get("theme")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            effect: d
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            technique: d
                .get("structure")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            usage_tip: d
                .get("when_to_use")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            analysis: d.clone(),
        })
        .collect()
}

fn parse_chapter_types(raw: &str) -> Vec<Value> {
    let Some(js) = extract_json_object(raw) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&js) else {
        return Vec::new();
    };
    v.get("chapter_types")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn parse_effects_merge(raw: &str, default_domain: &str) -> Vec<GcEffectInput> {
    let Some(js) = extract_json_object(raw) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&js) else {
        return Vec::new();
    };
    parse_effects_value(&v, default_domain)
}

/// variant `source_refs`：兼容字符串或字符串数组（逗号连接）。
pub(crate) fn parse_variant_source_refs(vv: &Value) -> String {
    match vv.get("source_refs") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        _ => String::new(),
    }
}

/// 从已解析的 `{"effects":[...]}` JSON 值中提取 effect 卡列表；供合并输出与分批合并复用。
pub(crate) fn parse_effects_value(v: &Value, default_domain: &str) -> Vec<GcEffectInput> {
    let arr = v
        .get("effects")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in arr {
        let name = item
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let profile_json = match item.get("profile_json") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        let variants = item
            .get("variants")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .map(|vv| GcVariantInput {
                        label: vv
                            .get("label")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        factors: vv
                            .get("factors")
                            .and_then(|x| x.as_array())
                            .map(|fa| {
                                fa.iter()
                                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        structure: vv
                            .get("structure")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        example_anon: vv
                            .get("example_anon")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        fit: vv.get("fit").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        avoid: vv
                            .get("avoid")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        source_refs: parse_variant_source_refs(vv),
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(GcEffectInput {
            name,
            slug: item
                .get("slug")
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
            domain: item
                .get("domain")
                .and_then(|x| x.as_str())
                .unwrap_or(default_domain)
                .to_string(),
            profile_json,
            variants,
        });
    }
    out
}

pub(crate) fn merge_effect_lists(dst: &mut Vec<GcEffectInput>, src: Vec<GcEffectInput>) {
    for s in src {
        let key = if s.slug.trim().is_empty() {
            s.name.trim().to_lowercase()
        } else {
            s.slug.trim().to_lowercase()
        };
        if let Some(existing) = dst.iter_mut().find(|e| {
            let ek = if e.slug.trim().is_empty() {
                e.name.trim().to_lowercase()
            } else {
                e.slug.trim().to_lowercase()
            };
            ek == key || e.name.trim() == s.name.trim()
        }) {
            if existing.when_to_use.trim().is_empty() {
                existing.when_to_use = s.when_to_use;
            }
            if existing.prompt_block.trim().is_empty() {
                existing.prompt_block = s.prompt_block;
            }
            if existing.profile_json.trim().is_empty() {
                existing.profile_json = s.profile_json;
            }
            if !s.slug.trim().is_empty() {
                existing.slug = s.slug;
            }
            existing.variants.extend(s.variants);
        } else {
            dst.push(s);
        }
    }
}

pub(crate) fn catalog_from_effects(effects: &[GcEffectInput]) -> String {
    if effects.is_empty() {
        return "（全局效果库为空）".into();
    }
    effects
        .iter()
        .map(|e| {
            let slug = if e.slug.is_empty() {
                String::new()
            } else {
                format!(" ({})", e.slug)
            };
            format!("- {}{} — {}", e.name, slug, e.when_to_use)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn reload_catalog(domain: &str) -> Option<String> {
    let conn = open_global_crafts_db().ok()?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.effects_catalog_summary(domain, GLOBAL_CATALOG_FULL_LIMIT).ok()
}

pub(crate) fn auto_commit_domain(
    path_str: &str,
    run_dir: Option<&Path>,
    effects: &[GcEffectInput],
    paragraphs: &[GcParagraphInput],
) -> Result<GlobalCommitStats, EvolutionError> {
    if effects.is_empty() && paragraphs.is_empty() {
        return Ok(GlobalCommitStats::default());
    }
    let source_title = Path::new(path_str)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("novel")
        .to_string();
    let pending = PendingGlobalEffectsUpdate {
        source_path: normalize_extract_source(path_str),
        source_title,
        effects: effects.to_vec(),
        paragraphs: paragraphs.to_vec(),
        run_checkpoint_path: run_dir
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        committed: false,
    };
    let conn = open_global_crafts_db()
        .map_err(|e| EvolutionError::Message(format!("打开全局技法库失败：{e}")))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.commit_pending(&pending)
        .map_err(|e| EvolutionError::Message(format!("写入全局技法库失败：{e}")))
}

pub(crate) fn normalize_extract_source(path: &str) -> String {
    let p = path.replace('\\', "/");
    if let Some(idx) = p.rfind("extractor/") {
        return p[idx..].to_string();
    }
    p.rsplit('/').next().unwrap_or(&p).to_string()
}

pub(crate) fn extract_json_object(raw: &str) -> Option<String> {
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

pub(crate) fn cancelled(flag: &Option<Arc<AtomicBool>>) -> bool {
    flag.as_ref()
        .map(|c| c.load(Ordering::SeqCst))
        .unwrap_or(false)
}

fn strip_co_unit_artifacts(run_dir: &Path, units: &HashSet<i64>) {
    for n in units {
        let _ = std::fs::remove_file(run_dir.join(format!("chapter_outline_ch{n:03}.json")));
        let _ = std::fs::remove_file(run_dir.join(format!("chapter_outline_merge_ch{n:03}.json")));
    }
}

fn load_completed_co_artifacts(
    run_dir: &Path,
) -> Result<(HashSet<i64>, Vec<GcParagraphInput>, Vec<GcEffectInput>), EvolutionError> {
    let mut done = HashSet::new();
    let mut paras = Vec::new();
    let mut effects = Vec::new();
    let entries = match std::fs::read_dir(run_dir) {
        Ok(e) => e,
        Err(_) => return Ok((done, paras, effects)),
    };
    let mut merge_nos: Vec<i64> = Vec::new();
    for ent in entries.flatten() {
        let name = ent.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name
            .strip_prefix("chapter_outline_merge_ch")
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| s.parse::<i64>().ok())
        {
            merge_nos.push(n);
        }
    }
    merge_nos.sort_unstable();
    for n in merge_nos {
        let merge_path = run_dir.join(format!("chapter_outline_merge_ch{n:03}.json"));
        let text = std::fs::read_to_string(&merge_path)
            .map_err(|e| EvolutionError::Message(format!("读 {} 失败：{e}", merge_path.display())))?;
        let chapter_effects: Vec<GcEffectInput> = serde_json::from_str(&text)
            .map_err(|e| EvolutionError::Message(format!("解析 merge 失败：{e}")))?;
        merge_effect_lists(&mut effects, chapter_effects);

        let ch_path = run_dir.join(format!("chapter_outline_ch{n:03}.json"));
        if ch_path.is_file() {
            if let Ok(text) = std::fs::read_to_string(&ch_path) {
                if let Ok(drafts) = serde_json::from_str::<Vec<Value>>(&text) {
                    paras.extend(drafts_as_paragraphs(n, &drafts));
                }
            }
        }
        done.insert(n);
    }
    Ok((done, paras, effects))
}

pub(crate) fn prepare_run_dir(
    project_root: &Path,
    source: &str,
    prefix: &str,
) -> Result<PathBuf, EvolutionError> {
    let root = project_root.join(".xujing").join("extractor_runs");
    std::fs::create_dir_all(&root)
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!("{prefix}_{ts}_{:x}", hasher.finish());
    let dir = root.join(id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    Ok(dir)
}

pub(crate) fn default_templates_dir() -> Option<PathBuf> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("templates"))
        .filter(|p| p.is_dir())
        .or_else(xujing_assets::templates_dir)
}

#[cfg(test)]
mod parse_effects_tests {
    use super::{parse_effects_value, parse_variant_source_refs};
    use serde_json::json;

    #[test]
    fn parse_variant_source_refs_accepts_string_or_array() {
        assert_eq!(
            parse_variant_source_refs(&json!({"source_refs": "第12章,第15章"})),
            "第12章,第15章"
        );
        assert_eq!(
            parse_variant_source_refs(&json!({"source_refs": ["第12章", "第15章"]})),
            "第12章,第15章"
        );
    }

    #[test]
    fn parse_effects_value_reads_array_source_refs() {
        let v = json!({
            "effects": [{
                "name": "测试卡",
                "domain": "plot_loop",
                "variants": [{
                    "label": "v1",
                    "source_refs": ["第3章", "第5章"]
                }]
            }]
        });
        let effects = parse_effects_value(&v, "plot_loop");
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].variants[0].source_refs, "第3章,第5章");
    }
}

fn write_co_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("chapter_outline");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}
