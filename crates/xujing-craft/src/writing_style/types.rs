//! types
use super::*;


/// .txt / .md 最大字节。
pub const MAX_IMPORT_BYTES: u64 = 32 * 1024 * 1024;
/// 审计修订最大轮数（用户侧；单次 run_full 只做首轮审计，修订由 TUI 再调）。
pub const MAX_AUDIT_REVISE_ROUNDS: u32 = 2;

pub struct WritingStyleExtractor {
    pub(super) provider: Arc<dyn LlmProvider>,
    pub(super) templates: Option<TemplateEngine>,
}

impl WritingStyleExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>) -> Self {
        let templates = default_templates_dir()
            .and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            provider,
            templates,
        }
    }

    pub fn with_templates(provider: Arc<dyn LlmProvider>, templates: TemplateEngine) -> Self {
        Self {
            provider,
            templates: Some(templates),
        }
    }
}

/// 章级文风审计报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyleAuditReport {
    pub chapter_title: String,
    pub overall: f64,
    pub suggest_pass: bool,
    pub scores: Value,
    pub hard_fails: Vec<String>,
    pub strengths: Vec<String>,
    pub fix_actions: Vec<String>,
    pub comment: String,
    pub generated_preview: String,
    pub outline_summary: String,
}

/// 审计/确认 UI 恢复载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractUiPending {
    pub profile: Value,
    pub audit: StyleAuditReport,
    pub pending: PendingCraftUpdate,
    #[serde(default)]
    pub round: u32,
    pub sample_title: String,
    pub sample_text: String,
}

/// `/extract resume` 结果。
#[derive(Debug, Clone)]
pub enum ExtractResumeResult {
    RestoreAudit {
        ui: ExtractUiPending,
        run_dir: PathBuf,
    },
    RestoreConfirm {
        pending: PendingCraftUpdate,
        run_dir: PathBuf,
    },
    AlreadyDone {
        run_dir: PathBuf,
    },
    Ran(WritingStyleExtractResult),
}

/// 完整提取结果（含档案与审计）。
#[derive(Debug, Clone)]
pub struct WritingStyleExtractResult {
    pub pending: PendingCraftUpdate,
    pub profile: Value,
    pub audit: StyleAuditReport,
    pub run_dir: Option<PathBuf>,
    /// 供修订重跑审计时复用的抽中章节原文。
    pub sample_chapter_title: String,
    pub sample_chapter_text: String,
}
