//! Drive Agent 会话运行时（细纲/正文草稿 · 阶段；采纳前不入库）。

use serde::{Deserialize, Serialize};

/// Drive 闭环阶段（编排层状态机）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DriveStage {
    #[default]
    Idle,
    /// 写章前效果澄清（讨论/出【效果】草案；确认前不出细纲）
    Clarify,
    /// 等待用户补充效果说明或口头确认
    WaitingClarify,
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
            Self::Clarify => "clarify",
            Self::WaitingClarify => "waiting_clarify",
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

    /// 效果澄清讨论轮（刚完成一轮 Clarify 生成）。
    pub fn awaits_clarify_gate(self) -> bool {
        matches!(self, Self::Clarify)
    }

    pub fn allows_writeback(self) -> bool {
        matches!(self, Self::Accepting)
    }

    /// 本阶段允许暴露给模型的工具名（与 agent tools 求交）。
    /// 正文 gen/revise：db_query + reference_read（查设定核对硬锁/参考文档，禁技法选型）；采纳：空列表。
    /// 拍循环中的 AuditProse 请用 [`DriveRuntime::allowed_tools`]（会换成 `drive_shot_audit`）。
    pub fn allowed_tools(self) -> &'static [&'static str] {
        match self {
            Self::Idle
            | Self::Done
            | Self::WaitingClarify
            | Self::WaitingModifyBeats
            | Self::WaitingModifyProse
            | Self::WaitingRewriteConfirm => &[],
            // 效果澄清：可查章纲/设定，禁技法选型与审计
            Self::Clarify => &["db_query", "reference_read", "writing_progress"],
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

    /// 效果澄清阶段（禁技法与细纲/正文产出）。
    pub fn is_clarify_work(self) -> bool {
        matches!(self, Self::Clarify | Self::WaitingClarify)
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
    /// 效果澄清草案（【效果】…【效果结束】；确认后写入 brief；旧会话缺字段为空）。
    #[serde(default)]
    pub effect_draft: String,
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
    /// 正文：章级 stitch 审计红/黄后自动改稿次数。
    #[serde(default)]
    pub prose_audit_fix_count: u32,
    /// 正文：生成期程序化铁律预检改稿次数（章级路径遗留；拍循环用 shot_precheck_fix_count）。
    #[serde(default)]
    pub prose_precheck_fix_count: u32,
    /// 当前拍序号（1-based）；0 = 未在拍循环或已拼接完章。
    #[serde(default)]
    pub shot_index: u32,
    /// 本章拍总数（来自细纲编号 beats）。
    #[serde(default)]
    pub shot_total: u32,
    /// 已完成各拍正文（纯段落，不含【正文】标记）。
    #[serde(default)]
    pub shot_bodies: Vec<String>,
    /// 各拍镜级审计报告摘要（注入章级 stitch 审计）。
    #[serde(default)]
    pub shot_audits: Vec<String>,
    /// 当前拍：镜级审计改稿次数（每拍清零）。
    #[serde(default)]
    pub shot_audit_fix_count: u32,
    /// 当前拍：镜级审计报告缺失后的重试次数（每拍清零）。
    #[serde(default)]
    pub shot_audit_retry_count: u32,
    /// 当前拍：程序化铁律预检改稿次数（每拍清零）。
    #[serde(default)]
    pub shot_precheck_fix_count: u32,
}

/// Drive 审计后自动改稿上限（每域；达上限后开门闩）。
pub const DRIVE_MAX_AUDIT_FIX_ROUNDS: u32 = 2;
/// 正文生成期程序化铁律预检改稿上限。
pub const DRIVE_MAX_PRECHECK_FIX_ROUNDS: u32 = 2;

impl DriveRuntime {
    pub fn is_active(&self) -> bool {
        !matches!(self.stage, DriveStage::Idle | DriveStage::Done) || self.chapter_no > 0
    }

    /// 是否处于按拍循环（尚未拼接成章）。
    pub fn in_shot_loop(&self) -> bool {
        self.shot_index > 0
    }

    /// 运行时工具白名单：拍循环中的 AuditProse 用 `drive_shot_audit`，拼接后用 `body_audit`。
    pub fn allowed_tools(&self) -> &'static [&'static str] {
        if self.in_shot_loop() && matches!(self.stage, DriveStage::AuditProse) {
            return &["drive_shot_audit"];
        }
        self.stage.allowed_tools()
    }

    /// 进入第 `index` 拍（1-based）：清零本拍改稿计数，必要时扩展 shot_bodies。
    pub fn begin_shot(&mut self, index: u32, total: u32) {
        self.shot_index = index;
        self.shot_total = total;
        self.shot_audit_fix_count = 0;
        self.shot_audit_retry_count = 0;
        self.shot_precheck_fix_count = 0;
        self.last_audit.clear();
        while self.shot_bodies.len() < index as usize {
            self.shot_bodies.push(String::new());
        }
        while self.shot_audits.len() < index as usize {
            self.shot_audits.push(String::new());
        }
    }

    /// 拍循环结束：清零 shot_index，保留 shot_bodies/audits 供 stitch 审计摘要。
    pub fn finish_shot_loop(&mut self) {
        self.shot_index = 0;
        self.shot_audit_fix_count = 0;
        self.shot_audit_retry_count = 0;
        self.shot_precheck_fix_count = 0;
    }

    pub fn start(chapter_no: i64, brief: impl Into<String>) -> Self {
        Self {
            stage: DriveStage::Clarify,
            chapter_no,
            brief: brief.into(),
            effect_draft: String::new(),
            beats_draft: String::new(),
            prose_draft: String::new(),
            lock_terms: Vec::new(),
            last_audit: String::new(),
            last_audit_yellow_hints: String::new(),
            goal_item_id: None,
            beats_audit_fix_count: 0,
            prose_audit_fix_count: 0,
            prose_precheck_fix_count: 0,
            shot_index: 0,
            shot_total: 0,
            shot_bodies: Vec::new(),
            shot_audits: Vec::new(),
            shot_audit_fix_count: 0,
            shot_audit_retry_count: 0,
            shot_precheck_fix_count: 0,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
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
        assert_eq!(rt.stage, DriveStage::Clarify);
        assert!(rt.effect_draft.is_empty());
        assert_eq!(rt.beats_audit_fix_count, 0);
        assert_eq!(rt.prose_audit_fix_count, 0);
        assert_eq!(rt.prose_precheck_fix_count, 0);
        assert_eq!(rt.shot_index, 0);
        assert!(rt.shot_bodies.is_empty());
        assert!(rt.last_audit_yellow_hints.is_empty());
        assert_eq!(DRIVE_MAX_AUDIT_FIX_ROUNDS, 2);
        assert_eq!(DRIVE_MAX_PRECHECK_FIX_ROUNDS, 2);
    }

    #[test]
    fn clarify_tools_no_crafts_or_audit() {
        let t = DriveStage::Clarify.allowed_tools();
        assert!(t.contains(&"db_query"));
        assert!(t.contains(&"reference_read"));
        assert!(t.contains(&"writing_progress"));
        assert!(!t.iter().any(|n| n.contains("global_crafts")));
        assert!(!t.contains(&"craft_lookup"));
        assert!(!t.contains(&"drive_beats_audit"));
        assert!(!t.contains(&"body_audit"));
        assert!(DriveStage::WaitingClarify.allowed_tools().is_empty());
    }

    #[test]
    fn runtime_allowed_tools_shot_vs_stitch() {
        let mut rt = DriveRuntime::start(1, "t");
        rt.stage = DriveStage::AuditProse;
        assert_eq!(rt.allowed_tools(), &["body_audit"]);
        rt.begin_shot(1, 3);
        assert_eq!(rt.allowed_tools(), &["drive_shot_audit"]);
        rt.finish_shot_loop();
        assert_eq!(rt.allowed_tools(), &["body_audit"]);
        assert_eq!(rt.shot_index, 0);
    }
}
