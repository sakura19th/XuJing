//! 八域顺序/并行执行。

use super::*;
use crate::paragraph_effect::ParagraphEffectExtractResult;
use crate::ExtractProgress;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{mpsc, Semaphore};

pub(super) async fn run_one_domain(
    extractors: &GcAllExtractors,
    kind: CraftExtractKind,
    mut input: EvolutionInput,
) -> Result<ParagraphEffectExtractResult, EvolutionError> {
    let domain = domain_key(kind);
    input.existing_global_effects_summary = Some(catalog_for(domain));
    match kind {
        CraftExtractKind::ChapterOutline => extractors.co.run_full(input).await,
        CraftExtractKind::Worldview => extractors.wv.run_full(input).await,
        CraftExtractKind::CharacterCase => extractors.cc.run_full(input).await,
        CraftExtractKind::ShuangdianCase => extractors.sdc.run_full(input).await,
        CraftExtractKind::VolumeOutline => extractors.vo.run_full(input).await,
        CraftExtractKind::WritingStyleCase => extractors.wsg.run_full(input).await,
        CraftExtractKind::Foreshadowing => extractors.fh.run_full(input).await,
        _ => extractors.pe.run_full(input).await,
    }
}

fn run_id_of(result: &ParagraphEffectExtractResult) -> Option<String> {
    result.run_dir.as_ref().and_then(|p| {
        p.file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    })
}

fn record_ok(
    cp: &mut GcAllCheckpoint,
    kind: CraftExtractKind,
    full: &ParagraphEffectExtractResult,
) -> GcAllDomainResult {
    let key = domain_key(kind).to_string();
    let effects = full.pending.effects.len();
    let variants = full.pending.effects.iter().map(|e| e.variants.len()).sum();
    let run_id = run_id_of(full);
    let units = full.chapters_analyzed;
    if let Some(st) = cp.domains.get_mut(&key) {
        st.status = GcAllDomainStatus::Done;
        st.run_id = run_id.clone();
        st.effects = effects;
        st.variants = variants;
        st.units = units;
        st.error = None;
    }
    GcAllDomainResult {
        kind,
        domain: key,
        ok: true,
        error: None,
        run_id,
        effects,
        variants,
        units,
    }
}

fn record_err(cp: &mut GcAllCheckpoint, kind: CraftExtractKind, e: EvolutionError) -> GcAllDomainResult {
    let key = domain_key(kind).to_string();
    let msg = e.to_string();
    if let Some(st) = cp.domains.get_mut(&key) {
        st.status = GcAllDomainStatus::Failed;
        st.error = Some(msg.clone());
    }
    GcAllDomainResult {
        kind,
        domain: key,
        ok: false,
        error: Some(msg),
        run_id: None,
        effects: 0,
        variants: 0,
        units: 0,
    }
}

/// 给进度事件打上域名前缀，便于 TUI/Web 按域分路、互不打断。
fn tag_progress(msg: ExtractProgress, tag: &str) -> ExtractProgress {
    let prefix = |s: String| {
        if s.starts_with(tag) || s.starts_with(&format!("{tag} ·")) {
            s
        } else {
            format!("{tag} · {s}")
        }
    };
    match msg {
        ExtractProgress::Stage { label } => ExtractProgress::Stage {
            label: prefix(label),
        },
        ExtractProgress::LlmDelta { stage, text } => ExtractProgress::LlmDelta {
            stage: prefix(stage),
            text,
        },
        ExtractProgress::Thinking { stage } => ExtractProgress::Thinking {
            stage: prefix(stage),
        },
        ExtractProgress::ReasoningDelta { stage, text } => ExtractProgress::ReasoningDelta {
            stage: prefix(stage),
            text,
        },
        ExtractProgress::Analyzing { index, total } => ExtractProgress::Stage {
            label: format!("{tag} · 分析 {index}/{total}"),
        },
        ExtractProgress::Merging => ExtractProgress::Stage {
            label: format!("{tag} · 汇总"),
        },
        ExtractProgress::Chunked {
            chapters,
            chunks,
            extract_unit,
        } => ExtractProgress::Stage {
            label: match extract_unit {
                Some(ExtractUnitMode::Chapter) => {
                    format!("{tag} · 已按章拆分 {chapters} 章")
                }
                Some(ExtractUnitMode::TokenChunk) => {
                    format!("{tag} · 已按 token 装箱 {chunks} 段")
                }
                None => format!("{tag} · 已切分 {chunks} 段"),
            },
        },
        other => other,
    }
}

fn spawn_progress_proxy(
    parent: &Option<mpsc::UnboundedSender<ExtractProgress>>,
    tag: &str,
) -> Option<mpsc::UnboundedSender<ExtractProgress>> {
    let parent = parent.clone()?;
    let tag = tag.to_string();
    let (tx, mut rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            let _ = parent.send(tag_progress(msg, &tag));
        }
    });
    Some(tx)
}

fn domain_tag(kind: CraftExtractKind) -> &'static str {
    match kind {
        CraftExtractKind::ParagraphEffect => "pe",
        CraftExtractKind::ChapterOutline => "co",
        CraftExtractKind::Worldview => "wv",
        CraftExtractKind::CharacterCase => "cc",
        CraftExtractKind::ShuangdianCase => "sd",
        CraftExtractKind::VolumeOutline => "vo",
        CraftExtractKind::WritingStyleCase => "ws",
        CraftExtractKind::Foreshadowing => "fh",
        _ => "gc",
    }
}

pub(super) async fn run_domains(
    extractors: &GcAllExtractors,
    base: &EvolutionInput,
    opts: &GcAllOpts,
    parent_dir: &Path,
    cp: &mut GcAllCheckpoint,
    focus: Option<String>,
    roster: Vec<String>,
) -> Result<GcAllResult, EvolutionError> {
    let pending_kinds: Vec<CraftExtractKind> = GC_ALL_DOMAIN_ORDER
        .iter()
        .copied()
        .filter(|k| {
            let key = domain_key(*k);
            match cp.domains.get(key).map(|s| &s.status) {
                Some(GcAllDomainStatus::Done) => false,
                _ => true,
            }
        })
        .collect();

    let mut domain_results: Vec<GcAllDomainResult> = Vec::new();

    for kind in GC_ALL_DOMAIN_ORDER {
        let key = domain_key(*kind);
        if let Some(st) = cp.domains.get(key) {
            if st.status == GcAllDomainStatus::Done {
                domain_results.push(GcAllDomainResult {
                    kind: *kind,
                    domain: key.into(),
                    ok: true,
                    error: None,
                    run_id: st.run_id.clone(),
                    effects: st.effects,
                    variants: st.variants,
                    units: st.units,
                });
            }
        }
    }

    if opts.parallel {
        let sem = Arc::new(Semaphore::new(opts.max_parallel.clamp(1, 8) as usize));
        let mut handles = Vec::new();
        // 先全部标 Running 并落盘，再立刻 spawn（permit 在任务内等待）
        for kind in &pending_kinds {
            let key = domain_key(*kind).to_string();
            if let Some(st) = cp.domains.get_mut(&key) {
                st.status = GcAllDomainStatus::Running;
            }
        }
        write_all_checkpoint(parent_dir, cp)?;

        for kind in pending_kinds {
            if cancelled(&base.cancel) {
                break;
            }
            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!("全量 · 启动 {}", kind.label()),
                },
            );

            let extractors = extractors.clone();
            let mut input = base.clone();
            input.focus_character = if kind == CraftExtractKind::CharacterCase {
                focus.clone()
            } else {
                None
            };
            // 全书提取，不再筛 pe/co 优例单元
            input.unit_indices = None;
            let tag = domain_tag(kind);
            input.progress = spawn_progress_proxy(&base.progress, tag);
            let cancel = base.cancel.clone();
            let sem = sem.clone();
            handles.push(tokio::spawn(async move {
                let _permit = match sem.acquire_owned().await {
                    Ok(p) => p,
                    Err(_) => {
                        return (
                            kind,
                            Err(EvolutionError::Message("并行闸门失败".into())),
                        );
                    }
                };
                if cancelled(&cancel) {
                    return (
                        kind,
                        Err(EvolutionError::Message("已取消提取".into())),
                    );
                }
                let r = run_one_domain(&extractors, kind, input).await;
                (kind, r)
            }));
        }

        let spawn_aborted = cancelled(&base.cancel) && handles.is_empty();
        for h in handles {
            let (kind, r) = h
                .await
                .map_err(|e| EvolutionError::Message(format!("域任务 join 失败：{e}")))?;
            let row = match r {
                Ok(full) => record_ok(cp, kind, &full),
                Err(e) => record_err(cp, kind, e),
            };
            domain_results.push(row);
            write_all_checkpoint(parent_dir, cp)?;
        }

        apply_parent_stage(cp);
        write_all_checkpoint(parent_dir, cp)?;
        if spawn_aborted {
            return Err(EvolutionError::Message("已取消提取".into()));
        }
    } else {
        let total = pending_kinds.len();
        for (i, kind) in pending_kinds.into_iter().enumerate() {
            if cancelled(&base.cancel) {
                apply_parent_stage(cp);
                write_all_checkpoint(parent_dir, cp)?;
                return Err(EvolutionError::Message("已取消提取".into()));
            }
            let key = domain_key(kind).to_string();
            if let Some(st) = cp.domains.get_mut(&key) {
                st.status = GcAllDomainStatus::Running;
            }
            write_all_checkpoint(parent_dir, cp)?;
            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!("全量 · {}/{} · {}", i + 1, total.max(1), kind.label()),
                },
            );

            let mut input = base.clone();
            input.focus_character = if kind == CraftExtractKind::CharacterCase {
                focus.clone()
            } else {
                None
            };
            input.unit_indices = None;
            let tag = domain_tag(kind);
            input.progress = spawn_progress_proxy(&base.progress, tag);

            let row = match run_one_domain(extractors, kind, input).await {
                Ok(full) => record_ok(cp, kind, &full),
                Err(e) => record_err(cp, kind, e),
            };
            domain_results.push(row);
            write_all_checkpoint(parent_dir, cp)?;
        }
        apply_parent_stage(cp);
        write_all_checkpoint(parent_dir, cp)?;
    }

    domain_results.sort_by_key(|d| {
        GC_ALL_DOMAIN_ORDER
            .iter()
            .position(|k| *k == d.kind)
            .unwrap_or(99)
    });
    let mut seen = std::collections::HashSet::new();
    domain_results.retain(|d| seen.insert(d.domain.clone()));

    Ok(GcAllResult {
        parent_run_dir: Some(parent_dir.to_path_buf()),
        roster,
        pe_units: Vec::new(),
        co_units: Vec::new(),
        parallel: opts.parallel,
        domains: domain_results,
    })
}
