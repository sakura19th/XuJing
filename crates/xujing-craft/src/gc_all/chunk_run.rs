//! `/gc run all`：按装箱外层循环，每箱最多 max_parallel 路共享正文前缀分析。

use super::domains::{
    domain_needs_work, domain_tag, prepare_pending_jobs, record_err, record_ok, run_one_domain,
    spawn_progress_proxy_pub,
};
use super::*;
use crate::checkpoint::{load_checkpoint, ExtractStage};
use crate::failed_units::{failed_units_filename, load_failed_unit_nos};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

struct DomainUnitIndex {
    failed_nos: HashSet<i64>,
    next_chunk_index: Option<usize>,
    done: bool,
}

fn preload_domain_unit_index(dir: &Path, kind: CraftExtractKind) -> DomainUnitIndex {
    let failed_nos = failed_units_filename(kind)
        .map(|fname| load_failed_unit_nos(dir, fname))
        .unwrap_or_default();
    match load_checkpoint(dir) {
        Ok(Some(cp)) if cp.stage == ExtractStage::Done => DomainUnitIndex {
            failed_nos,
            next_chunk_index: None,
            done: true,
        },
        Ok(Some(cp)) => DomainUnitIndex {
            failed_nos,
            next_chunk_index: Some(cp.next_chunk_index.max(1)),
            done: false,
        },
        _ => DomainUnitIndex {
            failed_nos,
            next_chunk_index: None,
            done: false,
        },
    }
}

fn domain_needs_unit(idx: &DomainUnitIndex, chapter_no: i64) -> bool {
    if idx.failed_nos.contains(&chapter_no) {
        return true;
    }
    if idx.done {
        return false;
    }
    match idx.next_chunk_index {
        Some(next) => (chapter_no as usize) >= next,
        None => true,
    }
}

fn make_unit_input(
    base: &EvolutionInput,
    kind: CraftExtractKind,
    focus: &Option<String>,
    unit_ci: usize,
    defer_finalize: bool,
    progress: Option<tokio::sync::mpsc::UnboundedSender<ExtractProgress>>,
) -> EvolutionInput {
    let mut input = base.clone();
    input.window_tokens = Some(0);
    input.gc_all_prefix_cache = true;
    input.gc_all_defer_finalize = defer_finalize;
    input.unit_indices = if defer_finalize {
        Some(vec![unit_ci])
    } else {
        None
    };
    input.focus_character = if kind == CraftExtractKind::CharacterCase {
        focus.clone()
    } else {
        None
    };
    input.progress = progress;
    input
}

/// 按装箱对齐执行八域：每箱并行分析（共享前缀），全书结束后再 finalize。
pub(super) async fn run_domains_chunk_aligned(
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
        .filter(|k| domain_needs_work(cp, parent_dir, *k))
        .collect();

    let mut domain_results: Vec<GcAllDomainResult> = Vec::new();
    for kind in GC_ALL_DOMAIN_ORDER {
        let key = domain_key(*kind);
        if let Some(st) = cp.domains.get(key) {
            if st.status == GcAllDomainStatus::Done && !domain_needs_work(cp, parent_dir, *kind) {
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

    if pending_kinds.is_empty() {
        apply_parent_stage(cp);
        write_all_checkpoint(parent_dir, cp)?;
        return Ok(GcAllResult {
            parent_run_dir: Some(parent_dir.to_path_buf()),
            roster,
            pe_units: Vec::new(),
            co_units: Vec::new(),
            parallel: opts.parallel,
            domains: domain_results,
        });
    }

    let jobs = prepare_pending_jobs(parent_dir, cp, &pending_kinds)?;
    let job_map: HashMap<String, (CraftExtractKind, PathBuf, bool)> = jobs
        .into_iter()
        .map(|(k, d, r)| (domain_key(k).to_string(), (k, d, r)))
        .collect();

    let catalogs = Arc::new(catalog_map_for_kinds(&pending_kinds));
    let unit_index: HashMap<String, DomainUnitIndex> = job_map
        .iter()
        .map(|(key, (kind, dir, _))| (key.clone(), preload_domain_unit_index(dir, *kind)))
        .collect();

    let path_str = cp.source_path.clone();
    let text = if let Some(ref excerpt) = base.text_excerpt {
        excerpt.clone()
    } else {
        read_novel_file(Path::new(&path_str))?
    };
    let mut base = base.clone();
    base.text_excerpt = Some(text.clone());
    base.window_tokens = Some(0);
    base.gc_all_prefix_cache = true;

    let opts_chunk = ChunkOptions {
        chunk_tokens: base.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
        overlap_tokens: base.overlap_tokens.unwrap_or(2_000),
        prefer_chapter_boundary: base.prefer_chapter_boundary.unwrap_or(true),
    };
    let (units, chapter_base) = build_gc_analysis_units(
        &text,
        base.extract_unit,
        base.max_chapters,
        base.max_chunks,
        &opts_chunk,
    )
    .map_err(EvolutionError::Message)?;
    let unit_total = units.len();

    emit_progress(
        &base.progress,
        ExtractProgress::Chunked {
            chapters: unit_total,
            chunks: unit_total,
            extract_unit: Some(base.extract_unit),
        },
    );
    emit_progress(
        &base.progress,
        ExtractProgress::Stage {
            label: format!(
                "全量 · 按装箱对齐（{} 箱 · 并行≤{} · 不切窗 · 前缀缓存）",
                unit_total,
                if opts.parallel {
                    opts.max_parallel.clamp(1, 8)
                } else {
                    1
                }
            ),
        },
    );

    let max_p = if opts.parallel {
        opts.max_parallel.clamp(1, 8) as usize
    } else {
        1
    };

    let mut domain_hard_err: HashMap<String, String> = HashMap::new();

    for ci in 0..unit_total {
        if cancelled(&base.cancel) {
            apply_parent_stage(cp);
            write_all_checkpoint(parent_dir, cp)?;
            return Err(EvolutionError::Message("已取消提取".into()));
        }
        let chapter_no = (chapter_base + ci) as i64;
        let wave_kinds: Vec<CraftExtractKind> = pending_kinds
            .iter()
            .copied()
            .filter(|k| {
                let key = domain_key(*k);
                if domain_hard_err.contains_key(key) {
                    return false;
                }
                let idx = unit_index.get(key).expect("job");
                domain_needs_unit(idx, chapter_no)
            })
            .collect();
        if wave_kinds.is_empty() {
            continue;
        }

        emit_progress(
            &base.progress,
            ExtractProgress::Stage {
                label: format!(
                    "全量 · 装箱 {}/{} · {} 域",
                    ci + 1,
                    unit_total,
                    wave_kinds.len()
                ),
            },
        );

        for wave in wave_kinds.chunks(max_p) {
            let mut handles = Vec::new();
            for kind in wave {
                let kind = *kind;
                let key = domain_key(kind).to_string();
                let (_, run_dir, resume) = job_map.get(&key).cloned().unwrap();
                let use_resume = resume || run_dir.join("checkpoint.json").is_file() || ci > 0;
                let extractors = extractors.clone();
                let tag = domain_tag(kind);
                let progress = spawn_progress_proxy_pub(&base.progress, tag);
                let input = make_unit_input(&base, kind, &focus, ci, true, progress);
                let cancel = base.cancel.clone();
                let catalogs = catalogs.clone();
                handles.push(tokio::spawn(async move {
                    if cancelled(&cancel) {
                        return (
                            kind,
                            Err(EvolutionError::Message("已取消提取".into())),
                        );
                    }
                    let r = run_one_domain(
                        &extractors,
                        kind,
                        input,
                        run_dir,
                        use_resume,
                        catalogs.as_ref(),
                    )
                    .await;
                    (kind, r)
                }));
            }
            for h in handles {
                let (kind, r) = h
                    .await
                    .map_err(|e| EvolutionError::Message(format!("域任务 join 失败：{e}")))?;
                if let Err(e) = r {
                    if e.is_cancelled() {
                        apply_parent_stage(cp);
                        write_all_checkpoint(parent_dir, cp)?;
                        return Err(e);
                    }
                    domain_hard_err.insert(domain_key(kind).to_string(), e.to_string());
                    let _ = record_err(cp, kind, e);
                    write_all_checkpoint(parent_dir, cp)?;
                }
            }
        }
    }

    emit_progress(
        &base.progress,
        ExtractProgress::Stage {
            label: "全量 · 各域汇总入库".into(),
        },
    );
    let sem = Arc::new(Semaphore::new(max_p));
    let mut fin_handles = Vec::new();
    for kind in &pending_kinds {
        let kind = *kind;
        let key = domain_key(kind).to_string();
        if domain_hard_err.contains_key(&key) {
            continue;
        }
        let (_, run_dir, _) = job_map.get(&key).cloned().unwrap();
        let extractors = extractors.clone();
        let tag = domain_tag(kind);
        let progress = spawn_progress_proxy_pub(&base.progress, tag);
        let input = make_unit_input(&base, kind, &focus, 0, false, progress);
        let cancel = base.cancel.clone();
        let sem = sem.clone();
        let catalogs = catalogs.clone();
        fin_handles.push(tokio::spawn(async move {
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
            let r = run_one_domain(&extractors, kind, input, run_dir, true, catalogs.as_ref()).await;
            (kind, r)
        }));
    }

    for h in fin_handles {
        let (kind, r) = h
            .await
            .map_err(|e| EvolutionError::Message(format!("finalize join 失败：{e}")))?;
        let row = match r {
            Ok(full) => record_ok(cp, kind, &full),
            Err(e) => record_err(cp, kind, e),
        };
        domain_results.push(row);
        write_all_checkpoint(parent_dir, cp)?;
    }

    for (key, msg) in &domain_hard_err {
        if !domain_results.iter().any(|d| d.domain == *key) {
            let kind = pending_kinds
                .iter()
                .copied()
                .find(|k| domain_key(*k) == key.as_str())
                .unwrap_or(CraftExtractKind::Worldview);
            domain_results.push(GcAllDomainResult {
                kind,
                domain: key.clone(),
                ok: false,
                error: Some(msg.clone()),
                run_id: cp.domains.get(key).and_then(|s| s.run_id.clone()),
                effects: 0,
                variants: 0,
                units: 0,
            });
        }
    }

    apply_parent_stage(cp);
    write_all_checkpoint(parent_dir, cp)?;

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
