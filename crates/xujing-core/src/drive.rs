//! Drive Agent 会话运行时（细纲/正文草稿 · 阶段；采纳前不入库）。

use serde::{Deserialize, Serialize};

/// Drive 闭环阶段（编排层状态机）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DriveStage {
    #[default]
    Idle,
    /// 正在/刚完成生成细纲 → 细纲门闩
    GenBeats,
    ReviseBeats,
    AuditBeats,
    /// 等待用户输入修改意见（细纲）
    WaitingModifyBeats,
    /// 正在/刚完成生成正文 → 正文门闩
    GenProse,
    ReviseProse,
    AuditProse,
    WaitingModifyProse,
    /// 手动 /drive 重写已有正文章：等待确认
    WaitingRewriteConfirm,
    /// 采纳后要求模型输出拟写入
    Accepting,
    Done,
}

impl DriveStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::GenBeats => "gen_beats",
            Self::ReviseBeats => "revise_beats",
            Self::AuditBeats => "audit_beats",
            Self::WaitingModifyBeats => "waiting_modify_beats",
            Self::GenProse => "gen_prose",
            Self::ReviseProse => "revise_prose",
            Self::AuditProse => "audit_prose",
            Self::WaitingModifyProse => "waiting_modify_prose",
            Self::WaitingRewriteConfirm => "waiting_rewrite_confirm",
            Self::Accepting => "accepting",
            Self::Done => "done",
        }
    }

    pub fn awaits_beats_gate(self) -> bool {
        matches!(self, Self::GenBeats | Self::ReviseBeats | Self::AuditBeats)
    }

    pub fn awaits_prose_gate(self) -> bool {
        matches!(self, Self::GenProse | Self::ReviseProse | Self::AuditProse)
    }

    pub fn allows_writeback(self) -> bool {
        matches!(self, Self::Accepting)
    }

    /// 本阶段允许暴露给模型的工具名（与 agent tools 求交）。
    /// 正文 gen/revise：db_query + reference_read（查设定核对硬锁/参考文档，禁技法选型）；采纳：空列表。
    pub fn allowed_tools(self) -> &'static [&'static str] {
        match self {
            Self::Idle
            | Self::Done
            | Self::WaitingModifyBeats
            | Self::WaitingModifyProse
            | Self::WaitingRewriteConfirm => &[],
            Self::GenBeats => &[
                "global_crafts_list",
                "global_crafts_get",
                "craft_lookup",
                "db_query",
                "reference_read",
                "writing_progress",
            ],
            // 细纲改稿轮禁技法选型：只保留查库/参考文档核对
            Self::ReviseBeats => &["db_query", "reference_read"],
            Self::AuditBeats => &["drive_beats_audit", "db_query"],
            Self::GenProse | Self::ReviseProse => &["db_query", "reference_read"],
            Self::AuditProse => &["body_audit"],
            Self::Accepting => &[],
        }
    }

    /// 细纲阶段（可调全局技法）。
    pub fn is_beats_work(self) -> bool {
        matches!(
            self,
            Self::GenBeats | Self::ReviseBeats | Self::AuditBeats | Self::WaitingModifyBeats
        )
    }

    /// 正文阶段（禁止技法 tool）。
    pub fn is_prose_work(self) -> bool {
        matches!(
            self,
            Self::GenProse | Self::ReviseProse | Self::AuditProse | Self::WaitingModifyProse
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prose_gen_only_db_query_and_reference() {
        let t = DriveStage::GenProse.allowed_tools();
        assert_eq!(t, &["db_query", "reference_read"]);
        assert!(!t.iter().any(|n| n.contains("global_crafts")));
        let r = DriveStage::ReviseProse.allowed_tools();
        assert_eq!(r, &["db_query", "reference_read"]);
        assert!(!r.iter().any(|n| n.contains("global_crafts")));
    }

    #[test]
    fn beats_gen_allows_global_crafts() {
        let t = DriveStage::GenBeats.allowed_tools();
        assert!(t.contains(&"global_crafts_list"));
        assert!(t.contains(&"global_crafts_get"));
        assert!(t.contains(&"reference_read"));
        assert!(!t.contains(&"body_audit"));
        assert!(!t.contains(&"drive_beats_audit"));
    }

    #[test]
    fn audit_stages_only_audit_tools() {
        assert_eq!(
            DriveStage::AuditBeats.allowed_tools(),
            &["drive_beats_audit", "db_query"]
        );
        assert_eq!(DriveStage::AuditProse.allowed_tools(), &["body_audit"]);
    }

    #[test]
    fn revise_beats_no_global_crafts() {
        let t = DriveStage::ReviseBeats.allowed_tools();
        assert_eq!(t, &["db_query", "reference_read"]);
        assert!(!t.contains(&"global_crafts_list"));
        assert!(!t.contains(&"global_crafts_get"));
        assert!(!t.contains(&"craft_lookup"));
    }

    #[test]
    fn start_zeros_audit_fix_counters() {
        let rt = DriveRuntime::start(3, "写第三章");
        assert_eq!(rt.beats_audit_fix_count, 0);
        assert_eq!(rt.prose_audit_fix_count, 0);
        assert_eq!(rt.prose_precheck_fix_count, 0);
        assert!(rt.last_audit_yellow_hints.is_empty());
        assert_eq!(DRIVE_MAX_AUDIT_FIX_ROUNDS, 2);
        assert_eq!(DRIVE_MAX_PRECHECK_FIX_ROUNDS, 2);
    }
}

/// 会话级 Drive 草稿与阶段（写入 SessionMeta；/resume 可续）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DriveRuntime {
    #[serde(default)]
    pub stage: DriveStage,
    #[serde(default)]
    pub chapter_no: i64,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub beats_draft: String,
    #[serde(default)]
    pub prose_draft: String,
    /// 本章锁字/专名清单（从细纲 lock_terms 块抽取；正文/改稿 prompt 注入对照）。
    #[serde(default)]
    pub lock_terms: Vec<String>,
    #[serde(default)]
    pub last_audit: String,
    /// 细纲审计黄灯改向要点（压缩）；注入正文生成 prompt 一次后可清空。
    #[serde(default)]
    pub last_audit_yellow_hints: String,
    /// Goal 计划项 id（人手 /drive 时为空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_item_id: Option<String>,
    /// 细纲：审计红/黄后自动改稿次数（防死循环；上限见编排层）。
    #[serde(default)]
    pub beats_audit_fix_count: u32,
    /// 正文：审计红/黄后自动改稿次数。
    #[serde(default)]
    pub prose_audit_fix_count: u32,
    /// 正文：生成期程序化铁律预检改稿次数（独立于审计改稿轮，不挤占）。
    #[serde(default)]
    pub prose_precheck_fix_count: u32,
}

/// Drive 审计后自动改稿上限（每域；达上限后开门闩）。
pub const DRIVE_MAX_AUDIT_FIX_ROUNDS: u32 = 2;
/// 正文生成期程序化铁律预检改稿上限。
pub const DRIVE_MAX_PRECHECK_FIX_ROUNDS: u32 = 2;

impl DriveRuntime {
    pub fn is_active(&self) -> bool {
        !matches!(self.stage, DriveStage::Idle | DriveStage::Done) || self.chapter_no > 0
    }

    pub fn start(chapter_no: i64, brief: impl Into<String>) -> Self {
        Self {
            stage: DriveStage::GenBeats,
            chapter_no,
            brief: brief.into(),
            beats_draft: String::new(),
            prose_draft: String::new(),
            lock_terms: Vec::new(),
            last_audit: String::new(),
            last_audit_yellow_hints: String::new(),
            goal_item_id: None,
            beats_audit_fix_count: 0,
            prose_audit_fix_count: 0,
            prose_precheck_fix_count: 0,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
