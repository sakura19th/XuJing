//! step
use super::*;


#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanStep {
    Stop,
    Halt {
        reason: String,
    },
    /// 调用 Goal 主模型制定 checklist。
    RunGoalPlan,
    /// 全部打勾后主模型验收。
    RunGoalVerify,
    /// 确定性打勾（仅瞬时项如 gate.writeback，或 LLM 裁判通过后由 TUI 发出）。
    MarkItemDone {
        id: String,
        evidence: String,
    },
    /// 动作已发生：交 Goal LLM 对照项标题判断是否打勾。
    JudgeItem {
        id: String,
    },
    SwitchAndNudge {
        thread: String,
        domain: NudgeDomain,
        item_id: String,
        /// 审计红灯后的自动修补轮（注入审计摘录，要求拟写入）。
        audit_fix: bool,
        /// 本项审计严格度：`strict` | `minimal`。
        mode: String,
    },
    ForceAudit {
        tool_name: String,
        thread: String,
        item_id: String,
        chapter_no: Option<i64>,
        /// 本项审计严格度：`strict` | `minimal`。
        mode: String,
    },
    SetChapterAndNudge {
        chapter_no: i64,
        item_id: String,
        /// 正文审计红灯后的自动修补轮。
        audit_fix: bool,
        /// 本项审计严格度：`strict` | `minimal`。
        mode: String,
    },
    /// Drive 闭环写章（细纲门闩→正文→采纳）；不得复用 body Goal 写项捷径。
    SetChapterAndDriveNudge {
        chapter_no: i64,
        item_id: String,
    },
    RunExtract {
        kind: String,
        source: String,
        item_id: String,
        max_chapters: Option<usize>,
        brief: Option<String>,
    },
    RunReverse {
        kind: String,
        source: String,
        item_id: String,
        max_chapters: Option<usize>,
        brief: Option<String>,
    },
    MarkCraftsReady,
}
