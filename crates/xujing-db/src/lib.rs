//! 虚静数据层：迁移 + 仓库接口。

pub mod body_checklist;
pub mod body_repo;
pub mod body_write_block;
pub mod character_card;
pub mod character_repo;
pub mod character_write_block;
pub mod checklist;
pub mod editor_repo;
pub mod editor_write_block;
pub mod global_crafts;
pub mod maintain_repo;
pub mod maintain_scan;
pub mod maintain_write_block;
pub mod migrate;
pub mod open;
pub mod outline_checklist;
pub mod outline_repo;
pub mod outline_write_block;
pub mod polish_write_block;
pub mod repo;
pub mod reverse_merge;
pub mod schema_card;
pub mod shuangdian_repo;
pub mod shuangdian_write_block;
pub mod web_edit;
pub mod worldbuild_write_block;
pub mod write_block_common;

pub use body_checklist::{
    default_body_checklist, evaluate_body_checklist, load_body_checklist,
    reevaluate_body_and_persist, BodyChecklist, BodyChecklistDimension, BodyChecklistProgress,
    BodySatisfyRule,
};
pub use body_repo::{
    display_chapter_heading, normalize_chapter_title, ChapterRevision, ChapterRevisionMeta,
    ChapterRow, FactionStateRow, ItemRow, ItemWithState, RelationshipRow, WritingState,
};
pub use body_write_block::parse_body_write_block;
pub use polish_write_block::parse_polish_write_block;
pub use editor_write_block::parse_editor_write_block;
pub use maintain_scan::{
    format_maintain_scan_report, MaintainScanIssue, MaintainScanReport, DEFAULT_SHORT_LORE_CHARS,
};
pub use maintain_write_block::{maintain_changes_need_snapshot, parse_maintain_write_block};
pub use checklist::{
    default_checklist, evaluate_checklist, load_checklist, reevaluate_and_persist,
    ChecklistDimension, ChecklistProgress, SatisfyRule, WorldbuildChecklist,
};
pub use global_crafts::{
    craft_tone_from_text, global_crafts_db_path, is_known_global_craft_domain,
    known_global_craft_domains_csv, normalize_craft_tone, normalize_effect_slug,
    normalize_source_key, open_global_crafts_db, open_global_crafts_db_at,
    open_global_crafts_db_readonly, score_craft_tone_fit, CraftToneFit, GcEffectInput,
    GcEffectListItem, GcEffectPatch, GcEffectRow, GcEffectWithVariants, GcMergePatch, GcMergeStats,
    GcParagraphInput, GcVariantInput, GcVariantPatch, GcVariantRow, GlobalCommitStats,
    GlobalCraftsExport, GlobalCraftsRepo, PendingGlobalEffectsUpdate, DOMAIN_CHARACTER_CASE,
    DOMAIN_CHAPTER_OUTLINE, DOMAIN_FORESHADOWING, DOMAIN_PARAGRAPH_EFFECT, DOMAIN_PLOT_LOOP,
    DOMAIN_SHUANGDIAN, DOMAIN_VOLUME_OUTLINE, DOMAIN_WORLDVIEW, DOMAIN_WRITING_STYLE, EXPORT_FORMAT,
    GLOBAL_CATALOG_FULL_LIMIT, GLOBAL_CRAFTS_DB_NAME, KNOWN_GLOBAL_CRAFT_DOMAINS,
};
pub use migrate::migrate;
pub use open::open_db;
pub use outline_checklist::{
    default_outline_checklist, evaluate_outline_checklist, load_outline_checklist,
    reevaluate_outline_and_persist, OutlineChecklist, OutlineChecklistDimension,
    OutlineChecklistProgress, OutlineSatisfyRule,
};
pub use outline_repo::{
    OutlineBeat, OutlineChapter, OutlineDoc, OutlineMaster, OutlineRef, OutlineState,
    OutlineVolume,
};
pub use outline_write_block::parse_outline_write_block;
pub use character_card::{
    character_body_substantial, normalize_character_payload, CARD_TEXT_COLUMNS,
};
pub use character_write_block::parse_character_write_block;
pub use shuangdian_write_block::parse_shuangdian_write_block;
pub use schema_card::{
    agent_writable_entities, schema_card_for_agent, schema_query_text, CHARACTER_FIELD_ALIASES,
};
pub use repo::{
    agent_owns_craft, append_craft_sample, craft_body_for_agent, craft_brief,
    craft_full_for_audit, profile_json_substantial, Character,
    CharacterWithState, CraftBundleRow, CraftRow, CraftSnippet, CraftsBundle, EventRow, LoreEntry,
    OutputRow, Project, ProjectRepo, Scene, UsageRow, UsageSummary, WorldbuildState, CRAFT_TABLES,
};
pub use reverse_merge::{ReverseMergeStats, ReversePayloadRow};
pub use web_edit::{
    delete_row, editable_columns, get_row_as_json, insert_row, is_editable_table, list_user_tables,
    query_table_page, table_columns, table_exists, table_row_key_column, update_row, TablePage,
    EDITABLE_TABLES,
};
pub use worldbuild_write_block::parse_worldbuild_write_block;
pub use write_block_common::{
    extract_all_write_blocks, has_complete_write_block, has_incomplete_write_block,
    split_key_value,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("migrate: {0}")]
    Migrate(String),
    #[error("{0}")]
    Message(String),
}
