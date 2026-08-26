//! 剧情循环技法提取：按 token 装箱（可切窗）逐单元提取剧情循环 delta → 增量归并入池 →
//! 全书分批同族并卡 6-10 张去专名剧情循环技法卡 → 写入全局库 domain=plot_loop。

mod convert;

use convert::{
    cap_delta_source_refs, inject_unit_no, merge_window_delta,
    normalize_pl_effect, pool_plot_loop_signals_slice,
};
use crate::chapter_outline::{
    auto_commit_domain, cancelled, default_templates_dir, merge_effect_lists,
    normalize_extract_source, parse_effects_value, prepare_run_dir,
};
use crate::checkpoint::{load_checkpoint, write_checkpoint, ExtractCheckpoint, ExtractStage};
use crate::chunk::{analysis_windows, build_gc_analysis_units, derive_window_chars, ChunkOptions};
use crate::failed_units::{load_failed_unit_nos, should_process_unit, write_failed_unit_labels};
use crate::gc_meta::{gc_unit_base, load_gc_run_meta, unit_index_included, write_gc_run_meta, GcRunMeta};
use crate::paragraph_effect::{PeAutoCommitTotals, ParagraphEffectExtractResult};
use crate::strategy::stream_json_object_with_retry;
use crate::writing_style::read_novel_file;
use crate::{
    emit_progress, EvolutionError, EvolutionInput, EvolutionStrategy, ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xujing_db::{
    normalize_effect_slug, normalize_source_key, GcEffectInput, PendingGlobalEffectsUpdate,
    DOMAIN_PLOT_LOOP,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 装箱单元超过默认阈值时用 `soft_windows` 切窗逐窗分析（token 数，粗估 chars/4）。
const DEFAULT_WINDOW_TOKENS: u32 = 60_000;
/// 传给 merge 模板的 deltas_json 上限字符数，超限则每卡截流。
const MERGE_INPUT_CAP_CHARS: usize = 300_000;
/// 全书合并单批最多输入的 delta 卡数；超出则分批合并（避免单次 LLM 输入/输出超限）。
const PL_MERGE_BATCH: usize = 40;

pub struct PlotLoopExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl PlotLoopExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for PlotLoopExtractor {
    fn name(&self) -> &str {
        "extractor_plot_loop"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "剧情循环技法请使用 PlotLoopExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl PlotLoopExtractor {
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str, "pl"))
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
            EvolutionError::Message(format!("创建剧情循环技法 run 目录失败：{e}"))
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
            write_pl_checkpoint(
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
            None,
            gc_unit_base,
            HashSet::new(),
            false,
        )
            .await
    }

    /// 断点续跑：加载累积 delta 池，跳过 next_chunk_index 之前的单元；失败名单整单元补跑。
    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let cp = load_checkpoint(&run_dir)?.ok_or_else(|| {
            EvolutionError::Message(format!(
                "剧情循环技法 run 缺少 checkpoint.json：{}",
                run_dir.display()
            ))
        })?;
        let retry_units = load_failed_unit_nos(&run_dir, "pl_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;
        if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "剧情循环技法 run 已完成：{}",
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
        }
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
                    "剧情循环技法续跑缺少小说路径，请重新 /gc run pl <文件>".into(),
                )
            })?;
        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());

        let text = read_pl_novel(&path_str, input.project_root.as_deref())?;
        let pool = load_pl_pool(&run_dir);
        let next = cp.next_chunk_index.max(1);
        let retry_only = was_done && !retry_units.is_empty();
        write_pl_checkpoint(&run_dir, &path_str, ExtractStage::Analyzing, next)?;
        write_gc_run_meta(&run_dir, &GcRunMeta::from_input(path_str.clone(), &input))?;

        self.run_pipeline(
            input,
            path_str,
            text,
            Some(run_dir),
            pool,
            |_| next,
            retry_units,
            retry_only,
        )
            .await
    }

    async fn run_pipeline<F>(
        &self,
        input: EvolutionInput,
        path_str: String,
        text: String,
        run_dir: Option<PathBuf>,
        mut pool: Option<Value>,
        skip_before: F,
        retry_units: HashSet<i64>,
        retry_only: bool,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError>
    where
        F: Fn(&EvolutionInput) -> usize,
    {
        let skip_before = skip_before(&input).max(1);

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

        let window_chars: Option<usize> =
            derive_window_chars(input.window_tokens, DEFAULT_WINDOW_TOKENS);

        let mut units_analyzed = 0usize;
        let unit_total = chapters.len();
        let mut failed_units: Vec<String> = Vec::new();
        for (ci, ch) in chapters.iter().enumerate() {
            if cancelled(&input.cancel) {
                return Err(EvolutionError::Message("已取消提取".into()));
            }
            let chapter_no = (chapter_base + ci) as i64;
            if !should_process_unit(chapter_no, None, Some(skip_before), &retry_units, retry_only)
            {
                continue;
            }
            if !unit_index_included(&input.unit_indices, ci) {
                continue;
            }

            if ch.text.trim().is_empty() {
                if let Some(ref dir) = run_dir {
                    write_pl_pool(dir, pool.as_ref())?;
                    write_pl_checkpoint(
                        dir,
                        &path_str,
                        ExtractStage::Analyzing,
                        (chapter_no + 1) as usize,
                    )?;
                }
                continue;
            }

            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!("剧情循环 · 第{chapter_no}{unit_word}分析"),
                },
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Analyzing {
                    index: ci + 1,
                    total: unit_total,
                },
            );
            let is_token_chunk = matches!(input.extract_unit, crate::ExtractUnitMode::TokenChunk);
            let mut unit_delta: Option<Value> = None;
            let windows = analysis_windows(&ch.text, input.extract_unit, window_chars);
            let window_total = windows.len().max(1);
            for (wi, wtext) in windows.iter().enumerate() {
                let window_index = wi + 1;
                match self
                    .analyze_window(
                        chapter_no,
                        wtext,
                        window_index,
                        window_total,
                        &input,
                        ci + 1,
                        unit_total,
                        &ch.title,
                    )
                    .await?
                {
                    Some(d) => {
                        if let Some(base) = unit_delta.as_mut() {
                            merge_window_delta(base, &d);
                        } else {
                            unit_delta = Some(d);
                        }
                    }
                    None => {
                        if window_total == 1 {
                            failed_units.push(format!("单元{chapter_no}"));
                        } else {
                            failed_units.push(format!("单元{chapter_no}/窗{window_index}"));
                        }
                    }
                }
            }
            if let Some(mut d) = unit_delta {
                inject_unit_no(&mut d, chapter_no, is_token_chunk);
                pool = match pool.take() {
                    None => Some(d),
                    Some(acc) => {
                        let acc_clone = acc.clone();
                        match self
                            .merge_into_pool(acc, &d, chapter_no, &input)
                            .await
                        {
                            Ok(merged) => Some(merged),
                            Err(_) => {
                                let mut acc = acc_clone;
                                merge_window_delta(&mut acc, &d);
                                Some(acc)
                            }
                        }
                    }
                };
            }
            if let Some(ref dir) = run_dir {
                write_pl_pool(dir, pool.as_ref())?;
                write_pl_checkpoint(
                    dir,
                    &path_str,
                    ExtractStage::Analyzing,
                    (chapter_no + 1) as usize,
                )?;
            }
            units_analyzed += 1;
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
                crate::failed_units::merge_failed_unit_labels(dir, "pl_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "pl_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "剧情循环 · {} 个窗口解析失败，见 pl_failed_units.json",
                        failed_units.len()
                    ),
                },
            );
        }

        if let Some(ref dir) = run_dir {
            write_pl_pool(dir, pool.as_ref())?;
        }

        if input.gc_all_defer_finalize {
            return Ok(ParagraphEffectExtractResult {
                paragraphs_analyzed: units_analyzed.max(chapters.len()),
                chapters_analyzed: units_analyzed.max(chapters.len()),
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
        let forced_slug =
            normalize_effect_slug(&normalize_source_key(&normalize_extract_source(&path_str)));

        emit_progress(
            &input.progress,
            ExtractProgress::Stage {
                label: "剧情循环 · 全书合并".into(),
            },
        );
        emit_progress(&input.progress, ExtractProgress::Merging);

        let pool_slice = pool_plot_loop_signals_slice(pool.as_ref());
        if pool_slice.is_empty() {
            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(dir.join("plot_loop_merge.json"), "[]");
                write_pl_checkpoint(
                    dir,
                    &path_str,
                    ExtractStage::Analyzing,
                    chapter_base + chapters.len(),
                )?;
            }
            return Err(EvolutionError::Message(
                "剧情循环 · 全书无有效信号，跳过入库（不写空壳卡）".into(),
            ));
        }
        let mut effects = self
            .merge_book(&source_title, &forced_slug, &pool_slice, &input)
            .await?;
        for e in &mut effects {
            normalize_pl_effect(e, &source_title);
            e.domain = DOMAIN_PLOT_LOOP.into();
            if e.slug.trim().is_empty() {
                e.slug = normalize_effect_slug(&e.name);
            }
        }

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("plot_loop_merge.json"),
                serde_json::to_string_pretty(&effects).unwrap_or_default(),
            );
        }

        let stats = auto_commit_domain(&path_str, run_dir.as_deref(), &effects, &[])?;
        let mut auto_commit = PeAutoCommitTotals::default();
        auto_commit.add(stats);

        let pending = PendingGlobalEffectsUpdate {
            source_path: normalize_extract_source(&path_str),
            source_title,
            effects: effects.clone(),
            paragraphs: vec![],
            run_checkpoint_path: run_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            committed: true,
        };

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("plot_loop_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            write_pl_checkpoint(
                dir,
                &path_str,
                ExtractStage::Done,
                chapter_base + chapters.len(),
            )?;
        }

        Ok(ParagraphEffectExtractResult {
            paragraphs_analyzed: units_analyzed.max(chapters.len()),
            chapters_analyzed: units_analyzed.max(chapters.len()),
            pending,
            run_dir,
            auto_commit,
        })
    }

    async fn analyze_window(
        &self,
        chapter_no: i64,
        window_text: &str,
        window_index: usize,
        window_total: usize,
        input: &EvolutionInput,
        unit_index: usize,
        unit_total: usize,
        chapter_title: &str,
    ) -> Result<Option<Value>, EvolutionError> {
        if input.gc_all_prefix_cache {
            let eng = self.templates.as_ref().ok_or_else(|| {
                EvolutionError::Message("全量前缀缓存布局需要模板引擎".into())
            })?;
            let ch = crate::chunk::ChapterSpan {
                title: chapter_title.to_string(),
                text: window_text.to_string(),
                start_char: 0,
                end_char: window_text.chars().count(),
            };
            let msgs = crate::gc_all::prompt::build_analyze_messages(
                eng,
                xujing_core::CraftExtractKind::PlotLoop,
                &ch,
                chapter_no,
                unit_index,
                unit_total,
                window_text,
                &json!({}),
            )?;
            return crate::strategy::stream_json_object_with_retry_messages(
                self.provider.as_ref(),
                input.chunk_llm(),
                msgs,
                &input.progress,
                input.cancel.as_ref(),
                "剧情循环分析",
                Some(&|v: &Value| {
                    v.is_object()
                        && v.get("plot_loop_signals")
                            .and_then(|c| c.as_array())
                            .is_some()
                }),
            )
            .await;
        }
        let user =
            self.render_chunk(chapter_no, window_text, window_index, window_total, input)?;
        stream_json_object_with_retry(
            self.provider.as_ref(),
            input.chunk_llm(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "剧情循环分析",
            Some(&|v: &Value| {
                v.is_object()
                    && v.get("plot_loop_signals")
                        .and_then(|c| c.as_array())
                        .is_some()
            }),
        )
        .await
    }

    async fn merge_book(
        &self,
        source_title: &str,
        forced_slug: &str,
        deltas: &[Value],
        input: &EvolutionInput,
    ) -> Result<Vec<GcEffectInput>, EvolutionError> {
        let batches: Vec<&[Value]> = deltas.chunks(PL_MERGE_BATCH).collect();
        let mut merged: Vec<GcEffectInput> = Vec::new();
        for (bi, batch) in batches.iter().enumerate() {
            let deltas_json = serde_json::to_string_pretty(batch).unwrap_or_else(|_| "[]".into());
            let deltas_json = if deltas_json.chars().count() > MERGE_INPUT_CAP_CHARS {
                let capped: Vec<Value> = batch.iter().map(cap_delta_source_refs).collect();
                serde_json::to_string_pretty(&capped).unwrap_or_else(|_| "[]".into())
            } else {
                deltas_json
            };
            let batch_label = format!("剧情循环合并 {}/{}", bi + 1, batches.len());
            let user = self.render_merge(
                source_title,
                forced_slug,
                &deltas_json,
                batches.len(),
                bi + 1,
                input,
            )?;
            let value = stream_json_object_with_retry(
                self.provider.as_ref(),
                input.llm_for_merge(),
                "你只输出合法 JSON 对象，不要 markdown 围栏。",
                &user,
                &input.progress,
                input.cancel.as_ref(),
                &batch_label,
                Some(&|v: &Value| {
                    v.get("effects")
                        .and_then(|c| c.as_array())
                        .map(|a| !a.is_empty())
                        .unwrap_or(false)
                }),
            )
            .await?;
            let batch_effects = match value {
                Some(v) => parse_effects_value(&v, DOMAIN_PLOT_LOOP),
                None => {
                    return Err(EvolutionError::Message(format!(
                        "{batch_label}输出解析失败（已重试）"
                    )));
                }
            };
            merge_effect_lists(&mut merged, batch_effects);
        }
        Ok(merged)
    }

    async fn merge_into_pool(
        &self,
        pool: Value,
        delta: &Value,
        chapter_no: i64,
        input: &EvolutionInput,
    ) -> Result<Value, EvolutionError> {
        let pool_json = serde_json::to_string_pretty(&pool).unwrap_or_else(|_| "{}".into());
        let delta_json = serde_json::to_string_pretty(delta).unwrap_or_else(|_| "{}".into());
        let user = self.render_merge_delta(&pool_json, &delta_json, chapter_no, input)?;
        let value = stream_json_object_with_retry(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "剧情循环增量合并",
            Some(&|v: &Value| {
                v.is_object()
                    && v.get("plot_loop_signals")
                        .and_then(|c| c.as_array())
                        .map(|a| !a.is_empty())
                        .unwrap_or(false)
            }),
        )
        .await?;
        let Some(v) = value else {
            return Err(EvolutionError::Message("增量合并输出解析失败（已重试）".into()));
        };
        Ok(v)
    }

    fn render_merge_delta(
        &self,
        pool_json: &str,
        delta_json: &str,
        chapter_no: i64,
        input: &EvolutionInput,
    ) -> Result<String, EvolutionError> {
        let source_title = input
            .path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("novel")
            .to_string();
        let ctx = json!({
            "pool_json": pool_json,
            "delta_json": delta_json,
            "chapter_no": format!("第{chapter_no}单元"),
            "source_title": source_title,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_plot_loop_merge_delta.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "【已有剧情循环池】\n{pool_json}\n\n【本单元增量 delta】\n{delta_json}\n\n请输出合并后的完整剧情循环池 JSON（含 _key，勿去专名）。"
        ))
    }

    fn render_chunk(
        &self,
        chapter_no: i64,
        chapter_text: &str,
        window_index: usize,
        window_total: usize,
        _input: &EvolutionInput,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "chapter_no": chapter_no,
            "chapter_text": chapter_text,
            "window_index": window_index,
            "window_total": window_total,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_plot_loop_chunk.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "提取剧情循环技法 delta（_key 留技法真名归并，其余去专名）。单元#{chapter_no}（{window_index}/{window_total}）\n\n{chapter_text}"
        ))
    }

    fn render_merge(
        &self,
        source_title: &str,
        forced_slug: &str,
        deltas_json: &str,
        batch_total: usize,
        batch_index: usize,
        _input: &EvolutionInput,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "source_title": source_title,
            "forced_slug": forced_slug,
            "deltas_json": deltas_json,
            "batch_total": batch_total,
            "batch_index": batch_index,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_plot_loop_merge.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "合并为去专名剧情循环技法卡，slug 基={forced_slug}，书={source_title}，第{batch_index}/{batch_total}批\n{deltas_json}"
        ))
    }
}

fn write_pl_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("plot_loop");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}

fn write_pl_pool(run_dir: &Path, pool: Option<&Value>) -> Result<(), EvolutionError> {
    let text = match pool {
        Some(v) => serde_json::to_string_pretty(v)
            .map_err(|e| EvolutionError::Message(format!("pool 序列化失败：{e}")))?,
        None => "null".to_string(),
    };
    std::fs::write(run_dir.join("plot_loop_pool.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 plot_loop_pool 失败：{e}")))
}

fn load_pl_pool(run_dir: &Path) -> Option<Value> {
    let p = run_dir.join("plot_loop_pool.json");
    match std::fs::read_to_string(p) {
        Ok(text) => {
            let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if v.is_null() {
                None
            } else {
                Some(v)
            }
        }
        Err(_) => None,
    }
}

fn read_pl_novel(path_str: &str, project_root: Option<&str>) -> Result<String, EvolutionError> {
    let p = Path::new(path_str);
    if p.is_file() {
        return read_novel_file(p);
    }
    if let Some(root) = project_root {
        let cand = Path::new(root).join(path_str);
        if cand.is_file() {
            return read_novel_file(&cand);
        }
        let leaf = p.file_name().map(PathBuf::from).unwrap_or_default();
        let cand2 = Path::new(root).join("extractor").join(&leaf);
        if cand2.is_file() {
            return read_novel_file(&cand2);
        }
    }
    Err(EvolutionError::Message(format!(
        "找不到小说文件：{path_str}（剧情循环技法续跑）"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::convert::MAX_SOURCE_REFS;
    use convert::{
        fallback_plot_loop_effect, inject_unit_no, merge_window_delta, normalize_pl_effect,
        pool_plot_loop_signals_slice,
    };
    use futures::stream;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use xujing_db::GcEffectInput;
    use xujing_llm::{
        LlmCompleteResult, LlmError, LlmProvider, LlmRequest, LlmStream, LlmStreamEvent,
    };

    struct FixedProvider {
        text: String,
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl LlmProvider for FixedProvider {
        fn name(&self) -> &str {
            "fixed"
        }

        async fn complete(&self, _request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
            Ok(LlmCompleteResult {
                content: self.text.clone(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            })
        }

        async fn stream(&self, _request: &LlmRequest) -> Result<LlmStream, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let events = vec![
                Ok(LlmStreamEvent::ContentDelta {
                    text: self.text.clone(),
                }),
                Ok(LlmStreamEvent::Finished {
                    finish_reason: Some("stop".into()),
                }),
            ];
            Ok(Box::pin(stream::iter(events)))
        }
    }

    fn stub_input() -> EvolutionInput {
        EvolutionInput {
            path: Some("extractor/sample.txt".into()),
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(10_000),
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: crate::ExtractUnitMode::Chapter,
            project_root: None,
            cancel: None,
            progress: None,
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        }
    }

    #[test]
    fn chunk_render_injects_unit_text() {
        let ex = PlotLoopExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let s = ex.render_chunk(3, "正文示例", 1, 2, &stub_input()).unwrap();
        assert!(s.contains("正文示例"), "正文应注入：{s}");
        assert!(s.contains("3"), "单元号应注入：{s}");
    }

    #[test]
    fn merge_render_injects_deltas_and_title() {
        let ex = PlotLoopExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let deltas = json!([{"_key": "远景跨卷", "name": "远景·跨卷铺垫"}]).to_string();
        let s = ex
            .render_merge("sample", "slug", &deltas, 3, 1, &stub_input())
            .unwrap();
        assert!(s.contains("远景跨卷"), "deltas 应注入：{s}");
        assert!(s.contains("sample"));
        assert!(s.contains("1/3"), "分批信息应注入：{s}");
    }

    #[test]
    fn fallback_effect_shape() {
        let e = fallback_plot_loop_effect("某书", "some-slug", &[]);
        assert_eq!(e.domain, DOMAIN_PLOT_LOOP);
        assert_eq!(e.slug, "some-slug");
        assert!(e.name.contains("某书"));
        assert_eq!(e.variants.len(), 1);
        assert!(e.profile_json.contains("family"));
    }

    #[test]
    fn normalize_effect_appends_source_note_once() {
        let mut e = GcEffectInput {
            name: "测".into(),
            slug: "s".into(),
            profile_json: json!({
                "notes": "首行",
                "example_anon": "“卷首抛钩。”",
            })
            .to_string(),
            ..Default::default()
        };
        normalize_pl_effect(&mut e, "遮天");
        let p: Value = serde_json::from_str(&e.profile_json).unwrap();
        assert!(p["notes"].as_str().unwrap().ends_with("来源：《遮天》"));
        normalize_pl_effect(&mut e, "遮天");
        let p2: Value = serde_json::from_str(&e.profile_json).unwrap();
        assert_eq!(
            p2["notes"]
                .as_str()
                .unwrap()
                .matches("来源：《遮天》")
                .count(),
            1
        );

        let mut e_arr = GcEffectInput {
            name: "测".into(),
            slug: "s".into(),
            profile_json: json!({ "notes": ["首行", "来源补充"] }).to_string(),
            ..Default::default()
        };
        normalize_pl_effect(&mut e_arr, "遮天");
        let p_arr: Value = serde_json::from_str(&e_arr.profile_json).unwrap();
        assert_eq!(
            p_arr["notes"].as_str().unwrap(),
            "首行\n来源补充\n来源：《遮天》",
            "数组 notes 应收成字符串并追加来源行"
        );
    }

    #[test]
    fn merge_window_deltas_merges_by_key() {
        let mut base = json!({
            "plot_loop_signals": [
                {"_key": "螺旋上升", "name": "螺旋·境界层级逐轮抬升", "escalation": "境界",
                 "do": ["升级维度可感知"], "notes": "公共：每轮兑现换档", "source_refs": ["装箱1"]}
            ]
        });
        let later = json!({
            "plot_loop_signals": [
                {"_key": "螺旋上升", "escalation": "境界", "hook_renewal": "每轮抛新规则",
                 "do": ["升级维度可感知", "兑现换档次"], "notes": "公共：每轮兑现换档\n来源补充",
                 "source_refs": ["装箱2"]},
                {"_key": "破环防腻", "name": "变奏·打破同构循环", "break_cycle": "连续两轮后插变奏"}
            ]
        });
        merge_window_delta(&mut base, &later);
        let items = base["plot_loop_signals"].as_array().unwrap();
        assert_eq!(items.len(), 2, "两窗条目应合并去重：{items:?}");
        let first = items.iter().find(|c| c["_key"] == "螺旋上升").unwrap();
        assert_eq!(first["do"].as_array().unwrap().len(), 2, "do 按序去重并集");
        assert_eq!(first["hook_renewal"], "每轮抛新规则", "缺失字段补充");
        assert_eq!(first["name"], "螺旋·境界层级逐轮抬升", "其余字段以先出现为准");
        assert_eq!(
            first["notes"].as_str().unwrap(),
            "公共：每轮兑现换档\n来源补充",
            "notes 字符串按行去重并集"
        );
        let refs: Vec<&str> = first["source_refs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        assert_eq!(refs, vec!["装箱1", "装箱2"], "source_refs 追加");
        assert!(items.iter().any(|c| c["_key"] == "破环防腻"));

        let later_arr = json!({
            "plot_loop_signals": [
                {"_key": "螺旋上升", "notes": ["来源补充", "后窗数组"]}
            ]
        });
        merge_window_delta(&mut base, &later_arr);
        let first = base["plot_loop_signals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["_key"] == "螺旋上升")
            .unwrap();
        assert_eq!(
            first["notes"].as_str().unwrap(),
            "公共：每轮兑现换档\n来源补充\n后窗数组",
            "后窗数组 notes 应按行并入字符串"
        );
    }

    #[test]
    fn inject_unit_no_writes_missing_only() {
        let mut delta = json!({
            "plot_loop_signals": [
                {"_key": "a"},
                {"_key": "b", "source_refs": ["模型输出"]}
            ]
        });
        inject_unit_no(&mut delta, 3, false);
        assert_eq!(delta["plot_loop_signals"][0]["source_refs"][0], "第3章");
        assert_eq!(
            delta["plot_loop_signals"][1]["source_refs"][0],
            "模型输出",
            "已有不覆盖"
        );

        let mut delta2 = json!({"plot_loop_signals": [{"_key": "c"}]});
        inject_unit_no(&mut delta2, 5, true);
        assert_eq!(delta2["plot_loop_signals"][0]["source_refs"][0], "装箱5");

        let mut delta3 = json!({"plot_loop_signals": [{"_key": "d", "source_refs": []}]});
        inject_unit_no(&mut delta3, 7, false);
        assert_eq!(
            delta3["plot_loop_signals"][0]["source_refs"][0],
            "第7章",
            "空数组应补注入"
        );
    }

    #[test]
    fn cap_delta_source_refs_caps_flat_merge_item() {
        let refs: Vec<Value> = (0..50).map(|i| json!(format!("r{i}"))).collect();
        let item = json!({"_key": "a", "source_refs": refs});
        let capped = cap_delta_source_refs(&item);
        let out = capped["source_refs"].as_array().unwrap();
        assert_eq!(out.len(), MAX_SOURCE_REFS, "平铺 signal 的 source_refs 应截流");
        assert_eq!(out[0], "r10");
        assert_eq!(out[out.len() - 1], "r49");

        let nested = json!({
            "plot_loop_signals": [{"_key": "b", "source_refs": (0..45).map(|i| json!(format!("n{i}"))).collect::<Vec<_>>()}]
        });
        let capped_nested = cap_delta_source_refs(&nested);
        assert_eq!(
            capped_nested["plot_loop_signals"][0]["source_refs"]
                .as_array()
                .unwrap()
                .len(),
            MAX_SOURCE_REFS
        );
    }

    #[tokio::test]
    async fn merge_into_pool_rejects_non_json_output() {
        let ex = PlotLoopExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let pool = json!({"plot_loop_signals": [{"_key": "a"}]});
        let delta = json!({"plot_loop_signals": [{"_key": "b"}]});
        let res = ex
            .merge_into_pool(pool.clone(), &delta, 3, &stub_input())
            .await;
        assert!(res.is_err(), "Stub 输出非 JSON 时应返回 Err：{res:?}");

        let mut acc = pool.clone();
        merge_window_delta(&mut acc, &delta);
        let items = acc["plot_loop_signals"].as_array().unwrap();
        assert_eq!(items.len(), 2, "降级归并后两条目共存");
        assert!(items.iter().any(|c| c["_key"] == "b"));
    }

    #[test]
    fn pool_roundtrip_write_load() {
        let dir = std::env::temp_dir().join(format!("pl_pool_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pool = json!({"plot_loop_signals": [{"_key": "a"}]});
        write_pl_pool(&dir, Some(&pool)).unwrap();
        let loaded = load_pl_pool(&dir).expect("应能加载 pool");
        assert_eq!(loaded, pool);
        write_pl_pool(&dir, None).unwrap();
        assert!(load_pl_pool(&dir).is_none(), "写 null 后应加载为 None");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pool_slice_takes_plot_loop_signals_array() {
        let pool = json!({
            "plot_loop_signals": [
                {"_key": "a"},
                {"_key": "b"},
                {"_key": "c"},
            ],
        });
        let slice = pool_plot_loop_signals_slice(Some(&pool));
        assert_eq!(slice.len(), 3, "应取出平铺数组而非整池 1 个元素");
        assert_eq!(slice[1]["_key"], "b");
        let empty = pool_plot_loop_signals_slice(Some(&json!({"other": []})));
        assert!(empty.is_empty(), "缺失/空 plot_loop_signals 应为空 Vec");
        assert!(pool_plot_loop_signals_slice(None).is_empty(), "None 池应为空 Vec");
    }

    #[tokio::test]
    async fn merge_book_batches_and_merges_across_batches() {
        let deltas: Vec<Value> = (0..PL_MERGE_BATCH + 20)
            .map(|i| {
                json!({
                    "_key": format!("家族{i}"),
                    "name": format!("剧情循环·实现{i}"),
                    "source_refs": [format!("第{}章", i + 1)],
                })
            })
            .collect();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FixedProvider {
            text: r#"{"effects":[{"name":"并卡A","when_to_use":"t","prompt_block":"p","domain":"plot_loop","variants":[]}]}"#
                .into(),
            calls: calls.clone(),
        };
        let ex = PlotLoopExtractor::new(Arc::new(provider));
        let out = ex
            .merge_book("sample", "slug", &deltas, &stub_input())
            .await
            .expect("两批均返回合法 effects 时应成功");
        assert!(!out.is_empty(), "应至少合并出一张卡");
        assert!(
            calls.load(Ordering::SeqCst) >= 2,
            "{} 条 delta 应至少分两批合并",
            deltas.len()
        );
    }

    #[tokio::test]
    async fn merge_book_retry_exhausted_returns_err() {
        let deltas = vec![json!({"_key": "a"})];
        let provider = FixedProvider {
            text: "这不是 JSON 文本".into(),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let ex = PlotLoopExtractor::new(Arc::new(provider));
        let res = ex
            .merge_book("sample", "slug", &deltas, &stub_input())
            .await;
        assert!(res.is_err(), "重试耗尽应返回 Err：{res:?}");
    }
}
