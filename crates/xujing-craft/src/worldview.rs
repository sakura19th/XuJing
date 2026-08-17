//! 世界观提取：按章或 token 装箱逐单元 delta → 全书合并为一书一卡 → 写入全局库 domain=worldview。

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
    emit_progress, stream_collect, EvolutionError, EvolutionInput, EvolutionStrategy,
    ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xujing_db::{
    normalize_effect_slug, normalize_source_key, GcEffectInput, GcVariantInput,
    PendingGlobalEffectsUpdate, DOMAIN_WORLDVIEW,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 箱内切窗阈值：超过该字符数的 TokenChunk 单元先切窗逐窗分析（约 2 万 token）。
/// 装箱单元超过默认阈值时用 `soft_windows` 切窗逐窗分析（token 数，粗估 chars/4）。
const DEFAULT_WINDOW_TOKENS: u32 = 80_000;
/// fallback variant.factors 最多取 pool.tags 条数。
const FALLBACK_TAG_FACTORS_CAP: usize = 24;
/// fallback variant.structure 字符上限。
const FALLBACK_STRUCTURE_CHARS: usize = 1_200;
/// 确定性入库时追加到 notes 的标记（便于区分 LLM 合并卡 vs pool 直落）。
const FALLBACK_POOL_NOTE: &str = "（全书 LLM 合并失败，已用累积骨架池确定性入库）";

pub struct WorldviewExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl WorldviewExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for WorldviewExtractor {
    fn name(&self) -> &str {
        "extractor_worldview"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "世界观请使用 WorldviewExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl WorldviewExtractor {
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str, "wv"))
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
            EvolutionError::Message(format!("创建世界观 run 目录失败：{e}"))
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
            write_wv_checkpoint(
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

    /// 断点续跑：加载累积骨架池，跳过 next_chunk_index 之前的单元；失败名单整单元补跑。
    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let cp = load_checkpoint(&run_dir)?.ok_or_else(|| {
            EvolutionError::Message(format!(
                "世界观 run 缺少 checkpoint.json：{}",
                run_dir.display()
            ))
        })?;
        let retry_units = load_failed_unit_nos(&run_dir, "wv_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;
        if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "世界观 run 已完成：{}",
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
                    "世界观续跑缺少小说路径，请重新 /gc run wv <文件>".into(),
                )
            })?;
        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());

        let text = read_wv_novel(&path_str, input.project_root.as_deref())?;
        let pool = load_wv_pool(&run_dir).or_else(|| load_wv_legacy_deltas_fold(&run_dir));
        let next = cp.next_chunk_index.max(1);
        let retry_only = was_done && !retry_units.is_empty();
        write_wv_checkpoint(&run_dir, &path_str, ExtractStage::Analyzing, next)?;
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
            if !should_process_unit(
                chapter_no,
                None,
                Some(skip_before),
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
                    write_wv_pool(dir, pool.as_ref())?;
                    write_wv_checkpoint(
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
                    label: format!("世界观 · 第{chapter_no}{unit_word}分析"),
                },
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Analyzing {
                    index: ci + 1,
                    total: unit_total,
                },
            );
            let mut unit_delta: Option<Value> = None;
            let windows = analysis_windows(&ch.text, input.extract_unit, window_chars);
            let window_total = windows.len().max(1);
            for (wi, wtext) in windows.iter().enumerate() {
                match self
                    .analyze_window(
                        chapter_no,
                        wtext,
                        wi + 1,
                        window_total,
                        &input,
                        ci + 1,
                        unit_total,
                        &ch.title,
                    )
                    .await?
                {
                    Some(d) => match &mut unit_delta {
                        Some(acc) => merge_window_delta(acc, &d),
                        None => unit_delta = Some(d),
                    },
                    None => failed_units.push(format!("单元{chapter_no}/窗{}", wi + 1)),
                }
            }
            if let Some(d) = unit_delta {
                // 每轮 LLM 增量合并进累积池；失败确定性降级为按字段归并
                pool = match pool.take() {
                    None => Some(d),
                    Some(acc) => {
                        let acc_clone = acc.clone();
                        match self.merge_into_pool(acc, &d, chapter_no, &input).await {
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
                write_wv_pool(dir, pool.as_ref())?;
                write_wv_checkpoint(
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
                crate::failed_units::merge_failed_unit_labels(dir, "wv_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "wv_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "世界观 · {} 个窗口解析失败，见 wv_failed_units.json",
                        failed_units.len()
                    ),
                },
            );
        }

        if let Some(ref dir) = run_dir {
            write_wv_pool(dir, pool.as_ref())?;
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
                label: "世界观 · 全书合并".into(),
            },
        );
        emit_progress(&input.progress, ExtractProgress::Merging);

        let pool_slice: Vec<Value> = pool.clone().into_iter().collect();
        let mut effects = if pool_slice.is_empty() {
            // 真正空池：无骨架可合并，直接占位（不调 LLM）。
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: "世界观 · 骨架池为空，写入占位卡".into(),
                },
            );
            vec![fallback_worldview_effect(
                &source_title,
                &forced_slug,
                None,
            )]
        } else {
            self.merge_book(&source_title, &forced_slug, &pool_slice, &input)
                .await?
        };
        if effects.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: "世界观 · LLM 合并失败，使用骨架池确定性入库".into(),
                },
            );
            effects.push(fallback_worldview_effect(
                &source_title,
                &forced_slug,
                pool.as_ref(),
            ));
        }
        for e in &mut effects {
            e.domain = DOMAIN_WORLDVIEW.into();
            e.slug = forced_slug.clone();
        }
        effects.truncate(1);
        if let Some(e) = effects.first_mut() {
            collapse_worldview_to_one_variant(e);
        }

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("worldview_merge.json"),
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
                dir.join("worldview_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            write_wv_checkpoint(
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
                xujing_core::CraftExtractKind::Worldview,
                &ch,
                chapter_no,
                unit_index,
                unit_total,
                window_text,
                &serde_json::json!({}),
            )?;
            return crate::strategy::stream_json_object_with_retry_messages(
                self.provider.as_ref(),
                input.chunk_llm(),
                msgs,
                &input.progress,
                input.cancel.as_ref(),
                "世界观分析",
                Some(&|v: &Value| v.is_object()),
            )
            .await;
        }
        let user = self.render_chunk(chapter_no, window_text, window_index, window_total)?;
        stream_json_object_with_retry(
            self.provider.as_ref(),
            input.chunk_llm(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "世界观分析",
            Some(&|v: &Value| v.is_object()),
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
        let user = self.render_merge(source_title, forced_slug, &deltas_json)?;
        // 与爽点对齐：重试 + 校验 effects 非空；仍失败返回空列表，由调用方 pool 确定性 fallback。
        let value = stream_json_object_with_retry(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "世界观合并",
            Some(&|v: &Value| {
                v.get("effects")
                    .and_then(|c| c.as_array())
                    .map(|a| !a.is_empty())
                    .unwrap_or(false)
            }),
        )
        .await?;
        Ok(match value {
            Some(v) => parse_effects_value(&v, DOMAIN_WORLDVIEW),
            None => Vec::new(),
        })
    }

    /// 每单元增量合并：用 LLM 把新单元 delta 合并进累积骨架池。
    /// 返回合并后的新 pool；合并失败（解析失败/输出非对象）返回 Err，由调用方确定性降级。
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
        let raw = stream_collect(
            self.provider.as_ref(),
            input.llm_for_merge(),
            "你只输出合法 JSON 对象，不要 markdown 围栏。",
            &user,
            &input.progress,
            input.cancel.as_ref(),
            "世界观增量合并",
        )
        .await?;
        let value = crate::chapter_outline::extract_json_object(&raw)
            .and_then(|js| serde_json::from_str::<Value>(&js).ok());
        let Some(v) = value else {
            return Err(EvolutionError::Message("增量合并输出解析失败".into()));
        };
        if !v.is_object() {
            return Err(EvolutionError::Message("增量合并输出非对象".into()));
        }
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
            if let Ok(s) = eng.render("extractor_worldview_merge_delta.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "【已有骨架池】\n{pool_json}\n\n【本单元增量 delta】\n{delta_json}\n\n请输出合并后的完整骨架池 JSON。"
        ))
    }

    fn render_chunk(
        &self,
        chapter_no: i64,
        chapter_text: &str,
        window_index: usize,
        window_total: usize,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "chapter_no": chapter_no,
            "chapter_text": chapter_text,
            "window_index": window_index,
            "window_total": window_total,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_worldview_chunk.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "提取世界观 delta（去专名）。单元#{chapter_no}（{window_index}/{window_total}）\n\n{chapter_text}"
        ))
    }

    fn render_merge(
        &self,
        source_title: &str,
        forced_slug: &str,
        deltas_json: &str,
    ) -> Result<String, EvolutionError> {
        let ctx = json!({
            "source_title": source_title,
            "forced_slug": forced_slug,
            "deltas_json": deltas_json,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render("extractor_worldview_merge.jinja", &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "合并为一书一卡 worldview，slug={forced_slug}，书={source_title}\n{deltas_json}"
        ))
    }
}

/// 把某窗 delta 并入单元累计 delta：数组字段按序去重并集，标量字段取首个非空。
fn merge_window_delta(acc: &mut Value, win: &Value) {
    let Some(win_obj) = win.as_object() else {
        return;
    };
    if !acc.is_object() {
        *acc = json!({});
    }
    let acc_map = acc.as_object_mut().expect("acc is object");
    for (k, v) in win_obj {
        match k.as_str() {
            "tags" | "organizations" | "rule_bounds" => merge_array_field(acc_map, k, v),
            "power_system" => merge_power_system(acc_map, v),
            "anchors" => merge_anchors(acc_map, v),
            _ => merge_scalar_field(acc_map, k, v),
        }
    }
}

fn merge_array_field(acc: &mut serde_json::Map<String, Value>, key: &str, v: &Value) {
    let Some(incoming) = v.as_array() else {
        return;
    };
    let entry = acc
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    let arr = entry.as_array_mut().expect("entry is array");
    for item in incoming {
        if !arr.contains(item) {
            arr.push(item.clone());
        }
    }
}

fn merge_scalar_field(acc: &mut serde_json::Map<String, Value>, key: &str, v: &Value) {
    if value_is_empty(v) {
        return;
    }
    let entry = acc.entry(key.to_string()).or_insert_with(|| Value::Null);
    if value_is_empty(entry) {
        *entry = v.clone();
    }
}

fn value_is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

/// power_system 的子字段（type/levels/resource/ascension）各自取首个非空。
fn merge_power_system(acc: &mut serde_json::Map<String, Value>, v: &Value) {
    let Some(obj) = v.as_object() else {
        return;
    };
    let entry = acc
        .entry("power_system".to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(serde_json::Map::new());
    }
    let map = entry.as_object_mut().expect("entry is object");
    for (k, v) in obj {
        merge_scalar_field(map, k, v);
    }
}

/// anchors 中 unique 为数组按序去重并集，cheat_type/cheat_desc 取首个非空。
fn merge_anchors(acc: &mut serde_json::Map<String, Value>, v: &Value) {
    let Some(obj) = v.as_object() else {
        return;
    };
    let entry = acc
        .entry("anchors".to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(serde_json::Map::new());
    }
    let map = entry.as_object_mut().expect("entry is object");
    for (k, v) in obj {
        if k == "unique" {
            merge_array_field(map, k, v);
        } else {
            merge_scalar_field(map, k, v);
        }
    }
}

/// 从累积骨架池构造一书一卡（LLM 合并失败时的确定性路径；亦可用于从 `worldview_pool.json` 修复入库）。
pub fn worldview_effect_from_pool(title: &str, slug: &str, pool: &Value) -> GcEffectInput {
    fallback_worldview_effect(title, slug, Some(pool))
}

/// 全书 LLM 合并失败或空池时的确定性卡。
/// - 有非空 object pool：把 pool 整段写入 profile_json，并生成一条「骨架摘要」variant。
/// - 无 pool：仅占位，notes 说明无骨架可写（避免再产出「假成功」空壳）。
fn fallback_worldview_effect(title: &str, slug: &str, pool: Option<&Value>) -> GcEffectInput {
    let name = format!("{title}·世界观骨架");
    let when_to_use = "本书设定约束".to_string();
    let prompt_block = "写作时遵守已提取的世界观规则（去专名代号）".to_string();

    let Some(pool) = pool.filter(|v| v.is_object() && !value_is_empty(v)) else {
        let profile = json!({
            "tags": [],
            "notes": "骨架池为空或无效，无世界观可入库；请重跑提取",
        });
        return GcEffectInput {
            name,
            slug: slug.to_string(),
            when_to_use,
            prompt_block,
            domain: DOMAIN_WORLDVIEW.into(),
            profile_json: profile.to_string(),
            variants: vec![GcVariantInput {
                label: "骨架摘要".into(),
                structure: "待重跑提取以生成完整世界观骨架".into(),
                source_refs: "empty".into(),
                ..Default::default()
            }],
        };
    };

    let mut profile = pool.clone();
    append_fallback_pool_note(&mut profile);
    let factors = pool_tags_as_factors(pool);
    let structure = pool_structure_summary(pool);
    let profile_json = serde_json::to_string(&profile).unwrap_or_else(|_| pool.to_string());

    GcEffectInput {
        name,
        slug: slug.to_string(),
        when_to_use,
        prompt_block,
        domain: DOMAIN_WORLDVIEW.into(),
        profile_json,
        variants: vec![GcVariantInput {
            label: "骨架摘要".into(),
            factors,
            structure,
            source_refs: "pool".into(),
            ..Default::default()
        }],
    }
}

fn append_fallback_pool_note(profile: &mut Value) {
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
        FALLBACK_POOL_NOTE.to_string()
    } else if existing.contains(FALLBACK_POOL_NOTE) {
        existing
    } else {
        format!("{existing}\n{FALLBACK_POOL_NOTE}")
    };
    map.insert("notes".into(), Value::String(notes));
}

fn pool_tags_as_factors(pool: &Value) -> Vec<String> {
    pool.get("tags")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .take(FALLBACK_TAG_FACTORS_CAP)
                .collect()
        })
        .unwrap_or_default()
}

fn pool_structure_summary(pool: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(era) = pool.get("era").and_then(|v| v.as_str()).map(str::trim) {
        if !era.is_empty() {
            parts.push(format!("时代：{}", truncate_chars(era, 200)));
        }
    }
    if let Some(space) = pool.get("space").and_then(|v| v.as_str()).map(str::trim) {
        if !space.is_empty() {
            parts.push(format!("空间：{}", truncate_chars(space, 200)));
        }
    }
    if let Some(ps) = pool.get("power_system") {
        if let Some(ty) = ps.get("type").and_then(|v| v.as_str()).map(str::trim) {
            if !ty.is_empty() {
                parts.push(format!("力量体系：{}", truncate_chars(ty, 160)));
            }
        }
        if let Some(levels) = ps.get("levels").and_then(|v| v.as_array()) {
            let names: Vec<&str> = levels
                .iter()
                .filter_map(|lv| {
                    lv.get("name")
                        .and_then(|n| n.as_str())
                        .or_else(|| lv.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .take(12)
                .collect();
            if !names.is_empty() {
                parts.push(format!("层级：{}", names.join(" → ")));
            }
        }
    }
    if let Some(orgs) = pool.get("organizations").and_then(|v| v.as_array()) {
        if !orgs.is_empty() {
            parts.push(format!("势力数：{}", orgs.len()));
        }
    }
    if let Some(rules) = pool.get("rule_bounds").and_then(|v| v.as_array()) {
        if !rules.is_empty() {
            parts.push(format!("规则边界：{} 条", rules.len()));
        }
    }
    let s = if parts.is_empty() {
        "（见 profile_json 完整骨架）".to_string()
    } else {
        parts.join("；")
    };
    truncate_chars(&s, FALLBACK_STRUCTURE_CHARS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// 强制一书一卡一条「骨架摘要」：多条 variant 字段合并为一条。
pub(crate) fn collapse_worldview_to_one_variant(effect: &mut GcEffectInput) {
    if effect.variants.is_empty() {
        effect.variants.push(GcVariantInput {
            label: "骨架摘要".into(),
            ..Default::default()
        });
        return;
    }
    if effect.variants.len() == 1 {
        effect.variants[0].label = "骨架摘要".into();
        return;
    }

    let mut factors: Vec<String> = Vec::new();
    let mut structures: Vec<String> = Vec::new();
    let mut examples: Vec<String> = Vec::new();
    let mut fits: Vec<String> = Vec::new();
    let mut avoids: Vec<String> = Vec::new();
    let mut refs: Vec<String> = Vec::new();

    for v in &effect.variants {
        for f in &v.factors {
            let t = f.trim();
            if !t.is_empty() && !factors.iter().any(|x| x == t) {
                factors.push(t.to_string());
            }
        }
        push_unique_part(&mut structures, &v.structure);
        push_unique_part(&mut examples, &v.example_anon);
        push_unique_part(&mut fits, &v.fit);
        push_unique_part(&mut avoids, &v.avoid);
        push_unique_part(&mut refs, &v.source_refs);
    }

    effect.variants = vec![GcVariantInput {
        label: "骨架摘要".into(),
        factors,
        structure: structures.join("\n"),
        example_anon: examples.join("\n"),
        fit: fits.join("；"),
        avoid: avoids.join("；"),
        source_refs: if refs.is_empty() {
            "full".into()
        } else {
            refs.join("；")
        },
    }];
}

fn push_unique_part(parts: &mut Vec<String>, raw: &str) {
    let t = raw.trim();
    if t.is_empty() {
        return;
    }
    if !parts.iter().any(|p| p == t) {
        parts.push(t.to_string());
    }
}

fn write_wv_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("worldview");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}

fn write_wv_pool(run_dir: &Path, pool: Option<&Value>) -> Result<(), EvolutionError> {
    let text = match pool {
        Some(v) => serde_json::to_string_pretty(v)
            .map_err(|e| EvolutionError::Message(format!("pool 序列化失败：{e}")))?,
        None => "null".to_string(),
    };
    std::fs::write(run_dir.join("worldview_pool.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 worldview_pool 失败：{e}")))
}

fn load_wv_pool(run_dir: &Path) -> Option<Value> {
    let p = run_dir.join("worldview_pool.json");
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
fn load_wv_legacy_deltas_fold(run_dir: &Path) -> Option<Value> {
    if run_dir.join("worldview_pool.json").exists() {
        return None;
    }
    let p = run_dir.join("worldview_deltas.json");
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

fn read_wv_novel(path_str: &str, project_root: Option<&str>) -> Result<String, EvolutionError> {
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
        "找不到小说文件：{path_str}（世界观续跑）"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_merges_multiple_variants() {
        let mut effect = GcEffectInput {
            name: "测".into(),
            variants: vec![
                GcVariantInput {
                    label: "骨架摘要".into(),
                    factors: vec!["序列魔药".into(), "扮演法".into()],
                    structure: "序列9至4+".into(),
                    example_anon: "例甲".into(),
                    fit: "长期升级".into(),
                    avoid: "金手指无敌".into(),
                    source_refs: "c1".into(),
                },
                GcVariantInput {
                    label: "骨架摘要".into(),
                    factors: vec!["扮演法".into(), "特性守恒".into()],
                    structure: "序列9至0".into(),
                    example_anon: "例乙".into(),
                    fit: "阴谋推理".into(),
                    avoid: "金手指无敌".into(),
                    source_refs: "c2".into(),
                },
            ],
            ..Default::default()
        };
        collapse_worldview_to_one_variant(&mut effect);
        assert_eq!(effect.variants.len(), 1);
        let v = &effect.variants[0];
        assert_eq!(v.label, "骨架摘要");
        assert_eq!(v.factors, vec!["序列魔药", "扮演法", "特性守恒"]);
        assert!(v.structure.contains("序列9至4+"));
        assert!(v.structure.contains("序列9至0"));
        assert!(v.example_anon.contains("例甲"));
        assert!(v.example_anon.contains("例乙"));
        assert!(v.fit.contains("长期升级"));
        assert!(v.fit.contains("阴谋推理"));
        assert_eq!(v.avoid, "金手指无敌");
    }

    #[test]
    fn collapse_empty_adds_shell() {
        let mut effect = GcEffectInput {
            name: "空".into(),
            variants: vec![],
            ..Default::default()
        };
        collapse_worldview_to_one_variant(&mut effect);
        assert_eq!(effect.variants.len(), 1);
        assert_eq!(effect.variants[0].label, "骨架摘要");
    }

    #[test]
    fn merge_window_delta_unions_arrays_and_keeps_first_scalar() {
        let mut acc = json!({});
        let w1 = json!({
            "tags": ["修仙", "架空"],
            "era": "蒸汽纪元",
            "space": "",
            "power_system": {
                "type": "序列",
                "levels": [{"name": "序列一", "traits": "扮演"}],
                "resource": "",
                "ascension": ""
            },
            "organizations": [{"code": "势力甲", "type": "教会", "stance": "中立"}],
            "anchors": {"cheat_type": "扮演法", "cheat_desc": "", "unique": ["扮演"]},
            "rule_bounds": [{"rule": "规则一", "limit": "", "cost": ""}],
            "notes": "第一窗"
        });
        let w2 = json!({
            "tags": ["修仙", "克苏鲁"],
            "era": "",
            "space": "海上",
            "power_system": {
                "type": "",
                "levels": [{"name": "序列二", "traits": "消化"}],
                "resource": "灵性",
                "ascension": "服食"
            },
            "organizations": [
                {"code": "势力甲", "type": "教会", "stance": "中立"},
                {"code": "势力乙", "type": "工会", "stance": "敌对"}
            ],
            "anchors": {"cheat_type": "", "cheat_desc": "吞掉非凡特性", "unique": ["扮演", "特性守恒"]},
            "rule_bounds": [{"rule": "规则一", "limit": "", "cost": ""}, {"rule": "规则二", "limit": "每日一次", "cost": "失忆"}],
            "notes": "第二窗"
        });
        merge_window_delta(&mut acc, &w1);
        merge_window_delta(&mut acc, &w2);

        assert_eq!(acc["tags"], json!(["修仙", "架空", "克苏鲁"]));
        assert_eq!(acc["era"], json!("蒸汽纪元"));
        assert_eq!(acc["space"], json!("海上"));
        assert_eq!(acc["power_system"]["type"], json!("序列"));
        assert_eq!(
            acc["power_system"]["levels"],
            json!([{"name": "序列一", "traits": "扮演"}])
        );
        assert_eq!(acc["power_system"]["resource"], json!("灵性"));
        assert_eq!(acc["power_system"]["ascension"], json!("服食"));
        assert_eq!(
            acc["organizations"],
            json!([
                {"code": "势力甲", "type": "教会", "stance": "中立"},
                {"code": "势力乙", "type": "工会", "stance": "敌对"}
            ])
        );
        assert_eq!(acc["anchors"]["cheat_type"], json!("扮演法"));
        assert_eq!(acc["anchors"]["cheat_desc"], json!("吞掉非凡特性"));
        assert_eq!(acc["anchors"]["unique"], json!(["扮演", "特性守恒"]));
        assert_eq!(
            acc["rule_bounds"],
            json!([
                {"rule": "规则一", "limit": "", "cost": ""},
                {"rule": "规则二", "limit": "每日一次", "cost": "失忆"}
            ])
        );
        assert_eq!(acc["notes"], json!("第一窗"));
    }

    #[test]
    fn merge_window_delta_skips_null_and_keeps_order() {
        let mut acc = json!({});
        let w1 = json!({"tags": [], "era": null, "organizations": null});
        let w2 = json!({"tags": ["科幻", "科幻"], "era": "星海纪元", "organizations": {"code": "异常形状"}});
        let w3 = json!({"tags": ["科幻"], "era": "不应覆盖", "organizations": []});
        merge_window_delta(&mut acc, &w1);
        merge_window_delta(&mut acc, &w2);
        merge_window_delta(&mut acc, &w3);

        assert_eq!(acc["tags"], json!(["科幻"]));
        assert_eq!(acc["era"], json!("星海纪元"));
        assert_eq!(acc["organizations"], json!([]));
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
    fn merge_delta_render_injects_pool_and_delta() {
        let ex = WorldviewExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let pool = json!({"tags": ["修仙"], "organizations": [{"code": "势力甲"}]}).to_string();
        let delta = json!({"tags": ["克苏鲁"], "rule_bounds": [{"rule": "规则一"}]}).to_string();
        let s = ex
            .render_merge_delta(&pool, &delta, 3, &stub_input())
            .unwrap();
        assert!(s.contains("势力甲"), "pool 应注入：{s}");
        assert!(s.contains("克苏鲁"), "delta 应注入：{s}");
        assert!(s.contains("第3单元"), "单元号应注入：{s}");
    }

    #[tokio::test]
    async fn merge_into_pool_rejects_non_json_output() {
        // StubProvider 默认返回叙述文本（非 JSON），应触发增量合并 Err（调用方据此确定性降级）
        let ex = WorldviewExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let pool = json!({"tags": ["修仙"], "organizations": [{"code": "势力甲"}]});
        let delta = json!({"tags": ["克苏鲁"], "rule_bounds": [{"rule": "规则一"}]});
        let res = ex
            .merge_into_pool(pool.clone(), &delta, 3, &stub_input())
            .await;
        assert!(res.is_err(), "Stub 输出非 JSON 时应返回 Err：{res:?}");

        // 确定性降级归并：数组字段并集去重
        let mut acc = pool.clone();
        merge_window_delta(&mut acc, &delta);
        assert_eq!(acc["tags"], json!(["修仙", "克苏鲁"]));
        assert_eq!(acc["organizations"], json!([{"code": "势力甲"}]));
        assert_eq!(acc["rule_bounds"], json!([{"rule": "规则一"}]));
    }

    #[test]
    fn pool_roundtrip_write_load() {
        let dir = std::env::temp_dir().join(format!("wv_pool_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pool = json!({"tags": ["修仙"], "notes": "骨架"});
        write_wv_pool(&dir, Some(&pool)).unwrap();
        let loaded = load_wv_pool(&dir).expect("应能加载 pool");
        assert_eq!(loaded, pool);

        write_wv_pool(&dir, None).unwrap();
        assert!(load_wv_pool(&dir).is_none(), "写 null 后应加载为 None");

        // 旧 deltas 数组兼容折叠
        let legacy = json!([
            {"tags": ["修仙"], "organizations": [{"code": "势力甲"}]},
            {"tags": ["克苏鲁"], "rule_bounds": [{"rule": "规则一"}]}
        ])
        .to_string();
        std::fs::write(dir.join("worldview_deltas.json"), legacy).unwrap();
        std::fs::remove_file(dir.join("worldview_pool.json")).unwrap();
        let folded = load_wv_legacy_deltas_fold(&dir).expect("旧 deltas 应折叠为 pool");
        assert_eq!(folded["tags"], json!(["修仙", "克苏鲁"]));
        assert_eq!(folded["rule_bounds"], json!([{"rule": "规则一"}]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fallback_with_pool_writes_full_profile() {
        let pool = json!({
            "tags": ["修仙", "魔道", "轮回"],
            "era": "古典修仙时代",
            "space": "九州与界天",
            "power_system": {
                "type": "炼气筑基金丹",
                "levels": [{"name": "炼气"}, {"name": "筑基"}, {"name": "金丹"}]
            },
            "organizations": [
                {"code": "势力甲", "type": "魔宗", "stance": "弱肉强食"},
                {"code": "势力乙", "type": "佛门", "stance": "度化"}
            ],
            "rule_bounds": [{"rule": "因果可转嫁", "limit": "", "cost": ""}],
            "notes": "增量骨架"
        });
        let e = fallback_worldview_effect("测书", "ce-shu.txt", Some(&pool));
        assert_eq!(e.domain, DOMAIN_WORLDVIEW);
        assert_eq!(e.slug, "ce-shu.txt");
        assert!(e.name.contains("测书"));
        let profile: Value = serde_json::from_str(&e.profile_json).expect("profile json");
        assert_eq!(profile["tags"], json!(["修仙", "魔道", "轮回"]));
        assert_eq!(profile["organizations"].as_array().map(|a| a.len()), Some(2));
        let notes = profile["notes"].as_str().unwrap_or("");
        assert!(notes.contains("增量骨架"), "应保留原 notes：{notes}");
        assert!(
            notes.contains(FALLBACK_POOL_NOTE),
            "应追加确定性入库标记：{notes}"
        );
        assert_eq!(e.variants.len(), 1);
        let v = &e.variants[0];
        assert_eq!(v.label, "骨架摘要");
        assert_eq!(v.source_refs, "pool");
        assert_eq!(v.factors, vec!["修仙", "魔道", "轮回"]);
        assert!(v.structure.contains("炼气筑基金丹") || v.structure.contains("炼气"));
        assert!(v.structure.contains("势力数：2"));
        assert!(!e.profile_json.contains("deltas_count"), "不得再写空壳 deltas_count");
    }

    #[test]
    fn fallback_without_pool_is_placeholder_not_silent_shell() {
        let e = fallback_worldview_effect("空书", "empty.txt", None);
        assert_eq!(e.domain, DOMAIN_WORLDVIEW);
        let profile: Value = serde_json::from_str(&e.profile_json).expect("profile json");
        let notes = profile["notes"].as_str().unwrap_or("");
        assert!(notes.contains("骨架池为空") || notes.contains("无世界观"), "{notes}");
        assert_eq!(e.variants.len(), 1);
        assert_eq!(e.variants[0].source_refs, "empty");
        assert!(!e.variants[0].structure.is_empty());
    }

    #[test]
    fn fallback_rejects_empty_object_pool() {
        let e = fallback_worldview_effect("空对象", "o.txt", Some(&json!({})));
        let profile: Value = serde_json::from_str(&e.profile_json).unwrap();
        assert!(
            profile["notes"]
                .as_str()
                .unwrap_or("")
                .contains("骨架池为空"),
            "{:?}",
            profile["notes"]
        );
    }

    #[tokio::test]
    async fn merge_book_stub_returns_empty_for_pool_fallback() {
        // Stub 默认非 JSON / 无 effects → 空列表，调用方走 pool fallback（不 Err 中断）
        let ex = WorldviewExtractor::new(Arc::new(xujing_llm::StubProvider::new()));
        let deltas = vec![json!({"tags": ["修仙"]})];
        let out = ex
            .merge_book("测书", "slug", &deltas, &stub_input())
            .await
            .expect("merge 失败应返回 Ok(空) 而非 Err");
        assert!(out.is_empty(), "Stub 无合法 effects 时应为空：{out:?}");
    }
}
