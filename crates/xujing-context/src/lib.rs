//! 上下文组装：trait + Registry + Stub + SqlTemplate + AiAutoExtract stub。

mod ai_auto_extract;
mod assembler;
mod registry;
mod sql_template;
mod stub;

pub use ai_auto_extract::AiAutoExtractAssembler;
pub use assembler::{
    apply_token_budget, apply_token_budget_for, estimate_tokens, AssembleRequest, AssembledContext,
    ContextAssembler, ContextError,
};
pub use registry::AssemblerRegistry;
pub use sql_template::{premise_style_seed, style_seed_from_lore, SqlTemplateAssembler};
pub use stub::StubAssembler;
