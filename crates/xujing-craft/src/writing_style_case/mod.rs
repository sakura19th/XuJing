//! 文风技法提取：按章/装箱逐单元九维分析 → 合并为一书一文风指纹卡
//! → 写入全局库 domain=writing_style（≠ 项目 `/extract run writing_style` 的审计入库）。

mod convert;

pub use convert::{fallback_writing_style_effect, profile_to_writing_style_effect};

use crate::chapter_outline::{
    auto_commit_domain, cancelled, default_templates_dir, normalize_extract_source,
    prepare_run_dir,
};
use crate::checkpoint::{load_checkpoint, write_checkpoint, ExtractCheckpoint, ExtractStage};
use crate::chunk::{
    analysis_windows, build_gc_analysis_units, derive_window_chars, ChunkOptions, TextChunk,
};
use crate::failed_units::{load_failed_unit_nos, should_process_unit, write_failed_unit_labels};
use crate::gc_meta::{gc_unit_base, load_gc_run_meta, unit_index_included, write_gc_run_meta, GcRunMeta};
use crate::paragraph_effect::{PeAutoCommitTotals, ParagraphEffectExtractResult};
use crate::strategy::stream_collect;
use crate::writing_style::{
    apply_resolved_style_path, build_chunk_prompt, build_merge_prompt, default_craft_types,
    parse_style_profile, read_novel_file,
};
use crate::{
    emit_progress, EvolutionError, EvolutionInput, EvolutionStrategy, ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xujing_db::{
    normalize_effect_slug, normalize_source_key, PendingGlobalEffectsUpdate, DOMAIN_WRITING_STYLE,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

/// 与世界观同款：TokenChunk 超阈切窗默认 token。
const DEFAULT_WINDOW_TOKENS: u32 = 80_000;

pub struct WritingStyleGcExtractor {
    provider: Arc<dyn LlmProvider>,
    templates: Option<TemplateEngine>,
}

impl WritingStyleGcExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }
}

#[async_trait]
impl EvolutionStrategy for WritingStyleGcExtractor {
    fn name(&self) -> &str {
        "extractor_writing_style_case"
    }

    async fn run(
        &self,
        input: EvolutionInput,
    ) -> Result<xujing_core::PendingCraftUpdate, EvolutionError> {
        let _ = self.run_full(input).await?;
        Err(EvolutionError::Message(
            "文风技法请使用 WritingStyleGcExtractor::run_full，结果写入全局库".into(),
        ))
    }
}

impl WritingStyleGcExtractor {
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str, "wsg"))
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
            EvolutionError::Message(format!("创建文风技法 run 目录失败：{e}"))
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
            write_wsg_checkpoint(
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

    /// 断点续跑：加载 partials，跳过 next_chunk_index 之前的单元；失败名单整单元补跑。
    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError> {
        let cp = load_checkpoint(&run_dir)?.ok_or_else(|| {
            EvolutionError::Message(format!(
                "文风技法 run 缺少 checkpoint.json：{}",
                run_dir.display()
            ))
        })?;
        let retry_units = load_failed_unit_nos(&run_dir, "wsg_failed_units.json");
        let was_done = cp.stage == ExtractStage::Done;
        if was_done && retry_units.is_empty() {
            return Err(EvolutionError::Message(format!(
                "文风技法 run 已完成：{}",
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
                    "文风技法续跑缺少小说路径，请重新 /gc run ws <文件>".into(),
                )
            })?;
        meta.apply_to_input(&mut input);
        input.path = Some(path_str.clone());

        let text = read_wsg_novel(&path_str, input.project_root.as_deref())?;
        let mut pool = load_wsg_partials(&run_dir);
        let next = cp.next_chunk_index.max(1);
        let retry_only = was_done && !retry_units.is_empty();
        if !retry_units.is_empty() {
            if let Some(ref mut partials) = pool {
                partials.retain(|p| {
                    p.get("chunk_index")
                        .and_then(|v| v.as_i64())
                        .map(|n| !retry_units.contains(&n))
                        .unwrap_or(true)
                });
                write_wsg_partials(&run_dir, partials)?;
            }
            let partial_dir = run_dir.join("partial");
            if partial_dir.is_dir() {
                for n in &retry_units {
                    let prefix = format!("writing_style_{n:03}");
                    if let Ok(entries) = std::fs::read_dir(&partial_dir) {
                        for ent in entries.flatten() {
                            let name = ent.file_name();
                            let name = name.to_string_lossy();
                            if name.starts_with(&prefix) {
                                let _ = std::fs::remove_file(ent.path());
                            }
                        }
                    }
                }
            }
        }
        write_wsg_checkpoint(&run_dir, &path_str, ExtractStage::Analyzing, next)?;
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
        partials: Option<Vec<Value>>,
        skip_before: F,
        retry_units: HashSet<i64>,
        retry_only: bool,
    ) -> Result<ParagraphEffectExtractResult, EvolutionError>
    where
        F: Fn(&EvolutionInput) -> usize,
    {
        let skip_before = skip_before(&input).max(1);
        let mut partials = partials.unwrap_or_default();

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
                    write_wsg_partials(dir, &partials)?;
                    write_wsg_checkpoint(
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
                    label: format!("文风 · 第{chapter_no}{unit_word}分析"),
                },
            );
            emit_progress(
                &input.progress,
                ExtractProgress::Analyzing {
                    index: ci + 1,
                    total: unit_total,
                },
            );

            let windows = analysis_windows(&ch.text, input.extract_unit, window_chars);
            let window_total = windows.len().max(1);
            for (wi, wtext) in windows.iter().enumerate() {
                let chunk = TextChunk {
                    index: (chapter_no as usize).saturating_sub(1),
                    start_char: 0,
                    end_char: wtext.chars().count(),
                    approx_tokens: (wtext.chars().count() / 4).max(1),
                    text: wtext.clone(),
                };
                let raw = if input.gc_all_prefix_cache {
                    let eng = self.templates.as_ref().ok_or_else(|| {
                        EvolutionError::Message("全量前缀缓存布局需要模板引擎".into())
                    })?;
                    let ch_span = crate::chunk::ChapterSpan {
                        title: ch.title.clone(),
                        text: wtext.clone(),
                        start_char: 0,
                        end_char: wtext.chars().count(),
                    };
                    let task_ctx = json!({
                        "style_reference": crate::writing_style::style_ref_for(input.project_root.as_deref()),
                        "banned_words_seed": crate::writing_style::deai_seed_for(input.project_root.as_deref()),
                        "chunk_index": ci,
                        "chunk_total": unit_total,
                        "approx_tokens": chunk.approx_tokens,
                    });
                    let msgs = crate::gc_all::prompt::build_analyze_messages(
                        eng,
                        xujing_core::CraftExtractKind::WritingStyleCase,
                        &ch_span,
                        chapter_no,
                        ci + 1,
                        unit_total,
                        wtext,
                        &task_ctx,
                    )?;
                    match crate::strategy::stream_collect_messages(
                        self.provider.as_ref(),
                        input.chunk_llm(),
                        msgs,
                        &input.progress,
                        input.cancel.as_ref(),
                        "文风分析",
                    )
                    .await
                    {
                        Ok(raw) => raw,
                        Err(e) if e.is_cancelled() => return Err(e),
                        Err(_) => {
                            if window_total == 1 {
                                failed_units.push(format!("单元{chapter_no}"));
                            } else {
                                failed_units.push(format!("单元{chapter_no}/窗{}", wi + 1));
                            }
                            continue;
                        }
                    }
                } else {
                    let prompt = build_chunk_prompt(
                        self.templates.as_ref(),
                        &chunk,
                        unit_total.max(1),
                        input.project_root.as_deref(),
                        Some(wi + 1),
                        Some(window_total),
                    )?;
                    match stream_collect(
                        self.provider.as_ref(),
                        input.chunk_llm(),
                        "你只输出合法 JSON 对象，不要 markdown 围栏。",
                        &prompt,
                        &input.progress,
                        input.cancel.as_ref(),
                        "文风分析",
                    )
                    .await
                    {
                        Ok(raw) => raw,
                        Err(e) if e.is_cancelled() => return Err(e),
                        Err(_) => {
                            if window_total == 1 {
                                failed_units.push(format!("单元{chapter_no}"));
                            } else {
                                failed_units.push(format!("单元{chapter_no}/窗{}", wi + 1));
                            }
                            continue;
                        }
                    }
                };
                let parsed = parse_style_profile(&raw).unwrap_or_else(|| {
                    json!({
                        "chunk_index": chapter_no,
                        "window_index": wi + 1,
                        "one_liner": "解析失败",
                        "style_path": "混合型",
                        "raw": raw.chars().take(500).collect::<String>(),
                    })
                });
                if let Some(ref dir) = run_dir {
                    let fname = if window_total > 1 {
                        format!("writing_style_{chapter_no:03}_w{}.json", wi + 1)
                    } else {
                        format!("writing_style_{chapter_no:03}.json")
                    };
                    let _ = std::fs::write(
                        dir.join("partial").join(fname),
                        serde_json::to_string_pretty(&parsed).unwrap_or_default(),
                    );
                }
                partials.push(parsed);
            }
            if let Some(ref dir) = run_dir {
                write_wsg_partials(dir, &partials)?;
                write_wsg_checkpoint(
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
                crate::failed_units::merge_failed_unit_labels(dir, "wsg_failed_units.json", &processed, &failed_units);
            } else {
                write_failed_unit_labels(dir, "wsg_failed_units.json", &failed_units);
            }
        }
        if !failed_units.is_empty() {
            emit_progress(
                &input.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "文风 · {} 个窗口解析失败，见 wsg_failed_units.json",
                        failed_units.len()
                    ),
                },
            );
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
                label: "文风 · 全书合并".into(),
            },
        );
        emit_progress(&input.progress, ExtractProgress::Merging);

        let craft_types = if input.craft_types.is_empty() {
            default_craft_types()
        } else {
            input.craft_types.clone()
        };
        let profile = if partials.is_empty() {
            None
        } else {
            let merge_prompt = build_merge_prompt(
                self.templates.as_ref(),
                &craft_types,
                &partials,
                input.project_root.as_deref(),
            )?;
            let merge_raw = stream_collect(
                self.provider.as_ref(),
                input.llm_for_merge(),
                "你只输出合法 JSON 对象，不要 markdown 围栏。",
                &merge_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "文风合并",
            )
            .await?;
            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(dir.join("merge_raw.json"), &merge_raw);
            }
            parse_style_profile(&merge_raw).or_else(|| {
                partials
                    .first()
                    .cloned()
                    .filter(|p| p.get("prompt_block").is_some() || p.get("dimensions").is_some())
            })
        };

        let profile = profile.map(|mut p| {
            apply_resolved_style_path(&mut p, &partials);
            p
        });

        let mut effects = match profile {
            Some(p) => vec![profile_to_writing_style_effect(&p, &source_title, &forced_slug)],
            None => {
                emit_progress(
                    &input.progress,
                    ExtractProgress::Stage {
                        label: "文风 · 合并失败，写入占位卡".into(),
                    },
                );
                vec![fallback_writing_style_effect(&source_title, &forced_slug)]
            }
        };
        for e in &mut effects {
            e.domain = DOMAIN_WRITING_STYLE.into();
            e.slug = forced_slug.clone();
        }
        effects.truncate(1);

        if let Some(ref dir) = run_dir {
            let _ = std::fs::write(
                dir.join("writing_style_merge.json"),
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
                dir.join("writing_style_pending.json"),
                serde_json::to_string_pretty(&pending).unwrap_or_default(),
            );
            write_wsg_checkpoint(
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
}

fn write_wsg_checkpoint(
    run_dir: &Path,
    source_path: &str,
    stage: ExtractStage,
    next_chapter: usize,
) -> Result<(), EvolutionError> {
    let _ = std::fs::create_dir_all(run_dir.join("partial"));
    let mut cp = ExtractCheckpoint::new(stage, source_path).with_kind("writing_style_case");
    cp.next_chunk_index = next_chapter.max(1);
    write_checkpoint(run_dir, &cp)
}

fn write_wsg_partials(run_dir: &Path, partials: &[Value]) -> Result<(), EvolutionError> {
    let text = serde_json::to_string_pretty(partials)
        .map_err(|e| EvolutionError::Message(format!("partials 序列化失败：{e}")))?;
    std::fs::write(run_dir.join("writing_style_partials.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 writing_style_partials 失败：{e}")))
}

fn load_wsg_partials(run_dir: &Path) -> Option<Vec<Value>> {
    let text = std::fs::read_to_string(run_dir.join("writing_style_partials.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn read_wsg_novel(path_str: &str, project_root: Option<&str>) -> Result<String, EvolutionError> {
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
        "找不到小说文件：{path_str}（文风技法续跑）"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use xujing_llm::StubProvider;

    #[tokio::test]
    async fn run_full_stub_commits_one_card() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("sample.md");
        std::fs::write(
            &p,
            "第1章 开端\n甲走进雨里。\n第2章 中段\n乙没有说话，只把灯拧亮。\n",
        )
        .unwrap();
        let strategy = WritingStyleGcExtractor::new(Arc::new(StubProvider::new()));
        let result = strategy
            .run_full(EvolutionInput {
                path: Some(p.to_string_lossy().into()),
                project_id: "p1".into(),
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
                project_root: Some(dir.path().to_string_lossy().into()),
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
            })
            .await
            .unwrap();
        assert_eq!(result.pending.effects.len(), 1);
        assert_eq!(result.pending.effects[0].domain, DOMAIN_WRITING_STYLE);
        assert_eq!(result.pending.effects[0].variants.len(), 1);
        assert!(result.pending.committed);
    }
}
