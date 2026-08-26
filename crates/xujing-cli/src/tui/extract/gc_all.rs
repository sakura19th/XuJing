//! `/gc run all` TUI 启动与完成处理。

use super::*;
use xujing_craft::{
    resume_global_all, run_global_all, GcAllExtractors, GcAllOpts, GcAllResult,
};

pub(crate) fn start_global_all_extract(
    path: std::path::PathBuf,
    extract_unit: ExtractUnitMode,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    focus_character: Option<String>,
    parallel: bool,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let path_str = path.to_string_lossy().into_owned();
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let chunk_tokens = params.extractor_chunk_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let window_tokens = params.extractor_window_tokens;
    let max_parallel = params.extractor_max_parallel;

    let mode_note = match extract_unit {
        ExtractUnitMode::TokenChunk => {
            format!("，按 token 装箱≈{chunk_tokens}")
        }
        ExtractUnitMode::Chapter => "，按章".to_string(),
    };
    let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false);
    let par_note = if parallel {
        format!(" · 并行≤{max_parallel}")
    } else {
        " · 顺序".into()
    };
    let focus_note = match focus_character.as_deref().map(str::trim) {
        Some(f) if !f.is_empty() => format!(" · 聚焦角色：{f}"),
        _ => " · 点名主角+4".into(),
    };
    lines.push(sys(format!(
        "全量提取 · 九类全局技法（写入全局库{}{}{}{}）：{} · Esc 可取消",
        mode_note,
        limit_note,
        par_note,
        focus_note,
        path.display()
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    let extractors = GcAllExtractors {
        pe: params.paragraph_effect_extractor.clone(),
        co: params.chapter_outline_extractor.clone(),
        wv: params.worldview_extractor.clone(),
        cc: params.character_case_extractor.clone(),
        sdc: params.shuangdian_gc_extractor.clone(),
        vo: params.volume_outline_extractor.clone(),
        wsg: params.writing_style_gc_extractor.clone(),
        fh: params.foreshadowing_extractor.clone(),
        pl: params.plot_loop_extractor.clone(),
    };
    let provider = params.provider.clone();

    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });
        let input = EvolutionInput {
            path: Some(path_str),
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
            extract_unit,
            project_root: Some(project_root),
            cancel: Some(cancel_bg),
            progress: Some(prog_tx),
            max_chunks,
            max_chapters,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(window_tokens),
        };
        let opts = GcAllOpts {
            parallel,
            max_parallel,
            focus_override: focus_character,
        };
        let result = run_global_all(provider, &extractors, input, opts)
            .await
            .map_err(|e| e.to_string());
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::GlobalAllExtractDone(result));
    });
}

pub(crate) fn start_global_all_resume(
    run_dir: std::path::PathBuf,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let chunk_tokens = params.extractor_chunk_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let window_tokens = params.extractor_window_tokens;
    let run_label = run_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("all")
        .to_string();

    lines.push(sys(format!(
        "续跑全量提取 · {run_label} · Esc 可取消"
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    let extractors = GcAllExtractors {
        pe: params.paragraph_effect_extractor.clone(),
        co: params.chapter_outline_extractor.clone(),
        wv: params.worldview_extractor.clone(),
        cc: params.character_case_extractor.clone(),
        sdc: params.shuangdian_gc_extractor.clone(),
        vo: params.volume_outline_extractor.clone(),
        wsg: params.writing_style_gc_extractor.clone(),
        fh: params.foreshadowing_extractor.clone(),
        pl: params.plot_loop_extractor.clone(),
    };
    let provider = params.provider.clone();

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
            extract_unit: ExtractUnitMode::TokenChunk,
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
            window_tokens: Some(window_tokens),
        };
        let result = resume_global_all(provider, &extractors, input, run_dir)
            .await
            .map_err(|e| e.to_string());
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::GlobalAllExtractDone(result));
    });
}

pub(crate) fn handle_global_all_extract_done(
    full: GcAllResult,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    follow_bottom: &mut bool,
) {
    let _ = ui_mode;
    lines.push(sys(full.summary_line()));
    *follow_bottom = true;
}
