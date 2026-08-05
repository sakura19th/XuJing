//! 项目配置：再导出 `xujing_core::config`，保持 CLI 既有 `crate::config` 路径。

pub use xujing_core::{
    ensure_default_llm_config, ensure_global_dir, global_dir, load_config, load_llm_config,
    write_default_config, AppConfig, LlmProfile, LlmSection,
};
