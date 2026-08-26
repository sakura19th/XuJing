//! extract sub-module
use super::*;

pub(crate) fn start_craft_extract(
    kind: CraftExtractKind,
    path: std::path::PathBuf,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    brief: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    match kind {
        CraftExtractKind::WritingStyle => {
            start_writing_style_extract(
                path,
                max_chunks,
                max_chapters,
                brief,
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
            )
        }
        CraftExtractKind::Custom => {
            start_custom_extract(
                path,
                max_chunks,
                max_chapters,
                brief,
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
            )
        }
        CraftExtractKind::ParagraphEffect
        | CraftExtractKind::ChapterOutline
        | CraftExtractKind::Worldview
        | CraftExtractKind::CharacterCase => {
            lines.push(err(format!(
                "{}请用 /gc run（勿经 start_craft_extract）",
                kind.label()
            )));
        }
        other => start_outline_extract(
            other,
            path,
            max_chunks,
            max_chapters,
            brief,
            ui_mode,
            lines,
            params,
            gen_tx,
            follow_bottom,
        ),
    }
}

pub(crate) struct RepoReverseMerger {
    conn: Arc<Mutex<Connection>>,
    project_id: String,
    source_path: String,
    run_id: String,
}

impl ReverseWorldMerger for RepoReverseMerger {
    fn snapshot(&self, kind: ReverseKind) -> Result<serde_json::Value, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let repo = ProjectRepo::new(&conn);
        repo.snapshot_reverse_kind_for_source(&self.project_id, kind, &self.source_path)
            .map_err(|e| e.to_string())
    }

    fn apply_merged(
        &self,
        kind: ReverseKind,
        merged: &serde_json::Value,
    ) -> Result<ReverseChunkMergeReport, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let repo = ProjectRepo::new(&conn);
        let stats = repo
            .apply_reverse_merged_for_source(
                &self.project_id,
                kind,
                &self.source_path,
                Some(&self.run_id),
                merged,
            )
            .map_err(|e| e.to_string())?;
        Ok(ReverseChunkMergeReport {
            applied: stats.applied,
            skipped: stats.skipped,
            warnings: stats.warnings,
        })
    }
}

pub(crate) fn start_world_reverse_extract(
    kind: ReverseKind,
    path: std::path::PathBuf,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    brief: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let craft_types = resolve_craft_types(&params.project_root);
    let extractor = params.reverse_extractor.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let path_str = path.to_string_lossy().into_owned();
    let chunk_tokens = params.extractor_chunk_tokens;
    let overlap_tokens = params.extractor_overlap_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let source_norm = ProjectRepo::normalize_craft_source_path(&project_root, &path_str);
    let run_id = {
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            repo.ensure_reverse_run(&project_id, &source_norm, kind)
                .unwrap_or_default()
        } else {
            String::new()
        }
    };
    let merger = RepoReverseMerger {
        conn: params.conn.clone(),
        project_id: project_id.clone(),
        source_path: source_norm.clone(),
        run_id: run_id.clone(),
    };

    if kind == ReverseKind::OutlineVolumeChapter {
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            if let Ok(snap) =
                repo.snapshot_reverse_kind_for_source(&project_id, kind, &source_norm)
            {
                let n = snap
                    .get("volumes")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                if n > 0 {
                    lines.push(sys(format!(
                        "蓝本表已有 {n} 卷，将与本次逆向叠加合并；要干净重抽请先清 reverse 蓝本。"
                    )));
                }
            }
        }
    }
    if kind == ReverseKind::Character {
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            if let Ok(snap) =
                repo.snapshot_reverse_kind_for_source(&project_id, kind, &source_norm)
            {
                let n = snap
                    .get("characters")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                if n > 0 {
                    lines.push(sys(format!(
                        "蓝本表已有 {n} 人，将与本次逆向叠加合并；要干净重抽请先清 reverse 蓝本。"
                    )));
                }
            }
        }
    }

    let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false).replace('，', " · ");
    lines.push(sys(format!(
        "逆向 · {}（写入 reverse 蓝本表，不写世界）：{}{} · Esc 可取消",
        kind.label(),
        path.display(),
        limit_note,
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });
        let finish_conn = merger.conn.clone();
        let finish_run_id = run_id.clone();
        let result = extractor
            .run_kind(
                kind,
                EvolutionInput {
                    path: Some(path_str),
                    project_id: project_id.clone(),
                    craft_types,
                    text_excerpt: None,
                    model: chunk_llm.model.clone(),
                    temperature: chunk_llm.temperature,
                    extra_body: chunk_llm.extra_body.clone(),
                    merge_llm: Some(merge_llm),
                    audit_llm: None,
                    revise_llm: None,
                    chunk_tokens: Some(chunk_tokens),
                    overlap_tokens: Some(overlap_tokens),
                    prefer_chapter_boundary: Some(prefer_chapter),
                    extract_unit: xujing_craft::ExtractUnitMode::Chapter,
                    project_root: Some(project_root),
                    cancel: Some(cancel_bg),
                    progress: Some(prog_tx),
                    max_chunks,
                    max_chapters,
                    brief,
                    existing_global_effects_summary: None,
                    focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
                    window_tokens: None,
                },
                &merger,
            )
            .await
            .map_err(|e| e.to_string());
        if !finish_run_id.is_empty() {
            if let Ok(conn) = finish_conn.lock() {
                let repo = ProjectRepo::new(&conn);
                let status = if result.is_ok() { "complete" } else { "failed" };
                let _ = repo.finish_reverse_run(&finish_run_id, status);
            }
        }
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::ReverseDone(result));
    });
}

pub(crate) fn start_custom_extract(
    path: std::path::PathBuf,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    brief: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let craft_types = resolve_craft_types(&params.project_root);
    let extractor = params.custom_extractor.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let path_str = path.to_string_lossy().into_owned();
    let chunk_tokens = params.extractor_chunk_tokens;
    let overlap_tokens = params.extractor_overlap_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();

    let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false);
    lines.push(sys(format!(
        "提取 · 自定义技法（chunk_tokens≈{}{}）：{} · Esc 可取消",
        chunk_tokens,
        limit_note,
        path.display()
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });
        let result = extractor
            .run_full(EvolutionInput {
                path: Some(path_str),
                project_id,
                craft_types,
                text_excerpt: None,
                model: chunk_llm.model.clone(),
                temperature: chunk_llm.temperature,
                extra_body: chunk_llm.extra_body.clone(),
                merge_llm: Some(merge_llm),
                audit_llm: None,
                revise_llm: None,
                chunk_tokens: Some(chunk_tokens),
                overlap_tokens: Some(overlap_tokens),
                prefer_chapter_boundary: Some(prefer_chapter),
                extract_unit: xujing_craft::ExtractUnitMode::Chapter,
                project_root: Some(project_root),
                cancel: Some(cancel_bg),
                progress: Some(prog_tx),
                max_chunks,
                max_chapters,
                brief,
                existing_global_effects_summary: None,
                focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
                window_tokens: None,
            })
            .await
            .map_err(|e| e.to_string());
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::ExtractDone(result));
    });
}

pub(crate) fn start_outline_extract(
    kind: CraftExtractKind,
    path: std::path::PathBuf,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    brief: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let craft_types = resolve_craft_types(&params.project_root);
    let extractor = outline_extractor_for(params, kind);
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let audit_llm = stage_llm_from_params(params, "extract_audit");
    let revise_llm = stage_llm_from_params(params, "extract_revise");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let path_str = path.to_string_lossy().into_owned();
    let chunk_tokens = params.extractor_chunk_tokens;
    let overlap_tokens = params.extractor_overlap_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();

    let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false);
    lines.push(sys(format!(
        "提取 · {}提取+结构审计（章优先装箱，chunk_tokens≈{}{}）：{} · Esc 可取消",
        kind.label(),
        chunk_tokens,
        limit_note,
        path.display()
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });

        let result = extractor
            .run_full(EvolutionInput {
                path: Some(path_str),
                project_id,
                craft_types,
                text_excerpt: None,
                model: chunk_llm.model.clone(),
                temperature: chunk_llm.temperature,
                extra_body: chunk_llm.extra_body.clone(),
                merge_llm: Some(merge_llm.clone()),
                audit_llm: Some(audit_llm.clone()),
                revise_llm: Some(revise_llm.clone()),
                chunk_tokens: Some(chunk_tokens),
                overlap_tokens: Some(overlap_tokens),
                prefer_chapter_boundary: Some(prefer_chapter),
                extract_unit: xujing_craft::ExtractUnitMode::Chapter,
                project_root: Some(project_root),
                cancel: Some(cancel_bg),
                progress: Some(prog_tx),
                max_chunks,
                max_chapters,
                brief,
                existing_global_effects_summary: None,
                focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
                window_tokens: None,
            })
            .await
            .map_err(|e| e.to_string());
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::ExtractDone(result));
    });
}

pub(crate) fn outline_extractor_for(params: &RunParams, kind: CraftExtractKind) -> Arc<OutlineCraftExtractor> {
    match kind {
        CraftExtractKind::OutlineMaster => params.outline_master.clone(),
        CraftExtractKind::OutlineVolumeChapter => params.outline_volume_chapter.clone(),
        CraftExtractKind::OutlineBeats => params.outline_beats.clone(),
        CraftExtractKind::Character => params.character_extractor.clone(),
        CraftExtractKind::Shuangdian => params.shuangdian_extractor.clone(),
        CraftExtractKind::WritingStyle
        | CraftExtractKind::Custom
        | CraftExtractKind::ParagraphEffect
        | CraftExtractKind::ChapterOutline
        | CraftExtractKind::Worldview
        | CraftExtractKind::CharacterCase
        | CraftExtractKind::ShuangdianCase
        | CraftExtractKind::VolumeOutline
        | CraftExtractKind::WritingStyleCase
        | CraftExtractKind::Foreshadowing
        | CraftExtractKind::PlotLoop => {
            unreachable!("writing_style/custom/global crafts 不应调用 outline_extractor_for")
        }
    }
}

pub(crate) fn start_writing_style_extract(
    path: std::path::PathBuf,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    brief: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
        let craft_types = resolve_craft_types(&params.project_root);
        let extractor = params.style_extractor.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
        let chunk_llm = stage_llm_from_params(params, "extract_chunk");
        let merge_llm = stage_llm_from_params(params, "extract_merge");
        let audit_llm = stage_llm_from_params(params, "extract_audit");
        let revise_llm = stage_llm_from_params(params, "extract_revise");
        let project_id = params.project_id.clone();
        let project_root = params.project_root.to_string_lossy().into_owned();
        let path_str = path.to_string_lossy().into_owned();
        let chunk_tokens = params.extractor_chunk_tokens;
        let overlap_tokens = params.extractor_overlap_tokens;
        let prefer_chapter = params.extractor_prefer_chapter_boundary;
        let cancel_bg = cancel.clone();
        let done_tx = gen_tx.clone();
        let prog_forward = gen_tx.clone();

        let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false);
        lines.push(sys(format!(
            "提取 · 文风提取+章级审计（章优先装箱，chunk_tokens≈{}{}）：{} · Esc 可取消",
            chunk_tokens,
            limit_note,
            path.display()
        )));
        *ui_mode = UiMode::Extracting {
            cancel: cancel.clone(),
        };
        *follow_bottom = true;

        tokio::spawn(async move {
            let forward = tokio::spawn(async move {
                while let Some(p) = prog_rx.recv().await {
                    let _ = prog_forward.send(GenMsg::ExtractProgress(p));
                }
            });

            let result = extractor
                .run_full(EvolutionInput {
                    path: Some(path_str),
                    project_id,
                    craft_types,
                    text_excerpt: None,
                    model: chunk_llm.model.clone(),
                    temperature: chunk_llm.temperature,
                    extra_body: chunk_llm.extra_body.clone(),
                    merge_llm: Some(merge_llm.clone()),
                    audit_llm: Some(audit_llm.clone()),
                    revise_llm: Some(revise_llm.clone()),
                    chunk_tokens: Some(chunk_tokens),
                    overlap_tokens: Some(overlap_tokens),
                    prefer_chapter_boundary: Some(prefer_chapter),
                    extract_unit: xujing_craft::ExtractUnitMode::Chapter,
                    project_root: Some(project_root),
                    cancel: Some(cancel_bg),
                    progress: Some(prog_tx),
                    max_chunks,
                    max_chapters,
                    brief,
                    existing_global_effects_summary: None,
                    focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
                    window_tokens: None,
                })
                .await
                .map_err(|e| e.to_string());
            let _ = forward.await;
            let _ = done_tx.send(GenMsg::ExtractDone(result));
        });
}

pub(crate) fn do_commit_crafts(
    params: &mut RunParams,
    pending: &mut PendingCraftUpdate,
) -> Result<String, String> {
    let Some(ref craft) = pending.row else {
        return Err("无待写入技法档案".into());
    };
    let kind = pending.kind;
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let n = repo
        .commit_craft_kind(kind, &params.project_id, craft)
        .map_err(|e| e.to_string())?;
    pending.committed = true;
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(
            params.session_meta.turn_count,
            TranscriptKind::System,
            format!("技法人库 {n} 条·{}·来源 {}", kind.label(), pending.source_path),
        ),
    );
    Ok(format!(
        "已写入{}技法（同 source_path 覆盖）。可用 /craft 查看。",
        kind.label()
    ))
}
