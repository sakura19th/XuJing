//! 段落效果提取：逐章由模型边读边标（切段+分析）→ 章末按效果 merge → PendingGlobalEffectsUpdate。

use crate::checkpoint::{
    load_checkpoint, write_checkpoint, ExtractCheckpoint, ExtractStage,
};
use crate::chunk::{
    analysis_windows, build_gc_analysis_units, derive_window_chars, split_paragraphs, ChapterSpan,
    ChunkOptions, ParagraphSpan,
};
use crate::failed_units::{
    load_failed_unit_nos, should_process_unit, write_failed_unit_labels,
};
use crate::writing_style::read_novel_file;
use crate::gc_meta::{gc_unit_base, load_gc_run_meta, unit_index_included, write_gc_run_meta, GcRunMeta};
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
    GlobalCraftsRepo, PendingGlobalEffectsUpdate, DOMAIN_PARAGRAPH_EFFECT,
    GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 解析失败回退时的程序切段上限。
const MAX_PARA_CHARS: usize = 800;
/// 与世界观同款：TokenChunk 超阈切窗默认 token。
const DEFAULT_WINDOW_TOKENS: u32 = 80_000;

pub struct ParagraphEffectExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
    factors_block: String,
}

impl ParagraphEffectExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir()
            .and_then(|p| TemplateEngine::from_dir(&p).ok());
        let factors_block = load_factors_block();
        Self {
            provider,
            templates,
            factors_block,
        }
    }

    pub fn with_templates(provider: Arc<dyn LlmProvider>, templates: TemplateEngine) -> Self {
        Self {
            provider,
            templates: Some(templates),
            factors_block: load_factors_block(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PeAutoCommitTotals {
    pub chapters_committed: usize,
    pub effects_upserted: usize,
    pub variants_inserted: usize,
    pub variants_updated: usize,
}

impl PeAutoCommitTotals {
    pub fn add(&mut self, s: GlobalCommitStats) {
        self.chapters_committed += 1;
        self.effects_upserted += s.effects_upserted;
        self.variants_inserted += s.variants_inserted;
        self.variants_updated += s.variants_updated;
    }
}

#[derive(Debug, Clone)]
pub struct ParagraphEffectExtractResult {
    pub pending: PendingGlobalEffectsUpdate,
    pub run_dir: Option<PathBuf>,
    pub chapters_analyzed: usize,
    pub paragraphs_analyzed: usize,
    /// 各章 merge 后已自动写入全局库的累计统计。
    pub auto_commit: PeAutoCommitTotals,
}

#[async_trait]
impl EvolutionStrategy for ParagraphEffectExtractor {
    fn name(&self) -> &str {
        "extractor_paragraph_effect"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        // 段落效果不写项目 PendingCraftUpdate；调用方应走 run_full。
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "段落效果请使用 ParagraphEffectExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl ParagraphEffectExtractor {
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str))
            .transpose()?;
        self.run_full_prepared(input, path_str, text, run_dir).await
    }

    /// 在指定目录开跑（`/gc run all` 嵌套子目录；不新开平级时间戳目录）。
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
            EvolutionError::Message(format!("创建段效 run 目录失败：{e}"))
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
            write_pe_checkpoint(dir, &path_str, ExtractStage::Analyzing, gc_unit_base(&input))?;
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

    /// 断点续跑：跳过已有 merge/ch 产物的章；若有 `pe_failed_units` 则整单元补跑。
    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let cp = load_checkpoint(&run_dir)?.ok_or_else(|| {
            EvolutionError::Message(format!(
                "段效 run 缺少 checkpoint.json：{}",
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
                    "段效续跑缺少小说路径（checkpoint/run_meta 无 source_path），请重新 /gc run pe <文件>"
                        .into(),
                )
            })?;

        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());
        // 保留 CLI 传入的 project_root；勿从 run_dir 反推（易错）。

        let retry_units = load_failed_unit_nos(&run_dir, "pe_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;

        // 若已有待确认 pending（旧跑次）：自动写入；名单空才早退
        if let Some(mut pending) = load_paragraph_effect_pending(&run_dir)? {
            if !pending.committed {
                let stats = commit_pending_to_global(&pending)?;
                pending.committed = true;
                let _ = std::fs::write(
                    run_dir.join("paragraph_effect_pending.json"),
                    serde_json::to_string_pretty(&pending).unwrap_or_default(),
                );
                write_pe_checkpoint(
                    &run_dir,
                    &path_str,
                    ExtractStage::Done,
                    gc_unit_base(&input),
                )?;
                if retry_units.is_empty() {
                    return Ok(ParagraphEffectExtractResult {
                        paragraphs_analyzed: pending.paragraphs.len(),
                        chapters_analyzed: 0,
                        pending,
                        run_dir: Some(run_dir),
                        auto_commit: PeAutoCommitTotals {
                            chapters_committed: 1,
                            effects_upserted: stats.effects_upserted,
                            variants_inserted: stats.variants_inserted,
                            variants_updated: stats.variants_updated,
                        },
                    });
                }
            } else if retry_units.is_empty() {
                return Ok(ParagraphEffectExtractResult {
                    paragraphs_analyzed: pending.paragraphs.len(),
                    chapters_analyzed: 0,
                    pending,
                    run_dir: Some(run_dir),
                    auto_commit: PeAutoCommitTotals::default(),
                });
            }
        } else if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "段效 run 已完成：{}",
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
        }

        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_resolved(&path_str, input.project_root.as_deref())?
        };

        strip_pe_unit_artifacts(&run_dir, &retry_units);
        let (done_chapters, paras, effects) = load_completed_chapter_artifacts(&run_dir)?;
        let retry_only = (was_done || load_paragraph_effect_pending(&run_dir)?
            .map(|p| p.committed)
            .unwrap_or(false))
            && !retry_units.is_empty();
        let next = cp.next_chunk_index.max(1);
        write_pe_checkpoint(
            &run_dir,
            &path_str,
            ExtractStage::Analyzing,
            next,
        )?;
        write_gc_run_meta(&run_dir, &GcRunMeta::from_input(path_str.clone(), &input))?;

        self.run_pipeline(
            input,
            path_str,
            text,
            Some(run_dir),
            done_chapters,
            paras,
            effects,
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
        done_chapters: HashSet<i64>,
        mut all_paragraphs: Vec<GcParagraphInput>,
        mut merged_effects: Vec<GcEffectInput>,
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
        if chapters.is_empty() {
            return Err(EvolutionError::Message("未能拆出任何分析单元".into()));
        }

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
                .unwrap_or_else(|| "（全局效果库为空）".into())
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
                Some(&done_chapters),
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
                if let Some(ref dir) = run_dir {
                    write_pe_checkpoint(dir, &path_str, ExtractStage::Analyzing, (chapter_no + 1) as usize)?;
                }
                continue;
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("段效 · 第{chapter_no}{unit_word}分析"),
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
            let mut chapter_paras = Vec::new();
            for (wi, wtext) in windows.iter().enumerate() {
                match self
                    .analyze_chapter_text(
                        &input,
                        ch,
                        chapter_no,
                        wtext,
                        wi + 1,
                        window_total,
                        ci + 1,
                        chapters.len(),
                    )
                    .await
                {
                    Ok(mut part) => chapter_paras.append(&mut part),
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

            for (i, p) in chapter_paras.iter_mut().enumerate() {
                p.seq = (i + 1) as i64;
                p.chapter_no = chapter_no;
            }

            // 仅按章模式时，max_chunks 仍可限制单元内段数（兼容旧 resume）；token 模式已用 max_chunks 选装箱。
            if matches!(input.extract_unit, crate::ExtractUnitMode::Chapter) {
                if let Some(slice) = input.max_chunks {
                    chapter_paras = slice.apply(&chapter_paras);
                    for (i, p) in chapter_paras.iter_mut().enumerate() {
                        p.seq = (i + 1) as i64;
                    }
                }
            }
            if chapter_paras.is_empty() {
                if let Some(ref dir) = run_dir {
                    write_pe_checkpoint(dir, &path_str, ExtractStage::Analyzing, (chapter_no + 1) as usize)?;
                }
                continue;
            }

            if let Some(ref dir) = run_dir {
                let path = dir.join(format!("paragraph_effect_ch{chapter_no:03}.json"));
                let _ = std::fs::write(
                    &path,
                    serde_json::to_string_pretty(&chapter_paras).unwrap_or_default(),
                );
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("段效 · 第{chapter_no}{unit_word}合并"),
                },
            );
            emit_progress(&input.progress, ExtractProgress::Merging);

            let chapter_effects = self
                .merge_chapter(&input, ch, chapter_no, &chapter_paras, &catalog)
                .await?;

            if let Some(ref dir) = run_dir {
                let path = dir.join(format!("paragraph_effect_merge_ch{chapter_no:03}.json"));
                let _ = std::fs::write(
                    &path,
                    serde_json::to_string_pretty(&chapter_effects).unwrap_or_default(),
                );
            }

            // 章末自动写入全局库（不等整次跑完确认）
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("段效 · 第{chapter_no}{unit_word}写库"),
                },
            );
            let stats = auto_commit_chapter(
                &path_str,
                run_dir.as_deref(),
                &chapter_effects,
                &chapter_paras,
            )?;
            auto_commit.add(stats);
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "段效 · 第{chapter_no}{unit_word}已入库（效果 {} · +{}/~{}）",
                        stats.effects_upserted, stats.variants_inserted, stats.variants_updated
                    ),
                },
            );

            if let Some(ref dir) = run_dir {
                write_pe_checkpoint(
                    dir,
                    &path_str,
                    ExtractStage::Analyzing,
                    (chapter_no + 1) as usize,
                )?;
            }

            merge_effect_lists(&mut merged_effects, chapter_effects);
            // 写库后刷新 catalog，后续章 merge 能看见库内已有卡
            catalog = reload_global_catalog().unwrap_or_else(|| catalog_from_effects(&merged_effects));
            all_paragraphs.extend(chapter_paras);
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
                crate::failed_units::merge_failed_unit_labels(dir, "pe_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "pe_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "段效 · {} 个窗口解析失败，见 pe_failed_units.json",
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
                dir.join("paragraph_effect_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            let _ = std::fs::remove_file(dir.join("ui_pending_global.json"));
            write_pe_checkpoint(
                dir,
                &path_str,
                ExtractStage::Done,
                chapter_base + chapters.len(),
            )?;
        }

        Ok(ParagraphEffectExtractResult {
            paragraphs_analyzed: all_paragraphs.len(),
            chapters_analyzed: done_chapters.len() + chapters_analyzed,
            pending,
            run_dir,
            auto_commit,
        })
    }

    async fn analyze_chapter_text(
        &self,
        input: &EvolutionInput,
        ch: &ChapterSpan,
        chapter_no: i64,
        window_text: &str,
        window_index: usize,
        window_total: usize,
        unit_index: usize,
        unit_total: usize,
    ) -> Result<Vec<GcParagraphInput>, EvolutionError> {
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
                xujing_core::CraftExtractKind::ParagraphEffect,
                &ch_span,
                chapter_no,
                unit_index,
                unit_total,
                window_text,
                &json!({"factors_block": self.factors_block}),
            )?;
            let raw = crate::strategy::stream_collect_messages(
                self.provider.as_ref(),
                input.chunk_llm(),
                msgs,
                &input.progress,
                input.cancel.as_ref(),
                "段效分析",
            )
            .await?;
            return parse_paragraph_analysis(&raw, chapter_no, window_text);
        }
        let user = self.render_chunk_prompt(
            ch,
            chapter_no,
            window_text,
            window_index,
            window_total,
        )?;
        let raw = stream_collect(
            self.provider.as_ref(),
            input.chunk_llm(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "段效分析",
        )
        .await?;
        parse_paragraph_analysis(&raw, chapter_no, window_text)
    }

    async fn merge_chapter(
        &self,
        input: &EvolutionInput,
        ch: &ChapterSpan,
        chapter_no: i64,
        paragraphs: &[GcParagraphInput],
        catalog: &str,
    ) -> Result<Vec<GcEffectInput>, EvolutionError> {
        let paragraphs_json =
            serde_json::to_string_pretty(paragraphs).unwrap_or_else(|_| "[]".into());
        let user = self.render_merge_prompt(ch, chapter_no, &paragraphs_json, catalog)?;
        let raw = stream_collect(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "段效合并",
        )
        .await?;
        parse_effects_merge(&raw)
    }

    fn render_chunk_prompt(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        chapter_text: &str,
        window_index: usize,
        window_total: usize,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "factors_block": self.factors_block,
            "chapter_title": ch.title,
            "chapter_no": chapter_no,
            "chapter_text": chapter_text,
            "window_index": window_index,
            "window_total": window_total,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_paragraph_effect_chunk.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "自行切段并分析叙事因素与效果（去专名）。章：{} #{} 窗{}/{}。因素：\n{}\n\n【正文】\n{}",
            ch.title,
            chapter_no,
            window_index,
            window_total,
            self.factors_block,
            chapter_text
        ))
    }

    fn render_merge_prompt(
        &self,
        ch: &ChapterSpan,
        chapter_no: i64,
        paragraphs_json: &str,
        catalog: &str,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "existing_catalog": catalog,
            "chapter_title": ch.title,
            "chapter_no": chapter_no,
            "paragraphs_json": paragraphs_json,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_paragraph_effect_merge.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "按效果合并。已有目录：\n{catalog}\n章：{} #{chapter_no}\n段分析：\n{paragraphs_json}",
            ch.title
        ))
    }
}

fn cancelled(flag: &Option<Arc<AtomicBool>>) -> bool {
    flag.as_ref()
        .map(|c| c.load(Ordering::SeqCst))
        .unwrap_or(false)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

fn strip_json_fence(raw: &str) -> String {
    let t = raw.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t);
    t.trim().to_string()
}

fn extract_json_object(raw: &str) -> Option<String> {
    let s = strip_json_fence(raw);
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end <= start {
        return None;
    }
    Some(s[start..=end].to_string())
}

fn parse_paragraph_analysis(
    raw: &str,
    chapter_no: i64,
    window_text: &str,
) -> Result<Vec<GcParagraphInput>, EvolutionError> {
    let Some(js) = extract_json_object(raw) else {
        return fallback_from_window(chapter_no, window_text);
    };
    let v: Value = match serde_json::from_str(&js) {
        Ok(v) => v,
        Err(_) => return fallback_from_window(chapter_no, window_text),
    };
    let arr = v
        .get("paragraphs")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    if arr.is_empty() {
        return fallback_from_window(chapter_no, window_text);
    }
    let mut out = Vec::new();
    for item in arr {
        let seq = item.get("seq").and_then(|x| x.as_i64()).unwrap_or(0);
        let factors = item
            .get("factors")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        out.push(GcParagraphInput {
            chapter_no,
            seq,
            text_anon: item
                .get("text_anon")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            factors,
            driven: item
                .get("driven")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            enrich_subtype: item
                .get("enrich_subtype")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            anchor: item
                .get("anchor")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            purpose: item
                .get("purpose")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            effect: item
                .get("effect")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            technique: item
                .get("technique")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            usage_tip: item
                .get("usage")
                .or_else(|| item.get("usage_tip"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            analysis: item.clone(),
        });
    }
    Ok(out)
}

fn fallback_from_window(
    chapter_no: i64,
    window_text: &str,
) -> Result<Vec<GcParagraphInput>, EvolutionError> {
    let batch = split_paragraphs(window_text, Some(MAX_PARA_CHARS));
    fallback_paragraphs(chapter_no, &batch)
}

fn fallback_paragraphs(
    chapter_no: i64,
    batch: &[ParagraphSpan],
) -> Result<Vec<GcParagraphInput>, EvolutionError> {
    Ok(batch
        .iter()
        .map(|p| GcParagraphInput {
            chapter_no,
            seq: p.seq as i64,
            text_anon: truncate_chars(&p.text, 80),
            factors: vec!["过".into()],
            driven: String::new(),
            enrich_subtype: String::new(),
            anchor: String::new(),
            purpose: "（解析失败占位）".into(),
            effect: "未分类".into(),
            technique: String::new(),
            usage_tip: String::new(),
            analysis: json!({}),
        })
        .collect())
}

fn parse_effects_merge(raw: &str) -> Result<Vec<GcEffectInput>, EvolutionError> {
    let Some(js) = extract_json_object(raw) else {
        return Ok(Vec::new());
    };
    let v: Value = match serde_json::from_str(&js) {
        Ok(v) => v,
        Err(_) => return Ok(Vec::new()),
    };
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
        let variants = item
            .get("variants")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .map(|v| GcVariantInput {
                        label: v
                            .get("label")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        factors: v
                            .get("factors")
                            .and_then(|x| x.as_array())
                            .map(|fa| {
                                fa.iter()
                                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        structure: v
                            .get("structure")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        example_anon: v
                            .get("example_anon")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        fit: v
                            .get("fit")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        avoid: v
                            .get("avoid")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        source_refs: v
                            .get("source_refs")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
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
                .unwrap_or(DOMAIN_PARAGRAPH_EFFECT)
                .to_string(),
            profile_json: String::new(),
            variants,
        });
    }
    Ok(out)
}

fn merge_effect_lists(dst: &mut Vec<GcEffectInput>, src: Vec<GcEffectInput>) {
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
            if !s.slug.trim().is_empty() {
                existing.slug = s.slug;
            }
            existing.variants.extend(s.variants);
        } else {
            dst.push(s);
        }
    }
}

fn catalog_from_effects(effects: &[GcEffectInput]) -> String {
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

fn normalize_extract_source(path: &str) -> String {
    let p = path.replace('\\', "/");
    if let Some(idx) = p.rfind("extractor/") {
        return p[idx..].to_string();
    }
    p.rsplit('/').next().unwrap_or(&p).to_string()
}

fn write_pe_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("paragraph_effect");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}

/// 读取段效 pending（确认卡 / resume 恢复）。
pub fn load_paragraph_effect_pending(
    run_dir: &Path,
) -> Result<Option<PendingGlobalEffectsUpdate>, EvolutionError> {
    let p = run_dir.join("paragraph_effect_pending.json");
    if p.is_file() {
        let text = std::fs::read_to_string(&p)
            .map_err(|e| EvolutionError::Message(format!("读 pending 失败：{e}")))?;
        let pending: PendingGlobalEffectsUpdate = serde_json::from_str(&text)
            .map_err(|e| EvolutionError::Message(format!("解析 pending 失败：{e}")))?;
        return Ok(Some(pending));
    }
    let ui = run_dir.join("ui_pending_global.json");
    if ui.is_file() {
        let text = std::fs::read_to_string(&ui)
            .map_err(|e| EvolutionError::Message(format!("读 ui_pending_global 失败：{e}")))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| EvolutionError::Message(format!("解析 ui_pending_global 失败：{e}")))?;
        if let Some(pending) = v.get("pending").cloned() {
            let pending: PendingGlobalEffectsUpdate = serde_json::from_value(pending)
                .map_err(|e| EvolutionError::Message(format!("解析 pending 失败：{e}")))?;
            return Ok(Some(pending));
        }
    }
    Ok(None)
}

fn read_novel_resolved(path_str: &str, project_root: Option<&str>) -> Result<String, EvolutionError> {
    let p = Path::new(path_str);
    if p.is_file() {
        return read_novel_file(p);
    }
    if let Some(root) = project_root {
        let cand = Path::new(root).join(path_str);
        if cand.is_file() {
            return read_novel_file(&cand);
        }
        // checkpoint 可能只存了 leaf 或 extractor/xxx
        let leaf = p.file_name().map(PathBuf::from).unwrap_or_default();
        let cand2 = Path::new(root).join("extractor").join(&leaf);
        if cand2.is_file() {
            return read_novel_file(&cand2);
        }
    }
    Err(EvolutionError::Message(format!(
        "找不到小说文件：{path_str}（段效续跑）"
    )))
}

fn strip_pe_unit_artifacts(run_dir: &Path, units: &HashSet<i64>) {
    for n in units {
        let _ = std::fs::remove_file(run_dir.join(format!("paragraph_effect_ch{n:03}.json")));
        let _ = std::fs::remove_file(run_dir.join(format!("paragraph_effect_merge_ch{n:03}.json")));
    }
}

fn load_completed_chapter_artifacts(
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
            .strip_prefix("paragraph_effect_merge_ch")
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| s.parse::<i64>().ok())
        {
            merge_nos.push(n);
        }
    }
    merge_nos.sort_unstable();
    for n in merge_nos {
        let merge_path = run_dir.join(format!("paragraph_effect_merge_ch{n:03}.json"));
        let text = std::fs::read_to_string(&merge_path)
            .map_err(|e| EvolutionError::Message(format!("读 {} 失败：{e}", merge_path.display())))?;
        let chapter_effects: Vec<GcEffectInput> = serde_json::from_str(&text)
            .map_err(|e| EvolutionError::Message(format!("解析 merge 失败：{e}")))?;
        merge_effect_lists(&mut effects, chapter_effects);

        let ch_path = run_dir.join(format!("paragraph_effect_ch{n:03}.json"));
        if ch_path.is_file() {
            let text = std::fs::read_to_string(&ch_path)
                .map_err(|e| EvolutionError::Message(format!("读 {} 失败：{e}", ch_path.display())))?;
            let chapter_paras: Vec<GcParagraphInput> = serde_json::from_str(&text)
                .map_err(|e| EvolutionError::Message(format!("解析 ch 失败：{e}")))?;
            paras.extend(chapter_paras);
        }
        done.insert(n);
    }
    Ok((done, paras, effects))
}

fn prepare_run_dir(project_root: &Path, source: &str) -> Result<PathBuf, EvolutionError> {
    let root = project_root.join(".xujing").join("extractor_runs");
    std::fs::create_dir_all(&root)
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!("pe_{ts}_{:x}", hasher.finish());
    let dir = root.join(id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    Ok(dir)
}

fn default_templates_dir() -> Option<PathBuf> {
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

fn load_factors_block() -> String {
    let mut candidates = vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config")
            .join("paragraph_effect_factors.json"),
        PathBuf::from("config/paragraph_effect_factors.json"),
    ];
    if let Some(cfg) = xujing_assets::config_dir() {
        candidates.push(cfg.join("paragraph_effect_factors.json"));
    }
    for p in candidates {
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(arr) = v.get("factors").and_then(|x| x.as_array()) {
                    return arr
                        .iter()
                        .filter_map(|f| {
                            let id = f.get("id")?.as_str()?;
                            let name = f.get("name")?.as_str().unwrap_or("");
                            let def = f.get("def")?.as_str().unwrap_or("");
                            Some(format!("- [{id}] {name}：{def}"))
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
        }
    }
    "- [环] 环境锚定\n- [动] 动作推进\n- [话] 对话\n- [内] 内心\n- [信] 信息\n- [氛] 氛围\n- [钩] 钩子\n- [反] 反应\n- [过] 过渡\n- [人] 人物"
        .into()
}

fn auto_commit_chapter(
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
    commit_pending_to_global(&pending)
}

fn commit_pending_to_global(
    pending: &PendingGlobalEffectsUpdate,
) -> Result<GlobalCommitStats, EvolutionError> {
    let conn = open_global_crafts_db()
        .map_err(|e| EvolutionError::Message(format!("打开全局技法库失败：{e}")))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.commit_pending(pending)
        .map_err(|e| EvolutionError::Message(format!("写入全局技法库失败：{e}")))
}

fn reload_global_catalog() -> Option<String> {
    let conn = open_global_crafts_db().ok()?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.effects_catalog_summary(DOMAIN_PARAGRAPH_EFFECT, GLOBAL_CATALOG_FULL_LIMIT)
        .ok()
}

pub fn global_effects_confirm_summary(pending: &PendingGlobalEffectsUpdate) -> String {
    let e = pending.effects.len();
    let v: usize = pending.effects.iter().map(|x| x.variants.len()).sum();
    let p = pending.paragraphs.len();
    format!(
        "段落效果 · 来源：{}\n效果卡 {} · variants {} · 段分析留档 {}",
        pending.source_path, e, v, p
    )
}

/// 兜底降级卡稳定标记：wv/cc 全书 LLM 合并失败兜底卡的 notes 均含此子串。
pub const FALLBACK_DEGRADED_MARKER: &str = "全书 LLM 合并失败";

/// 检测效果卡列表是否含 LLM 合并失败降级卡（profile_json 或 variants 任一命中标记）。
pub fn has_fallback_degraded(effects: &[GcEffectInput]) -> bool {
    effects.iter().any(|e| {
        e.profile_json.contains(FALLBACK_DEGRADED_MARKER)
            || e.variants.iter().any(|v| {
                v.structure.contains(FALLBACK_DEGRADED_MARKER)
                    || v.example_anon.contains(FALLBACK_DEGRADED_MARKER)
                    || v.fit.contains(FALLBACK_DEGRADED_MARKER)
                    || v.avoid.contains(FALLBACK_DEGRADED_MARKER)
            })
    })
}

pub fn global_effects_auto_commit_summary(
    full: &ParagraphEffectExtractResult,
) -> String {
    let a = &full.auto_commit;
    let mut msg = format!(
        "段落效果完成 · {} 章 · {} 段 · 已按章自动写入 ~/.xujing/global_crafts.db\n本轮入库：{} 章 · 效果 upsert {} · variants 新增 {} / 更新 {}\n来源：{}",
        full.chapters_analyzed,
        full.paragraphs_analyzed,
        a.chapters_committed,
        a.effects_upserted,
        a.variants_inserted,
        a.variants_updated,
        full.pending.source_path
    );
    if has_fallback_degraded(&full.pending.effects) {
        msg.push_str("\n警告：存在 LLM 合并失败降级卡，已用累积数据确定性入库（可能含专名），建议人工整理或重跑合并。");
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ExtractSlice;

    #[test]
    fn parse_analysis_json() {
        let raw = r#"{"paragraphs":[{"seq":1,"factors":["话","环"],"purpose":"开场","effect":"代入","technique":"对话抛景","usage":"章首","text_anon":"甲：雾好大。"}]}"#;
        let out = parse_paragraph_analysis(raw, 1, "甲：雾好大。乙走开。").unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].factors, vec!["话", "环"]);
    }

    #[test]
    fn parse_analysis_fallback_on_bad_json() {
        let window = "第一段文字。\n\n第二段更长一些的内容。";
        let out = parse_paragraph_analysis("not json", 3, window).unwrap();
        assert!(out.len() >= 2);
        assert_eq!(out[0].chapter_no, 3);
        assert_eq!(out[0].purpose, "（解析失败占位）");
    }

    #[test]
    fn renumber_seq_across_windows() {
        let mut paras = vec![
            GcParagraphInput {
                chapter_no: 1,
                seq: 1,
                purpose: "a".into(),
                ..Default::default()
            },
            GcParagraphInput {
                chapter_no: 1,
                seq: 1,
                purpose: "b".into(),
                ..Default::default()
            },
            GcParagraphInput {
                chapter_no: 1,
                seq: 2,
                purpose: "c".into(),
                ..Default::default()
            },
        ];
        for (i, p) in paras.iter_mut().enumerate() {
            p.seq = (i + 1) as i64;
        }
        assert_eq!(paras.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn parse_merge_json() {
        let raw = r#"{"effects":[{"name":"零叙述开篇","slug":"cold-open","when_to_use":"章首","prompt_block":"先对话","domain":"paragraph_effect","variants":[{"label":"五句对话","factors":["话"],"structure":"[话]x5","example_anon":"…","fit":"悬疑","avoid":"说明开场","source_refs":"ch1"}]}]}"#;
        let e = parse_effects_merge(raw).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].variants.len(), 1);
    }

    #[test]
    fn merge_lists_dedup_by_name() {
        let mut dst = vec![GcEffectInput {
            name: "零叙述开篇".into(),
            slug: "cold-open".into(),
            variants: vec![GcVariantInput {
                label: "a".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        merge_effect_lists(
            &mut dst,
            vec![GcEffectInput {
                name: "零叙述开篇".into(),
                slug: "cold-open".into(),
                variants: vec![GcVariantInput {
                    label: "b".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );
        assert_eq!(dst.len(), 1);
        assert_eq!(dst[0].variants.len(), 2);
    }

    #[test]
    fn load_completed_skips_merge_ch002() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_pe_resume_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let effects = vec![GcEffectInput {
            name: "已完成效果".into(),
            slug: "done".into(),
            ..Default::default()
        }];
        let paras = vec![GcParagraphInput {
            chapter_no: 2,
            seq: 1,
            purpose: "t".into(),
            ..Default::default()
        }];
        std::fs::write(
            dir.join("paragraph_effect_merge_ch002.json"),
            serde_json::to_string_pretty(&effects).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("paragraph_effect_ch002.json"),
            serde_json::to_string_pretty(&paras).unwrap(),
        )
        .unwrap();
        let (done, loaded_paras, loaded_effects) =
            load_completed_chapter_artifacts(&dir).unwrap();
        assert!(done.contains(&2));
        assert!(!done.contains(&3));
        assert_eq!(loaded_paras.len(), 1);
        assert_eq!(loaded_effects.len(), 1);
        assert_eq!(loaded_effects[0].name, "已完成效果");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn strip_pe_unit_artifacts_removes_merge_and_ch() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_pe_strip_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("paragraph_effect_ch004.json"), "[]").unwrap();
        std::fs::write(dir.join("paragraph_effect_merge_ch004.json"), "[]").unwrap();
        std::fs::write(dir.join("paragraph_effect_merge_ch001.json"), "[]").unwrap();
        let units: HashSet<i64> = [4].into_iter().collect();
        strip_pe_unit_artifacts(&dir, &units);
        assert!(!dir.join("paragraph_effect_ch004.json").is_file());
        assert!(!dir.join("paragraph_effect_merge_ch004.json").is_file());
        assert!(dir.join("paragraph_effect_merge_ch001.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pe_checkpoint_and_run_meta_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_pe_meta_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_pe_checkpoint(
            &dir,
            r"G:\_project\book.txt",
            ExtractStage::Analyzing,
            3,
        )
        .unwrap();
        write_gc_run_meta(
            &dir,
            &GcRunMeta {
                source_path: r"G:\_project\book.txt".into(),
                max_chapters: Some(ExtractSlice::range(2, 10)),
                max_chunks: None,
                extract_unit: crate::ExtractUnitMode::Chapter,
                chunk_tokens: None,
                focus_character: None,
                unit_indices: None,
                window_tokens: None,
            },
        )
        .unwrap();
        let cp = load_checkpoint(&dir).unwrap().unwrap();
        assert_eq!(cp.kind, "paragraph_effect");
        assert_eq!(cp.next_chunk_index, 3);
        assert_eq!(cp.source_path, r"G:\_project\book.txt");
        let meta = load_gc_run_meta(&dir).unwrap();
        assert_eq!(meta.max_chapters.unwrap().from, 2);
        assert_eq!(meta.max_chapters.unwrap().to, Some(10));
        assert_eq!(meta.extract_unit, crate::ExtractUnitMode::Chapter);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
