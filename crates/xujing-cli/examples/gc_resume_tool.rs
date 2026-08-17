//! 临时工具：断点续跑 `/gc run sd`（复用已完成的 pool 重跑全书合并并入库）。
//! 用法：cargo run --release -p xujing-cli --example gc_resume_tool -- <project_root> <run_dir>

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use xujing_craft::{EvolutionInput, ExtractUnitMode, ShuangdianGcExtractor, StageLlm};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: gc_resume_tool <project_root> <run_dir>");
        std::process::exit(2);
    }
    let project_root = PathBuf::from(&args[1]);
    let run_dir = PathBuf::from(&args[2]);
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(run(project_root, run_dir))
}

async fn run(project_root: PathBuf, run_dir: PathBuf) -> anyhow::Result<()> {
    let cfg = xujing_core::load_config(&project_root)?;
    let llm = xujing_core::load_llm_config(&project_root)?;
    let chunk_profile = llm.resolve_profile("extract_chunk")?.clone();
    let merge_profile = llm.resolve_profile("extract_merge")?.clone();
    let (_, provider) = xujing_llm::build_llm_provider(&chunk_profile, &llm.http_proxy)?;

    let chunk_llm = StageLlm {
        model: chunk_profile.model.clone(),
        temperature: chunk_profile.temperature,
        extra_body: chunk_profile.extra_body_json(),
    };
    let merge_llm = StageLlm {
        model: merge_profile.model.clone(),
        temperature: merge_profile.temperature,
        extra_body: merge_profile.extra_body_json(),
    };

    let (prog_tx, mut prog_rx) =
        tokio::sync::mpsc::unbounded_channel::<xujing_craft::ExtractProgress>();
    let cancel = Arc::new(AtomicBool::new(false));
    let _fwd = tokio::spawn(async move {
        while let Some(p) = prog_rx.recv().await {
            match &p {
                xujing_craft::ExtractProgress::Stage { label } => eprintln!("[stage] {label}"),
                xujing_craft::ExtractProgress::Analyzing { index, total } => {
                    eprintln!("[analyze] {index}/{total}")
                }
                xujing_craft::ExtractProgress::Merging => eprintln!("[merge]"),
                other => eprintln!("[progress] {other:?}"),
            }
        }
    });

    let input = EvolutionInput {
        path: None,
        project_id: "gc-resume-tool".into(),
        craft_types: vec![],
        text_excerpt: None,
        model: chunk_llm.model.clone(),
        temperature: chunk_llm.temperature,
        extra_body: chunk_llm.extra_body.clone(),
        merge_llm: Some(merge_llm),
        audit_llm: None,
        revise_llm: None,
        chunk_tokens: Some(cfg.extractor.clamped_chunk_tokens()),
        window_tokens: Some(cfg.extractor.clamped_window_tokens()),
        overlap_tokens: None,
        prefer_chapter_boundary: Some(cfg.extractor.prefer_chapter_boundary),
        project_root: Some(project_root.to_string_lossy().into_owned()),
        cancel: Some(cancel),
        progress: Some(prog_tx),
        extract_unit: ExtractUnitMode::Chapter,
        max_chunks: None,
        max_chapters: None,
        brief: None,
        existing_global_effects_summary: None,
        focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
    };

    let extractor = ShuangdianGcExtractor::new(provider);
    let result = extractor.resume_run(input, run_dir).await?;
    eprintln!("[done] paragraphs_analyzed={}", result.paragraphs_analyzed);
    eprintln!("[done] chapters_analyzed={}", result.chapters_analyzed);
    eprintln!("[done] auto_commit={:?}", result.auto_commit);
    println!("OK");
    Ok(())
}
