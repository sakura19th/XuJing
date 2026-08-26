//! 叙事技法进化：trait + Registry + WritingStyle / Outline extractors。

mod checkpoint;
mod chapter_outline;
mod character_case;
mod chunk;
mod custom;
mod extractor_path;
mod failed_units;
mod gc_all;
mod gc_meta;
mod global_merge;
mod outline;
mod paragraph_effect;
mod registry;
mod reverse;
mod shuangdian_case;
mod strategy;
mod foreshadowing;
mod plot_loop;
mod volume_outline;
mod worldview;
mod writing_style;
mod writing_style_case;

pub use checkpoint::{
    infer_stage, invalidate_from, latest_incomplete_run, latest_incomplete_run_where,
    list_extractor_runs, load_checkpoint, load_sample_chapter, mark_stage, resolve_run_dir,
    runs_root, write_checkpoint, write_sample_chapter, ExtractCheckpoint, ExtractRunInfo,
    ExtractStage,
};
pub use chunk::{
    analysis_windows, build_gc_analysis_units, chunk_text, chunk_text_with_chapter_limit,
    derive_window_chars, estimate_tokens, is_numbered_chapter_title, pack_chapters, soft_windows,
    split_into_chapters, split_paragraphs, take_numbered_chapters, take_numbered_chapters_slice,
    ChapterSpan, ChunkOptions, ExtractSlice, ParagraphSpan, TextChunk,
};
pub use custom::{custom_title, design_extract_schema, schema_summary_line, CustomCraftExtractor};
pub use extractor_path::resolve_extractor_file;
pub use failed_units::{
    clear_failed_units_file, failed_units_filename, has_failed_units, has_failed_units_for_kind,
    load_failed_unit_labels, load_failed_unit_nos, parse_failed_unit_label, should_process_unit,
    unit_nos_from_labels, write_failed_unit_labels,
};
pub use chapter_outline::ChapterOutlineExtractor;
pub use character_case::{character_case_effect_from_pool, CharacterCaseExtractor};
pub use gc_meta::{load_gc_run_meta, GcRunMeta};
pub use global_merge::{
    default_templates_engine, propose_effects_merge, EffectsMergeCluster, EffectsMergeProposal,
};
pub use outline::{
    missing_required_keys, outline_pollution_hits, profile_to_craft_row, required_profile_keys,
    resolve_extract_kind_from_run, OutlineCraftExtractor,
};
pub use paragraph_effect::{
    global_effects_auto_commit_summary, global_effects_confirm_summary,
    has_fallback_degraded, load_paragraph_effect_pending, ParagraphEffectExtractResult,
    ParagraphEffectExtractor, PeAutoCommitTotals,
};
pub use registry::EvolutionRegistry;
/// 世界逆向提取器（切段 + 每段 merge）。
pub use reverse::{
    ReverseChunkMergeReport, ReverseRunResult, ReverseWorldMerger, WorldReverseExtractor,
};
pub use shuangdian_case::ShuangdianGcExtractor;
pub use strategy::{
    emit_progress, stream_collect, stream_collect_messages, CraftTypeDef, EvolutionError,
    EvolutionInput, EvolutionStrategy, ExtractProgress, ExtractUnitMode, NoopEvolution, StageLlm,
};
pub use foreshadowing::ForeshadowingExtractor;
pub use plot_loop::PlotLoopExtractor;
pub use gc_all::{
    all_checkpoint_is_complete, load_all_checkpoint, resume_global_all, run_global_all,
    CharacterRoster, GcAllCheckpoint, GcAllDomainResult, GcAllDomainStatus, GcAllExtractors,
    GcAllOpts, GcAllResult, GC_ALL_DOMAIN_ORDER,
};
pub use volume_outline::VolumeOutlineExtractor;
pub use worldview::{worldview_effect_from_pool, WorldviewExtractor};
pub use writing_style::{
    audit_report_summary, audit_report_summary_for, default_craft_types, list_extractor_novels,
    load_craft_types, load_ui_pending, normalize_extract_source, parse_crafts_json,
    parse_style_profile, profile_to_candidates, profile_to_writing_style_row, read_novel_file,
    try_restore_extract_ui, write_ui_pending, ExtractResumeResult, ExtractUiPending,
    StyleAuditReport, WritingStyleExtractResult, WritingStyleExtractor, MAX_AUDIT_REVISE_ROUNDS,
    MAX_IMPORT_BYTES,
};
pub use writing_style_case::WritingStyleGcExtractor;
