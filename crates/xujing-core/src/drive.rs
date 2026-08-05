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
    #[serde(default)]
    pub last_audit: String,
    /// Goal 计划项 id（人手 /drive 时为空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_item_id: Option<String>,
}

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
            last_audit: String::new(),
            goal_item_id: None,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
