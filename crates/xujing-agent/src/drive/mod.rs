//! Drive Agent：提示词组装、草稿抽取、门闩文案。

mod parse;
mod render;

pub use parse::{
    extract_beats_draft, extract_effect_draft, extract_lock_terms, extract_prose_draft,
    parse_drive_beat_summaries, parse_drive_ending_hook, parse_drive_title, split_prose_draft,
    validate_beats_draft,
};
pub use render::{
    condense_audit_report_for_revise, render_drive_accept, render_drive_beats_audit_revise,
    render_drive_beats_gen, render_drive_beats_revise, render_drive_clarify,
    render_drive_clarify_continue, render_drive_prose_audit_revise, render_drive_prose_gen,
    render_drive_prose_precheck_revise, render_drive_prose_revise, render_lock_terms_block,
};
