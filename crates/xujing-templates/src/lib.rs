//! minijinja 模板加载与渲染；支持 custom/ 同名覆盖。

mod body_nudge;
mod deai;
mod engine;
mod error;
mod reference_docs;
mod selection_revise;
mod style_ref;

pub use body_nudge::{
    is_body_commit_confirm, render_body_revise_nudge, should_inject_body_revise_nudge,
};
pub use deai::{
    banned_words_seed_text, load_deai_rules, render_deai_block, render_deai_generation_block,
    render_deai_iron_nudge, render_iron_scan_block, scan_iron_violations, DeaiRules,
    IronScanReport, IronViolation,
};
pub use engine::TemplateEngine;
pub use error::TemplateError;
pub use reference_docs::{
    list_reference_docs, load_reference_doc, render_reference_block, ReferenceDocEntry,
    REFERENCE_DIRNAME, REFERENCE_MAX_CHARS,
};
pub use selection_revise::render_selection_revise;
pub use style_ref::{
    default_cn_web_novel_style, genre_from_text, is_comedy_tone, load_style_reference,
    render_style_guidance_block,
    save_style_reference, style_reference_excerpt, style_reference_for_extract,
    style_seed_for_genre, style_seed_from_premise, StyleReferenceLoad,
    STYLE_REFERENCE_EXCERPT_CHARS, STYLE_REFERENCE_FILENAME, STYLE_REFERENCE_MAX_CHARS,
    STYLE_SEEDS_DIR,
};
