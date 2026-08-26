//! extract sub-module
use super::*;

pub(crate) fn apply_extract_resume_result(
    result: ExtractResumeResult,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    match result {
        ExtractResumeResult::AlreadyDone { run_dir } => {
            lines.push(sys(format!(
                "该提取已入库完成：{}",
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
        }
        ExtractResumeResult::RestoreAudit { ui, run_dir } => {
            let kind_label = ui.pending.kind.label();
            let is_style = matches!(ui.pending.kind, CraftExtractKind::WritingStyle);
            let summary = audit_report_summary_for(&ui.audit, kind_label, is_style);
            lines.push(sys(format!(
                "已恢复{}审计确认（{}）",
                kind_label,
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
            push_audit_summary_lines(lines, &summary, ui.audit.suggest_pass);
            enter_style_audit_card(
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
                ui.pending,
                ui.profile,
                ui.audit,
                ui.round,
                ui.sample_title,
                ui.sample_text,
                Some(run_dir),
            );
        }
        ExtractResumeResult::RestoreConfirm { pending, run_dir } => {
            let summary = craft_diff_summary(&pending);
            lines.push(sys(format!(
                "已恢复技法人库确认（{}）",
                run_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
            )));
            lines.push(sys(summary));
            let req = if goal_active(params) {
                choice3_request(
                    "craft",
                    "技法",
                    "是否将候选技法写入技法库？",
                    "提交(推荐)",
                    "确认入库",
                    "丢弃候选",
                    "不写入技法库",
                    "暂停 Goal",
                    "丢弃候选并暂停编排",
                )
            } else {
                yes_no_request(
                    "craft",
                    "技法",
                    "是否将候选技法写入技法库？",
                    "提交",
                    "确认入库",
                    "取消",
                    "丢弃候选",
                )
            };
            enter_or_llm_gate(
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
                req,
                UserInputPurpose::CraftConfirm {
                    pending,
                    run_dir: Some(run_dir),
                },
            );
        }
        ExtractResumeResult::Ran(full) => {
            let kind_label = full.pending.kind.label();
            let is_style = matches!(full.pending.kind, CraftExtractKind::WritingStyle);
            let summary = audit_report_summary_for(&full.audit, kind_label, is_style);
            lines.push(sys(format!(
                "{}续跑完成，进入审计确认",
                kind_label
            )));
            push_audit_summary_lines(lines, &summary, full.audit.suggest_pass);
            enter_style_audit_card(
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
                full.pending,
                full.profile,
                full.audit,
                0,
                full.sample_chapter_title,
                full.sample_chapter_text,
                full.run_dir,
            );
        }
    }
}

pub(crate) fn start_extract_resume(
    run_id: &str,
    back_stage: Option<ExtractStage>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let run_dir = if run_id.trim().is_empty() {
        match latest_incomplete_run_where(&params.project_root, |r| !is_global_extract_run(r)) {
            Ok(Some(p)) => p,
            Ok(None) => {
                lines.push(err("没有可续跑的项目提取记录（均为 done 或为空）。用 /extract runs 查看。"));
                return;
            }
            Err(e) => {
                lines.push(err(e.to_string()));
                return;
            }
        }
    } else {
        match resolve_run_dir(&params.project_root, run_id) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e.to_string()));
                return;
            }
        }
    };

    let kind = resolve_extract_kind_from_run(&run_dir);
    if kind.writes_global_craft() {
        lines.push(sys(format!(
            "检测到全局技法 run（{}），改走 /gc resume …",
            kind.label()
        )));
        start_gc_resume(run_id, ui_mode, lines, params, gen_tx, follow_bottom);
        return;
    }

    // 同步可恢复的确认态（不跑 LLM）
    if back_stage.is_none() {
        match xujing_craft::try_restore_extract_ui(&run_dir) {
            Ok(Some(r)) => {
                apply_extract_resume_result(
                    r,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
                *follow_bottom = true;
                return;
            }
            Ok(None) => {}
            Err(e) => {
                lines.push(err(e.to_string()));
                return;
            }
        }
    }

    let craft_types = resolve_craft_types(&params.project_root);
    if matches!(kind, CraftExtractKind::Custom) {
        lines.push(err(
            "自定义提取暂不支持 resume/back，请重新 /extract run custom <文件> --brief \"…\"",
        ));
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let audit_llm = stage_llm_from_params(params, "extract_audit");
    let revise_llm = stage_llm_from_params(params, "extract_revise");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let chunk_tokens = params.extractor_chunk_tokens;
    let overlap_tokens = params.extractor_overlap_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let run_label = run_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_string();
    let style_ex = params.style_extractor.clone();
    let outline_ex = if matches!(kind, CraftExtractKind::WritingStyle) {
        None
    } else {
        Some(outline_extractor_for(params, kind))
    };

    let msg = if let Some(st) = back_stage {
        format!(
            "提取 · 退回 {} 后重跑（{}·{}）· Esc 可取消",
            st.as_str(),
            kind.label(),
            run_label
        )
    } else {
        format!(
            "提取 · 断点续跑（{}·{}）· Esc 可取消",
            kind.label(),
            run_label
        )
    };
    lines.push(sys(msg));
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
        let input = EvolutionInput {
            path: None,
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
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        };
        let result = if let Some(ex) = outline_ex {
            if let Some(stage) = back_stage {
                ex.back_and_resume(input, run_dir, stage)
                    .await
                    .map_err(|e| e.to_string())
            } else {
                ex.resume_run(input, run_dir)
                    .await
                    .map_err(|e| e.to_string())
            }
        } else if let Some(stage) = back_stage {
            style_ex
                .back_and_resume(input, run_dir, stage)
                .await
                .map_err(|e| e.to_string())
        } else {
            style_ex
                .resume_run(input, run_dir)
                .await
                .map_err(|e| e.to_string())
        };
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::ExtractResumeDone(result));
    });
}

/// `/gc` 专用：剥离 `--character=名字` / `--character 名字`，返回剩余与聚焦角色。
pub(crate) fn start_gc_resume(
    run_id: &str,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let run_dir = if run_id.trim().is_empty() {
        match latest_incomplete_run_where(&params.project_root, is_global_extract_run) {
            Ok(Some(p)) => p,
            Ok(None) => {
                lines.push(err("没有可续跑的全局技法提取记录（pe/co/wv/cc/sd/vo/ws/fh/pl/all 均为 done 或为空）。用 /gc runs 查看。"));
                return;
            }
            Err(e) => {
                lines.push(err(e.to_string()));
                return;
            }
        }
    } else {
        match resolve_run_dir(&params.project_root, run_id) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e.to_string()));
                return;
            }
        }
    };
    let run_name = run_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if run_name.starts_with("all_") {
        start_global_all_resume(
            run_dir,
            ui_mode,
            lines,
            params,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    let kind = resolve_extract_kind_from_run(&run_dir);
    if !kind.writes_global_craft() {
        lines.push(err(format!(
            "run「{}」不是全局技法（{}）。项目技法请用 /extract resume",
            run_name,
            kind.label()
        )));
        return;
    }
    start_global_kind_resume(
        kind,
        run_dir,
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
    );
}

/// pe / co / wv / cc / sd 共用续跑入口。
pub(crate) fn start_global_kind_resume(
    kind: CraftExtractKind,
    run_dir: PathBuf,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    if kind == CraftExtractKind::ParagraphEffect {
        if let Ok(Some(pending)) = xujing_craft::load_paragraph_effect_pending(&run_dir) {
            if pending.committed {
                lines.push(sys(format!(
                    "该段效 run 已入库完成（{}）",
                    run_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("?")
                )));
                *follow_bottom = true;
                return;
            }
        }
    }

    let domain = match kind {
        CraftExtractKind::ChapterOutline => xujing_db::DOMAIN_CHAPTER_OUTLINE,
        CraftExtractKind::Worldview => xujing_db::DOMAIN_WORLDVIEW,
        CraftExtractKind::CharacterCase => xujing_db::DOMAIN_CHARACTER_CASE,
        CraftExtractKind::ShuangdianCase => xujing_db::DOMAIN_SHUANGDIAN,
        CraftExtractKind::VolumeOutline => xujing_db::DOMAIN_VOLUME_OUTLINE,
        CraftExtractKind::WritingStyleCase => xujing_db::DOMAIN_WRITING_STYLE,
        CraftExtractKind::Foreshadowing => xujing_db::DOMAIN_FORESHADOWING,
        CraftExtractKind::PlotLoop => xujing_db::DOMAIN_PLOT_LOOP,
        _ => xujing_db::DOMAIN_PARAGRAPH_EFFECT,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let chunk_tokens = params.extractor_chunk_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let window_tokens = params.extractor_window_tokens;
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let run_label = run_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_string();
    let pe = params.paragraph_effect_extractor.clone();
    let co = params.chapter_outline_extractor.clone();
    let wv = params.worldview_extractor.clone();
    let cc = params.character_case_extractor.clone();
    let sdc = params.shuangdian_gc_extractor.clone();
    let vo = params.volume_outline_extractor.clone();
    let wsg = params.writing_style_gc_extractor.clone();
    let fh = params.foreshadowing_extractor.clone();
    let pl = params.plot_loop_extractor.clone();

    let catalog = match open_global_crafts_db() {
        Ok(conn) => {
            let repo = GlobalCraftsRepo::new(&conn);
            repo.effects_catalog_summary(domain, GLOBAL_CATALOG_FULL_LIMIT)
                .unwrap_or_else(|_| "（全局技法库为空）".into())
        }
        Err(_) => "（全局技法库为空）".into(),
    };

    lines.push(sys(format!(
        "提取 · 断点续跑（{}·{}）· Esc 可取消",
        kind.label(),
        run_label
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
        let input = EvolutionInput {
            path: None,
            project_id,
            craft_types: vec![],
            text_excerpt: None,
            model: chunk_llm.model.clone(),
            temperature: chunk_llm.temperature,
            extra_body: chunk_llm.extra_body.clone(),
            merge_llm: Some(merge_llm),
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(chunk_tokens),
            overlap_tokens: None,
            prefer_chapter_boundary: Some(prefer_chapter),
            extract_unit: ExtractUnitMode::Chapter,
            project_root: Some(project_root),
            cancel: Some(cancel_bg),
            progress: Some(prog_tx),
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: Some(catalog),
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(window_tokens),
        };
        let result = match kind {
            CraftExtractKind::ChapterOutline => {
                co.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::Worldview => {
                wv.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::CharacterCase => {
                cc.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::ShuangdianCase => {
                sdc.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::VolumeOutline => {
                vo.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::WritingStyleCase => {
                wsg.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::Foreshadowing => {
                fh.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::PlotLoop => {
                pl.resume_run(input, run_dir).await.map_err(|e| e.to_string())
            }
            _ => pe.resume_run(input, run_dir).await.map_err(|e| e.to_string()),
        };
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::GlobalExtractDone(result));
    });
}
