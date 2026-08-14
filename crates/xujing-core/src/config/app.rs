//! app
use super::*;


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub project: ProjectSection,
    #[serde(default)]
    pub security: SecuritySection,
    #[serde(default)]
    pub context: ContextSection,
    #[serde(default)]
    pub agent: AgentSection,
    #[serde(default)]
    pub writing: WritingSection,
    #[serde(default)]
    pub extractor: ExtractorSection,
    #[serde(default)]
    pub usage: UsageSection,
    #[serde(default)]
    pub goal: GoalSection,
}

/// 旧项目 `xujing.toml` 可能仍含 `[llm]`，仅用于一次性迁移。
#[derive(Debug, Clone, Deserialize)]
pub(super) struct LegacyProjectToml {
    #[serde(default)]
    pub(super) llm: Option<LlmSection>,
}

/// `~/.xujing/llm.toml` 文件包装（`[llm]` + `[llm.profiles.*]`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct LlmConfigFile {
    pub(super) llm: LlmSection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSection {
    #[serde(default = "default_usage_enabled")]
    pub enabled: bool,
}

pub(super) fn default_usage_enabled() -> bool {
    true
}

impl Default for UsageSection {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSection {
    pub name: String,
}

/// 当前 llm.toml schema；缺或更低时启动补齐。
pub const CURRENT_LLM_SCHEMA: u32 = 3;

/// 缺文件时写出的带注释默认模板。
pub const DEFAULT_LLM_TOML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/llm_default.toml"));

/// `[llm.routing]` 用途键（Agent / Audit / Extract）。
pub fn default_routing_keys() -> &'static [&'static str] {
    &[
        "main",
        "worldbuild",
        "outline",
        "body",
        "maintain",
        "character",
        "shuangdian",
        "editor",
        "polish",
        "drive",
        "drive_prose",
        "body_audit",
        "drive_beats_audit",
        "drive_shot_audit",
        "outline_audit",
        "worldbuild_audit",
        "maintain_audit",
        "editor_audit",
        "extract_chunk",
        "extract_merge",
        "extract_audit",
        "extract_revise",
        "goal",
        "model_compare_audit",
    ]
}
