//! 八域顺序/并行执行（嵌套子目录 + 单元级续跑）。

use super::*;
use crate::checkpoint::{load_checkpoint, ExtractStage};
use crate::failed_units::has_failed_units_for_kind;
use crate::paragraph_effect::ParagraphEffectExtractResult;
use crate::ExtractProgress;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{mpsc, Semaphore};

/// 父目录下稳定子目录短码（与单域 prepare 前缀一致）。
pub(super) fn domain_child_name(kind: CraftExtractKind) -> &'static str {
    match kind {
        CraftExtractKind::ParagraphEffect => "pe",
        CraftExtractKind::ChapterOutline => "co",
        CraftExtractKind::Worldview => "wv",
        CraftExtractKind::CharacterCase => "cc",
        CraftExtractKind::ShuangdianCase => "sdc",
        CraftExtractKind::VolumeOutline => "vo",
        CraftExtractKind::WritingStyleCase => "wsg",
        CraftExtractKind::Foreshadowing => "fh",
        _ => "gc",
    }
}

fn source_matches(a: &str, b: &str) -> bool {
    let na = a.replace('\\', "/");
    let nb = b.replace('\\', "/");
    if na == nb {
        return true;
    }
    Path::new(&na).file_name() == Path::new(&nb).file_name()
}

fn dir_should_resume(dir: &Path, kind: CraftExtractKind) -> bool {
    let incomplete = matches!(
        load_checkpoint(dir),
        Ok(Some(cp)) if cp.stage != ExtractStage::Done
    );
    incomplete || has_failed_units_for_kind(dir, kind)
}

/// 父账 Done 但仍有解析失败名单 → 仍须 resume 整单元补跑。
fn domain_needs_work(cp: &GcAllCheckpoint, parent_dir: &Path, kind: CraftExtractKind) -> bool {
    let key = domain_key(kind);
    match cp.domains.get(key).map(|s| &s.status) {
        Some(GcAllDomainStatus::Done) => {
            let known = cp.domains.get(key).and_then(|s| s.run_id.clone());
            if let Some(id) = known.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let nested = parent_dir.join(id);
                if nested.is_dir() {
                    return has_failed_units_for_kind(&nested, kind);
                }
                if let Some(root) = parent_dir.parent() {
                    let flat = root.join(id);
                    if flat.is_dir() {
                        return has_failed_units_for_kind(&flat, kind);
                    }
                }
            }
            let child = parent_dir.join(domain_child_name(kind));
            has_failed_units_for_kind(&child, kind)
        }
        _ => true,
    }
}

/// 域 run_id 标签：一律取目录名（嵌套短码或旧平级全名）。
fn run_id_label(dir: &Path) -> String {
    dir.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("?")
        .to_string()
}

/// 旧平级 `wv_<ts>_…`：按 source 匹配最新未完成目录。
fn find_legacy_flat_run(
    parent_dir: &Path,
    kind: CraftExtractKind,
    source_path: &str,
) -> Option<PathBuf> {
    let runs_root = parent_dir.parent()?;
    let prefix = format!("{}_", domain_child_name(kind));
    let mut best: Option<(u64, PathBuf)> = None;
    let entries = std::fs::read_dir(runs_root).ok()?;
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let name = p.file_name()?.to_str()?.to_string();
        if !name.starts_with(&prefix) {
            continue;
        }
        // 跳过嵌套在 all_* 下的路径（本查找只扫平级）
        if name == domain_child_name(kind) {
            continue;
        }
        let Ok(Some(cp)) = load_checkpoint(&p) else {
            continue;
        };
        if cp.stage == ExtractStage::Done {
            continue;
        }
        if !source_matches(&cp.source_path, source_path) {
            continue;
        }
        let updated = if cp.updated_at > 0 {
            cp.updated_at
        } else {
            ent.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0)
        };
        match &best {
            Some((u, _)) if *u >= updated => {}
            _ => best = Some((updated, p)),
        }
    }
    best.map(|(_, p)| p)
}

/// 解析本域落盘目录：优先 known run_id → 嵌套短码 → 旧平级 → 新建嵌套。
/// 返回 `(dir, should_resume)`。
pub(super) fn resolve_domain_dir(
    parent_dir: &Path,
    kind: CraftExtractKind,
    source_path: &str,
    known_run_id: Option<&str>,
) -> Result<(PathBuf, bool), EvolutionError> {
    if let Some(id) = known_run_id.map(str::trim).filter(|s| !s.is_empty()) {
        let nested = parent_dir.join(id);
        if nested.is_dir() {
            return Ok((nested.clone(), dir_should_resume(&nested, kind)));
        }
        if let Some(root) = parent_dir.parent() {
            let flat = root.join(id);
            if flat.is_dir() {
                return Ok((flat.clone(), dir_should_resume(&flat, kind)));
            }
        }
    }

    let child = domain_child_name(kind);
    let nested = parent_dir.join(child);
    if dir_should_resume(&nested, kind) {
        return Ok((nested, true));
    }
    if let Some(flat) = find_legacy_flat_run(parent_dir, kind, source_path) {
        return Ok((flat, true));
    }
    std::fs::create_dir_all(&nested).map_err(|e| {
        EvolutionError::Message(format!("创建全量域目录 {} 失败：{e}", nested.display()))
    })?;
    Ok((nested, false))
}

pub(super) async fn run_one_domain(
    extractors: &GcAllExtractors,
    kind: CraftExtractKind,
    mut input: EvolutionInput,
    run_dir: PathBuf,
    resume: bool,
) -> Result<ParagraphEffectExtractResult, EvolutionError> {
    let domain = domain_key(kind);
    input.existing_global_effects_summary = Some(catalog_for(domain));
    if resume {
        match kind {
            CraftExtractKind::ChapterOutline => {
                extractors.co.resume_run(input, run_dir).await
            }
            CraftExtractKind::Worldview => extractors.wv.resume_run(input, run_dir).await,
            CraftExtractKind::CharacterCase => {
                extractors.cc.resume_run(input, run_dir).await
            }
            CraftExtractKind::ShuangdianCase => {
                extractors.sdc.resume_run(input, run_dir).await
            }
            CraftExtractKind::VolumeOutline => {
                extractors.vo.resume_run(input, run_dir).await
            }
            CraftExtractKind::WritingStyleCase => {
                extractors.wsg.resume_run(input, run_dir).await
            }
            CraftExtractKind::Foreshadowing => {
                extractors.fh.resume_run(input, run_dir).await
            }
            _ => extractors.pe.resume_run(input, run_dir).await,
        }
    } else {
        match kind {
            CraftExtractKind::ChapterOutline => {
                extractors.co.run_full_in(input, run_dir).await
            }
            CraftExtractKind::Worldview => extractors.wv.run_full_in(input, run_dir).await,
            CraftExtractKind::CharacterCase => {
                extractors.cc.run_full_in(input, run_dir).await
            }
            CraftExtractKind::ShuangdianCase => {
                extractors.sdc.run_full_in(input, run_dir).await
            }
            CraftExtractKind::VolumeOutline => {
                extractors.vo.run_full_in(input, run_dir).await
            }
            CraftExtractKind::WritingStyleCase => {
                extractors.wsg.run_full_in(input, run_dir).await
            }
            CraftExtractKind::Foreshadowing => {
                extractors.fh.run_full_in(input, run_dir).await
            }
            _ => extractors.pe.run_full_in(input, run_dir).await,
        }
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

pub(super) fn record_err(
    cp: &mut GcAllCheckpoint,
    kind: CraftExtractKind,
    e: EvolutionError,
) -> GcAllDomainResult {
    let key = domain_key(kind).to_string();
    let msg = e.to_string();
    let existing_run_id = cp.domains.get(&key).and_then(|s| s.run_id.clone());
    if let Some(st) = cp.domains.get_mut(&key) {
        st.status = GcAllDomainStatus::Failed;
        st.error = Some(msg.clone());
        // 保留 run_id，便于续跑接到同一子目录
    }
    GcAllDomainResult {
        kind,
        domain: key,
        ok: false,
        error: Some(msg),
        run_id: existing_run_id,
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

fn prepare_pending_jobs(
    parent_dir: &Path,
    cp: &mut GcAllCheckpoint,
    pending_kinds: &[CraftExtractKind],
) -> Result<Vec<(CraftExtractKind, PathBuf, bool)>, EvolutionError> {
    let source = cp.source_path.as_str();
    let mut jobs = Vec::with_capacity(pending_kinds.len());
    for kind in pending_kinds {
        let key = domain_key(*kind).to_string();
        let known = cp.domains.get(&key).and_then(|s| s.run_id.clone());
        let (dir, resume) = resolve_domain_dir(parent_dir, *kind, source, known.as_deref())?;
        let label = run_id_label(&dir);
        if let Some(st) = cp.domains.get_mut(&key) {
            st.status = GcAllDomainStatus::Running;
            st.run_id = Some(label);
            st.error = None;
        }
        jobs.push((*kind, dir, resume));
    }
    write_all_checkpoint(parent_dir, cp)?;
    Ok(jobs)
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
        .filter(|k| domain_needs_work(cp, parent_dir, *k))
        .collect();

    let mut domain_results: Vec<GcAllDomainResult> = Vec::new();

    for kind in GC_ALL_DOMAIN_ORDER {
        let key = domain_key(*kind);
        if let Some(st) = cp.domains.get(key) {
            if st.status == GcAllDomainStatus::Done && !domain_needs_work(cp, parent_dir, *kind)
            {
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
        let jobs = prepare_pending_jobs(parent_dir, cp, &pending_kinds)?;
        let sem = Arc::new(Semaphore::new(opts.max_parallel.clamp(1, 8) as usize));
        let mut handles = Vec::new();

        for (kind, run_dir, resume) in jobs {
            if cancelled(&base.cancel) {
                break;
            }
            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "全量 · 启动 {}{}",
                        kind.label(),
                        if resume { "（续跑）" } else { "" }
                    ),
                },
            );

            let extractors = extractors.clone();
            let mut input = base.clone();
            input.focus_character = if kind == CraftExtractKind::CharacterCase {
                focus.clone()
            } else {
                None
            };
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
                let r = run_one_domain(&extractors, kind, input, run_dir, resume).await;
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
            let jobs = prepare_pending_jobs(parent_dir, cp, &[kind])?;
            let (_, run_dir, resume) = jobs
                .into_iter()
                .next()
                .ok_or_else(|| EvolutionError::Message("域任务准备失败".into()))?;
            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!(
                        "全量 · {}/{} · {}{}",
                        i + 1,
                        total.max(1),
                        kind.label(),
                        if resume { "（续跑）" } else { "" }
                    ),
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

            let row = match run_one_domain(extractors, kind, input, run_dir, resume).await {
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
