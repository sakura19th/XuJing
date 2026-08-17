//! 人物案例提取：按章或 token 装箱逐单元提取角色案例 delta → 全书归并为去专名类型化角色卡
//! → 写入全局库 domain=character_case。

use crate::chapter_outline::{
    auto_commit_domain, cancelled, default_templates_dir, normalize_extract_source,
    parse_effects_value, prepare_run_dir,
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
    normalize_effect_slug, normalize_source_key, GcEffectInput, GcVariantInput,
    PendingGlobalEffectsUpdate, DOMAIN_CHARACTER_CASE,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 装箱单元超过默认阈值时用 `soft_windows` 切窗逐窗分析（token 数，粗估 chars/4）。
const DEFAULT_WINDOW_TOKENS: u32 = 80_000;
/// 传给 merge 模板的 deltas_json 上限字符数，超限则每角色 development 截流。
const MERGE_INPUT_CAP_CHARS: usize = 300_000;
/// merge 截流时每角色保留的 development 条数（取最近 N 条）。
const MAX_DEVELOPMENT_ITEMS: usize = 40;

pub struct CharacterCaseExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl CharacterCaseExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for CharacterCaseExtractor {
    fn name(&self) -> &str {
        "extractor_character_case"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "人物案例请使用 CharacterCaseExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl CharacterCaseExtractor {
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str, "cc"))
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
            EvolutionError::Message(format!("创建人物案例 run 目录失败：{e}"))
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
            write_cc_checkpoint(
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
                "人物案例 run 缺少 checkpoint.json：{}",
                run_dir.display()
            ))
        })?;
        let retry_units = load_failed_unit_nos(&run_dir, "cc_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;
        if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "人物案例 run 已完成：{}",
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
                    "人物案例续跑缺少小说路径，请重新 /gc run cc <文件>".into(),
                )
            })?;
        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());

        let text = read_cc_novel(&path_str, input.project_root.as_deref())?;
        let pool = load_cc_pool(&run_dir).or_else(|| load_cc_legacy_deltas_fold(&run_dir));
        let next = cp.next_chunk_index.max(1);
        let retry_only = was_done && !retry_units.is_empty();
        write_cc_checkpoint(&run_dir, &path_str, ExtractStage::Analyzing, next)?;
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

        // 单元内切窗阈值（字符）：Some(0) 由调用方 clamp 后传 0=不切窗；None=默认。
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
                    write_cc_pool(dir, pool.as_ref())?;
                    write_cc_checkpoint(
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
                    label: format!("人物案例 · 第{chapter_no}{unit_word}分析"),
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
                inject_development_chapter(&mut d, chapter_no, is_token_chunk);
                // 每轮 LLM 增量合并进累积池；失败确定性降级为按 _key 归并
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
                // 每单元合并后落盘 pool，便于中断后续跑
                write_cc_pool(dir, pool.as_ref())?;
                write_cc_checkpoint(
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
                crate::failed_units::merge_failed_unit_labels(dir, "cc_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "cc_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "人物案例 · {} 个窗口解析失败，见 cc_failed_units.json",
                        failed_units.len()
                    ),
                },
            );
        }

        if let Some(ref dir) = run_dir {
            write_cc_pool(dir, pool.as_ref())?;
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
                label: "人物案例 · 全书合并".into(),
            },
        );
        emit_progress(&input.progress, ExtractProgress::Merging);

        let pool_slice = pool
            .as_ref()
            .and_then(|p| p.get("characters").and_then(|v| v.as_array()).cloned())
            .unwrap_or_default();
        let mut effects = self
            .merge_book(&source_title, &forced_slug, &pool_slice, &input)
            .await?;
        if effects.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: "人物案例 · LLM 合并失败，使用累积角色池确定性入库".into(),
                },
            );
            effects.push(fallback_character_case_effect(
                &source_title,
                &forced_slug,
                pool.as_ref(),
            ));
        }
        for e in &mut effects {
            normalize_cc_effect(e, &source_title);
            e.domain = DOMAIN_CHARACTER_CASE.into();
            if e.slug.trim().is_empty() {
                e.slug = normalize_effect_slug(&e.name);
            }
        }

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("character_case_merge.json"),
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
                dir.join("character_case_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            write_cc_checkpoint(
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
                xujing_core::CraftExtractKind::CharacterCase,
                &ch,
                chapter_no,
                unit_index,
                unit_total,
                window_text,
                &json!({"focus_character": input.focus_character}),
            )?;
            return crate::strategy::stream_json_object_with_retry_messages(
                self.provider.as_ref(),
                input.chunk_llm(),
                msgs,
                &input.progress,
                input.cancel.as_ref(),
                "人物案例分析",
                Some(&|v: &Value| {
                    v.is_object()
                        && v.get("characters")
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
            "人物案例分析",
            Some(&|v: &Value| {
                v.is_object()
                    && v.get("characters")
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
        let deltas_json = serde_json::to_string_pretty(deltas).unwrap_or_else(|_| "[]".into());
        let deltas_json = if deltas_json.chars().count() > MERGE_INPUT_CAP_CHARS {
            let capped: Vec<Value> = deltas.iter().map(cap_delta_development).collect();
            serde_json::to_string_pretty(&capped).unwrap_or_else(|_| "[]".into())
        } else {
            deltas_json
        };
        let user = self.render_merge(source_title, forced_slug, &deltas_json, input)?;
        let value = stream_json_object_with_retry(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "人物案例合并",
            Some(&|v: &Value| {
                v.get("effects")
                    .and_then(|c| c.as_array())
                    .map(|a| !a.is_empty())
                    .unwrap_or(false)
            }),
        )
        .await?;
        let Some(v) = value else {
            return Ok(Vec::new());
        };
        Ok(parse_effects_value(&v, DOMAIN_CHARACTER_CASE))
    }

    /// 每单元增量合并：用 LLM 把新单元 delta 合并进累积角色池。
    /// 返回合并后的新 pool；合并失败（解析失败/输出不含 characters 数组）返回 Err，由调用方确定性降级。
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
            "人物案例增量合并",
            Some(&|v: &Value| {
                v.is_object()
                    && v.get("characters")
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
        let focus = input
            .focus_character
            .clone()
            .unwrap_or_default()
            .trim()
            .to_string();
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
            "focus_character": focus,
            "source_title": source_title,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_character_case_merge_delta.jinja", &ctx) {
                return Ok(s);
            }
        }
        let focus_note = if focus.is_empty() {
            String::new()
        } else {
            format!("\n聚焦角色：{focus}")
        };
        Ok(format!(
            "【已有角色池】\n{pool_json}\n\n【本单元增量 delta】\n{delta_json}\n\n请输出合并后的完整角色池 JSON（含 _key，勿去专名）。{focus_note}"
        ))
    }

    fn render_chunk(
        &self,
        chapter_no: i64,
        chapter_text: &str,
        window_index: usize,
        window_total: usize,
        input: &EvolutionInput,
    ) -> Result<String, EvolutionError> {
        let focus = input
            .focus_character
            .clone()
            .unwrap_or_default()
            .trim()
            .to_string();
        let ctx = json!({
            "chapter_no": chapter_no,
            "chapter_text": chapter_text,
            "window_index": window_index,
            "window_total": window_total,
            "focus_character": focus,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_character_case_chunk.jinja", &ctx) {
                return Ok(s);
            }
        }
        let focus_note = if focus.is_empty() {
            String::new()
        } else {
            format!("\n聚焦角色：{focus}")
        };
        Ok(format!(
            "提取角色案例 delta（_key 留真名归并，其余去专名）。单元#{chapter_no}（{window_index}/{window_total}）{focus_note}\n\n{chapter_text}"
        ))
    }

    fn render_merge(
        &self,
        source_title: &str,
        forced_slug: &str,
        deltas_json: &str,
        input: &EvolutionInput,
    ) -> Result<String, EvolutionError> {
        let focus = input
            .focus_character
            .clone()
            .unwrap_or_default()
            .trim()
            .to_string();
        let ctx = json!({
            "source_title": source_title,
            "forced_slug": forced_slug,
            "deltas_json": deltas_json,
            "focus_character": focus,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_character_case_merge.jinja", &ctx) {
                return Ok(s);
            }
        }
        let focus_note = if focus.is_empty() {
            String::new()
        } else {
            format!("\n聚焦角色：{focus}")
        };
        Ok(format!(
            "合并为去专名角色案例卡，slug 基={forced_slug}，书={source_title}{focus_note}\n{deltas_json}"
        ))
    }
}

/// 合并同一单元多窗 delta：以首个为基，后续窗的 `characters` 按 `_key` 归并进基对象。
fn merge_window_delta(base: &mut Value, later: &Value) {
    if !base.is_object() {
        *base = json!({"characters": []});
    }
    let Some(later_chars) = later.get("characters").and_then(|c| c.as_array()) else {
        return;
    };
    if base.get("characters").and_then(|c| c.as_array()).is_none() {
        base["characters"] = Value::Array(Vec::new());
    }
    let mut merged = base["characters"].as_array().cloned().unwrap_or_default();
    for ch in later_chars {
        let key = ch.get("_key").and_then(|k| k.as_str()).unwrap_or("");
        if !key.is_empty() {
            if let Some(existing) = merged.iter_mut().find(|c| {
                c.get("_key").and_then(|k| k.as_str()).unwrap_or("") == key
            }) {
                merge_character_into(existing, ch);
                continue;
            }
        }
        merged.push(ch.clone());
    }
    base["characters"] = Value::Array(merged);
}

/// 把后续窗单个角色归并进已存在角色：`development` 追加、`traits.labels` 按序去重并集，
/// 其余字段以先出现为准（不覆盖基对象）。
fn merge_character_into(existing: &mut Value, incoming: &Value) {
    if existing.get("development").and_then(|d| d.as_array()).is_none() {
        existing["development"] = Value::Array(Vec::new());
    }
    if let Some(dev) = incoming.get("development").and_then(|d| d.as_array()) {
        if let Some(dst) = existing.get_mut("development").and_then(|d| d.as_array_mut()) {
            dst.extend(dev.iter().cloned());
        }
    }

    if let Some(in_labels) = incoming
        .get("traits")
        .and_then(|t| t.get("labels"))
        .and_then(|l| l.as_array())
    {
        if existing.get("traits").is_none() {
            existing["traits"] = json!({"labels": []});
        }
        if existing["traits"].get("labels").is_none() {
            existing["traits"]["labels"] = Value::Array(Vec::new());
        }
        if let Some(dst) = existing["traits"].get_mut("labels").and_then(|l| l.as_array_mut()) {
            for label in in_labels {
                let s = label.as_str().unwrap_or_default();
                if !dst.iter().any(|x| x.as_str() == Some(s)) {
                    dst.push(label.clone());
                }
            }
        }
    }
}

/// 确定性注入 `characters[].development[].chapter`：装箱模式「装箱N」，按章模式章号；
/// 仅填充尚无 chapter 字段的条目（避免覆盖模型输出）。
fn inject_development_chapter(delta: &mut Value, chapter_no: i64, token_chunk: bool) {
    let chapter_label = if token_chunk {
        format!("装箱{chapter_no}")
    } else {
        chapter_no.to_string()
    };
    let Some(chars) = delta.get_mut("characters").and_then(|c| c.as_array_mut()) else {
        return;
    };
    for ch in chars.iter_mut() {
        let Some(devs) = ch.get_mut("development").and_then(|d| d.as_array_mut()) else {
            continue;
        };
        for dev in devs.iter_mut() {
            if dev.get("chapter").is_none() {
                dev["chapter"] = Value::String(chapter_label.clone());
            }
        }
    }
}

/// merge 后逐 effect 规范化：relation type 归一、来源 notes 注入、quotes_anon 去引号。
fn normalize_cc_effect(effect: &mut GcEffectInput, source_title: &str) {
    let Ok(mut profile) = serde_json::from_str::<Value>(&effect.profile_json) else {
        return;
    };
    if let Some(rel) = profile.get_mut("relation_to_protagonist") {
        if let Some(t) = rel.get("type").and_then(|v| v.as_str()) {
            if t.contains("self") {
                rel["type"] = Value::String("self".into());
            }
        }
    }
    append_source_note(&mut profile, source_title);
    if let Some(q) = profile.get("quotes_anon").and_then(|v| v.as_str()) {
        profile["quotes_anon"] = Value::String(strip_matching_quotes(q));
    }
    if let Some(traits) = profile.get_mut("traits") {
        if let Some(q) = traits.get("quotes_anon").and_then(|v| v.as_str()) {
            traits["quotes_anon"] = Value::String(strip_matching_quotes(q));
        }
    }
    effect.profile_json = profile.to_string();
}

/// 确定性追加 `来源：《title》` 行到 profile_json.notes；已有同行则跳过，多行用 \n 分隔。
fn append_source_note(profile: &mut Value, source_title: &str) {
    let source_line = format!("来源：《{source_title}》");
    match profile.get_mut("notes") {
        Some(notes) => {
            if let Some(text) = notes.as_str() {
                if text.lines().any(|l| l.trim() == source_line) {
                    return;
                }
                let merged = if text.trim().is_empty() {
                    source_line
                } else {
                    format!("{}\n{}", text.trim_end(), source_line)
                };
                *notes = Value::String(merged);
            }
        }
        None => {
            profile["notes"] = Value::String(source_line);
        }
    }
}

/// 仅当字符串整体被配对引号包裹时去掉首尾引号（ASCII 双引/单引与中文引号）。
fn strip_matching_quotes(raw: &str) -> String {
    let chars: Vec<char> = raw.trim().chars().collect();
    if chars.len() < 2 {
        return chars.into_iter().collect();
    }
    let (first, last) = (chars[0], chars[chars.len() - 1]);
    let paired = match (first, last) {
        ('"', '"') | ('\'', '\'') | ('“', '”') | ('‘', '’') => true,
        _ => false,
    };
    if !paired {
        return chars.into_iter().collect();
    }
    chars[1..chars.len() - 1]
        .iter()
        .collect::<String>()
        .trim()
        .to_string()
}

/// merge 输入保护：每角色 `development` 只保留最近 40 条（保留 phase/change/chapter）。
fn cap_delta_development(delta: &Value) -> Value {
    let mut out = delta.clone();
    let Some(chars) = out.get_mut("characters").and_then(|c| c.as_array_mut()) else {
        return out;
    };
    for ch in chars.iter_mut() {
        let Some(devs) = ch.get_mut("development").and_then(|d| d.as_array_mut()) else {
            continue;
        };
        if devs.len() > MAX_DEVELOPMENT_ITEMS {
            let start = devs.len() - MAX_DEVELOPMENT_ITEMS;
            devs.drain(0..start);
        }
    }
    out
}

/// 全书 LLM 合并失败或空池时的确定性卡。
/// - pool 有非空 `characters`：把累积角色池整体写入 profile_json 保真入库（含专名），
///   并注入降级标记 notes 与「骨架摘要」variant。
/// - pool 为空：仅占位，notes 说明无数据可写（避免「假成功」空壳）。
fn fallback_character_case_effect(title: &str, slug: &str, pool: Option<&Value>) -> GcEffectInput {
    let Some(pool) = pool.filter(|v| {
        v.get("characters")
            .and_then(|c| c.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false)
    }) else {
        let profile = json!({
            "notes": "提取结果为空，无角色数据可入库；请重跑提取",
        });
        return GcEffectInput {
            name: format!("{title}·人物案例"),
            slug: slug.to_string(),
            when_to_use: "本书角色案例提示".into(),
            prompt_block: "写作时参考已提取的人物案例（去专名代号）".into(),
            domain: DOMAIN_CHARACTER_CASE.into(),
            profile_json: profile.to_string(),
            variants: vec![GcVariantInput {
                label: "骨架摘要".into(),
                structure: "待重跑提取以生成完整角色卡".into(),
                ..Default::default()
            }],
        };
    };
    character_case_effect_from_pool(title, slug, pool)
}

/// 从累积角色池确定性构造人物案例卡（LLM 全书合并失败时保真入库，不丢已提取数据）。
/// pool 结构 `{"characters":[{"_key":..., "development":[...], ...}]}`，整体写入 profile_json，
/// 顶层追加 `notes` 降级标记行；variants 生成一条「骨架摘要」。
pub fn character_case_effect_from_pool(title: &str, slug: &str, pool: &Value) -> GcEffectInput {
    let mut profile = pool.clone();
    append_cc_pool_note(&mut profile);
    GcEffectInput {
        name: format!("{title}·人物案例"),
        slug: slug.to_string(),
        when_to_use: "本书角色案例提示".into(),
        prompt_block: "写作时参考已提取的人物案例（去专名代号）".into(),
        domain: DOMAIN_CHARACTER_CASE.into(),
        profile_json: serde_json::to_string(&profile).unwrap_or_else(|_| pool.to_string()),
        variants: vec![GcVariantInput {
            label: "骨架摘要".into(),
            structure: cc_pool_structure_summary(pool),
            source_refs: "pool".into(),
            ..Default::default()
        }],
    }
}

const CC_FALLBACK_POOL_NOTE: &str =
    "（全书 LLM 合并失败，已用累积角色池确定性入库；含专名，待人工去专名整理）";

fn append_cc_pool_note(profile: &mut Value) {
    let Some(map) = profile.as_object_mut() else {
        return;
    };
    let existing = map
        .get("notes")
        .and_then(|n| n.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let notes = if existing.is_empty() {
        CC_FALLBACK_POOL_NOTE.to_string()
    } else if existing.contains(CC_FALLBACK_POOL_NOTE) {
        existing
    } else {
        format!("{existing}\n{CC_FALLBACK_POOL_NOTE}")
    };
    map.insert("notes".into(), Value::String(notes));
}

/// 摘要各角色名与阶段数，如「吕阳 41 阶段；初圣 3 阶段」。
fn cc_pool_structure_summary(pool: &Value) -> String {
    let Some(chars) = pool.get("characters").and_then(|c| c.as_array()) else {
        return "待重跑合并以生成完整角色卡".into();
    };
    let parts: Vec<String> = chars
        .iter()
        .map(|c| {
            let key = c.get("_key").and_then(|k| k.as_str()).unwrap_or("?");
            let n = c
                .get("development")
                .and_then(|d| d.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            format!("{key} {n} 阶段")
        })
        .collect();
    if parts.is_empty() {
        "待重跑合并以生成完整角色卡".into()
    } else {
        parts.join("；")
    }
}

fn write_cc_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("character_case");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}

fn write_cc_pool(run_dir: &Path, pool: Option<&Value>) -> Result<(), EvolutionError> {
    let text = match pool {
        Some(v) => serde_json::to_string_pretty(v)
            .map_err(|e| EvolutionError::Message(format!("pool 序列化失败：{e}")))?,
        None => "null".to_string(),
    };
    std::fs::write(run_dir.join("character_case_pool.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 character_case_pool 失败：{e}")))
}

fn load_cc_pool(run_dir: &Path) -> Option<Value> {
    let p = run_dir.join("character_case_pool.json");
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

/// 兼容旧 run 目录：若无 pool 文件但存在旧 deltas 数组，则确定性折叠成 pool。
fn load_cc_legacy_deltas_fold(run_dir: &Path) -> Option<Value> {
    if run_dir.join("character_case_pool.json").exists() {
        return None;
    }
    let p = run_dir.join("character_case_deltas.json");
    let Ok(text) = std::fs::read_to_string(p) else {
        return None;
    };
    let deltas: Vec<Value> = serde_json::from_str(&text).ok()?;
    if deltas.is_empty() {
        return None;
    }
    let mut acc: Option<Value> = None;
    for d in deltas {
        match acc.as_mut() {
            Some(base) => merge_window_delta(base, &d),
            None => acc = Some(d),
        }
    }
    acc
}

fn read_cc_novel(path_str: &str, project_root: Option<&str>) -> Result<String, EvolutionError> {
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
        "找不到小说文件：{path_str}（人物案例续跑）"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_input(focus: Option<&str>) -> EvolutionInput {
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
            focus_character: focus.map(str::to_string),
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        }
    }

    #[test]
    fn chunk_render_injects_focus_character() {
        let ex = CharacterCaseExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let s = ex
            .render_chunk(12, "正文示例", 1, 3, &stub_input(Some("张羽")))
            .unwrap();
        assert!(s.contains("指定角色"), "聚焦角色应被注入：{s}");
        let s2 = ex.render_chunk(12, "正文示例", 1, 3, &stub_input(None)).unwrap();
        assert!(!s2.contains("指定角色"), "未指定聚焦角色时不应注入：{s2}");
        assert!(s2.contains("12"), "章号应被注入");
    }

    #[test]
    fn merge_render_injects_focus_and_deltas() {
        let ex = CharacterCaseExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let deltas = json!([{"characters": [{"_key": "张羽"}]}]).to_string();
        let s = ex
            .render_merge("sample", "slug", &deltas, &stub_input(Some("张羽")))
            .unwrap();
        assert!(s.contains("张羽"), "deltas 应注入：{s}");
        let s2 = ex
            .render_merge("sample", "slug", &deltas, &stub_input(None))
            .unwrap();
        assert!(s2.contains("sample"));
    }

    #[test]
    fn fallback_effect_shape() {
        let e = fallback_character_case_effect("某书", "some-slug", None);
        assert_eq!(e.domain, DOMAIN_CHARACTER_CASE);
        assert_eq!(e.slug, "some-slug");
        assert!(e.name.contains("某书"));
        assert_eq!(e.variants.len(), 1);
        assert!(
            e.profile_json.contains("提取结果为空"),
            "空池占位应说明无数据：{}",
            e.profile_json
        );
    }

    #[test]
    fn fallback_effect_from_pool_preserves_data() {
        let pool = json!({
            "characters": [
                {"_key": "吕阳", "development": [{"phase": "p1"}, {"phase": "p2"}], "tier": "protagonist"},
                {"_key": "初圣", "development": [{"phase": "p1"}], "tier": "antagonist"}
            ]
        });
        let e = character_case_effect_from_pool("某书", "some-slug", &pool);
        assert_eq!(e.domain, DOMAIN_CHARACTER_CASE);
        assert_eq!(e.slug, "some-slug");
        let profile: Value = serde_json::from_str(&e.profile_json).unwrap();
        let chars = profile["characters"].as_array().unwrap();
        assert_eq!(chars.len(), 2, "pool 应整体保真写入");
        assert_eq!(chars[0]["_key"], "吕阳");
        assert_eq!(
            profile["notes"]
                .as_str()
                .unwrap()
                .contains("全书 LLM 合并失败"),
            true,
            "应注入降级标记 notes"
        );
        let v = &e.variants[0];
        assert_eq!(v.label, "骨架摘要");
        assert_eq!(v.source_refs, "pool");
        assert!(
            v.structure.contains("吕阳 2 阶段"),
            "structure 应含角色名与阶段数：{}",
            v.structure
        );
        assert!(v.structure.contains("初圣 1 阶段"));
    }

    #[test]
    fn fallback_effect_empty_pool_placeholder() {
        let e = fallback_character_case_effect("某书", "some-slug", Some(&json!({"characters": []})));
        assert!(e.profile_json.contains("提取结果为空"));
        assert_eq!(e.variants[0].structure, "待重跑提取以生成完整角色卡");
    }

    #[test]
    fn normalize_effect_fixes_relation_notes_and_quotes() {
        let mut e = GcEffectInput {
            name: "测".into(),
            slug: "s".into(),
            profile_json: json!({
                "relation_to_protagonist": {"type": "self/as_protagonist", "strength": "自身"},
                "notes": "首行",
                "quotes_anon": "“她来了。”",
                "traits": {"labels": ["冷静"], "quotes_anon": "'台词示例'"},
            })
            .to_string(),
            ..Default::default()
        };
        normalize_cc_effect(&mut e, "诡秘之主");
        let p: Value = serde_json::from_str(&e.profile_json).unwrap();
        assert_eq!(p["relation_to_protagonist"]["type"], "self");
        assert_eq!(p["relation_to_protagonist"]["strength"], "自身");
        let notes = p["notes"].as_str().unwrap();
        assert!(notes.starts_with("首行"));
        assert!(notes.ends_with("来源：《诡秘之主》"));
        assert_eq!(p["quotes_anon"], "她来了。");
        assert_eq!(p["traits"]["quotes_anon"], "台词示例");
        // 重复调用不重复追加来源行
        normalize_cc_effect(&mut e, "诡秘之主");
        let p2: Value = serde_json::from_str(&e.profile_json).unwrap();
        let notes2 = p2["notes"].as_str().unwrap();
        assert_eq!(notes2.matches("来源：《诡秘之主》").count(), 1);
    }

    #[test]
    fn normalize_effect_empty_notes_creates_source_line() {
        let mut e = GcEffectInput {
            name: "测".into(),
            profile_json: json!({"notes": ""}).to_string(),
            ..Default::default()
        };
        normalize_cc_effect(&mut e, "某书");
        let p: Value = serde_json::from_str(&e.profile_json).unwrap();
        assert_eq!(p["notes"], "来源：《某书》");
    }

    #[test]
    fn merge_window_deltas_merges_characters_by_key() {
        let mut base = json!({
            "characters": [
                {"_key": "张羽", "archetype": "寒门逆袭型", "traits": {"labels": ["坚毅"]},
                 "development": [{"phase": "初", "change": "x", "chapter": "装箱1"}]}
            ]
        });
        let later = json!({
            "characters": [
                {"_key": "张羽", "traits": {"labels": ["坚毅", "果决"]},
                 "development": [{"phase": "后", "change": "y", "chapter": "装箱2"}]},
                {"_key": "李四", "archetype": "军师型", "development": [{"phase": "初", "change": "z"}]}
            ]
        });
        merge_window_delta(&mut base, &later);
        let chars = base["characters"].as_array().unwrap();
        assert_eq!(chars.len(), 2, "两窗 characters 应合并去重：{chars:?}");
        let zhang = chars.iter().find(|c| c["_key"] == "张羽").unwrap();
        assert_eq!(zhang["archetype"], "寒门逆袭型", "其余字段以先出现为准");
        assert_eq!(
            zhang["development"].as_array().unwrap().len(),
            2,
            "development 应追加"
        );
        let labels: Vec<&str> = zhang["traits"]["labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap())
            .collect();
        assert_eq!(labels, vec!["坚毅", "果决"], "labels 按序去重并集");
    }

    #[test]
    fn inject_chapter_writes_missing_only() {
        let mut delta = json!({
            "characters": [{
                "_key": "a",
                "development": [
                    {"phase": "p1", "change": "c1"},
                    {"phase": "p2", "change": "c2", "chapter": "模型输出"}
                ]
            }]
        });
        inject_development_chapter(&mut delta, 3, false);
        let devs = delta["characters"][0]["development"].as_array().unwrap();
        assert_eq!(devs[0]["chapter"], "3");
        assert_eq!(devs[1]["chapter"], "模型输出", "已有 chapter 不被覆盖");

        let mut delta2 = json!({
            "characters": [{"_key": "b", "development": [{"phase": "p", "change": "c"}]}]
        });
        inject_development_chapter(&mut delta2, 5, true);
        assert_eq!(
            delta2["characters"][0]["development"][0]["chapter"],
            "装箱5"
        );
    }

    #[test]
    fn merge_delta_render_injects_pool_and_delta() {
        let ex = CharacterCaseExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let pool = json!({"characters": [{"_key": "张羽", "development": [{"phase": "初"}]}]})
            .to_string();
        let delta = json!({"characters": [{"_key": "李四"}]}).to_string();
        let s = ex
            .render_merge_delta(&pool, &delta, 3, &stub_input(Some("张羽")))
            .unwrap();
        assert!(s.contains("张羽"), "pool 应注入：{s}");
        assert!(s.contains("李四"), "delta 应注入：{s}");
        assert!(s.contains("第3单元"), "单元号应注入：{s}");
    }

    #[tokio::test]
    async fn merge_into_pool_rejects_non_json_output() {
        // StubProvider 默认返回叙述文本（非 JSON），应触发增量合并 Err（调用方据此确定性降级）
        let ex = CharacterCaseExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let pool = json!({"characters": [{"_key": "张羽", "traits": {"labels": ["坚毅"]}}]});
        let delta = json!({"characters": [{"_key": "李四"}]});
        let res = ex
            .merge_into_pool(pool.clone(), &delta, 3, &stub_input(None))
            .await;
        assert!(res.is_err(), "Stub 输出非 JSON 时应返回 Err：{res:?}");

        // 确定性降级归并：pool + delta 按 _key 合并，两角色共存
        let mut acc = pool.clone();
        merge_window_delta(&mut acc, &delta);
        let chars = acc["characters"].as_array().unwrap();
        assert_eq!(chars.len(), 2, "降级归并后两角色共存");
        assert!(chars.iter().any(|c| c["_key"] == "李四"));
    }

    #[test]
    fn pool_roundtrip_write_load() {
        let dir = std::env::temp_dir().join(format!("cc_pool_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pool = json!({"characters": [{"_key": "张羽"}]});
        write_cc_pool(&dir, Some(&pool)).unwrap();
        let loaded = load_cc_pool(&dir).expect("应能加载 pool");
        assert_eq!(loaded, pool);

        write_cc_pool(&dir, None).unwrap();
        assert!(load_cc_pool(&dir).is_none(), "写 null 后应加载为 None");

        // 旧 deltas 数组兼容折叠
        let legacy = json!([
            {"characters": [{"_key": "张羽", "traits": {"labels": ["坚毅"]}}]},
            {"characters": [{"_key": "李四"}]}
        ])
        .to_string();
        std::fs::write(dir.join("character_case_deltas.json"), legacy).unwrap();
        std::fs::remove_file(dir.join("character_case_pool.json")).unwrap();
        let folded = load_cc_legacy_deltas_fold(&dir).expect("旧 deltas 应折叠为 pool");
        let chars = folded["characters"].as_array().unwrap();
        assert_eq!(chars.len(), 2, "折叠后两角色共存");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

