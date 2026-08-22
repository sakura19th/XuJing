//! 可被 Goal Orchestrator / slash 共用的能力目录。

use std::collections::HashMap;

/// 能力标识（稳定字符串，便于配置与日志）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityId {
    ThreadSwitch,
    WorldbuildProgress,
    WorldbuildAudit,
    OutlineProgress,
    OutlineAudit,
    BodySetChapter,
    BodyAudit,
    DriveChapter,
    WritingProgress,
    MaintainScan,
    MaintainAudit,
    EditorAudit,
    ExtractRun,
    TurnNudge,
    GateWriteback,
}

impl CapabilityId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ThreadSwitch => "thread.switch",
            Self::WorldbuildProgress => "worldbuild.progress",
            Self::WorldbuildAudit => "worldbuild.audit",
            Self::OutlineProgress => "outline.progress",
            Self::OutlineAudit => "outline.audit",
            Self::BodySetChapter => "body.set_chapter",
            Self::BodyAudit => "body.audit",
            Self::DriveChapter => "drive.chapter",
            Self::WritingProgress => "writing.progress",
            Self::MaintainScan => "maintain.scan",
            Self::MaintainAudit => "maintain.audit",
            Self::EditorAudit => "editor.audit",
            Self::ExtractRun => "extract.run",
            Self::TurnNudge => "turn.nudge",
            Self::GateWriteback => "gate.writeback",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "thread.switch" => Some(Self::ThreadSwitch),
            "worldbuild.progress" => Some(Self::WorldbuildProgress),
            "worldbuild.audit" => Some(Self::WorldbuildAudit),
            "outline.progress" => Some(Self::OutlineProgress),
            "outline.audit" => Some(Self::OutlineAudit),
            "body.set_chapter" => Some(Self::BodySetChapter),
            "body.audit" => Some(Self::BodyAudit),
            "drive.chapter" => Some(Self::DriveChapter),
            "writing.progress" => Some(Self::WritingProgress),
            "maintain.scan" => Some(Self::MaintainScan),
            "maintain.audit" => Some(Self::MaintainAudit),
            "editor.audit" => Some(Self::EditorAudit),
            "extract.run" => Some(Self::ExtractRun),
            "turn.nudge" => Some(Self::TurnNudge),
            "gate.writeback" => Some(Self::GateWriteback),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityKind {
    Thread,
    Progress,
    Audit,
    Extract,
    Turn,
    Gate,
}

#[derive(Debug, Clone)]
pub struct CapabilityMeta {
    pub id: CapabilityId,
    pub kind: CapabilityKind,
    pub description: &'static str,
    /// 对应 slash / agent 入口（文档用）。
    pub entry_hint: &'static str,
}

/// 一期全量目录（人手 slash 与 Goal 编排共用同一套 ID）。
pub const CAPABILITY_CATALOG: &[CapabilityMeta] = &[
    CapabilityMeta {
        id: CapabilityId::ThreadSwitch,
        kind: CapabilityKind::Thread,
        description: "切换 agent 线程",
        entry_hint: "/agent",
    },
    CapabilityMeta {
        id: CapabilityId::WorldbuildProgress,
        kind: CapabilityKind::Progress,
        description: "建设定进度",
        entry_hint: "/worldbuild",
    },
    CapabilityMeta {
        id: CapabilityId::WorldbuildAudit,
        kind: CapabilityKind::Audit,
        description: "建设定审计",
        entry_hint: "/worldbuild audit",
    },
    CapabilityMeta {
        id: CapabilityId::OutlineProgress,
        kind: CapabilityKind::Progress,
        description: "大纲进度",
        entry_hint: "/outline",
    },
    CapabilityMeta {
        id: CapabilityId::OutlineAudit,
        kind: CapabilityKind::Audit,
        description: "大纲审计 O5",
        entry_hint: "/outline audit",
    },
    CapabilityMeta {
        id: CapabilityId::BodySetChapter,
        kind: CapabilityKind::Thread,
        description: "设置写作章号并切入 body（自由写/跳过细纲；非默认写章）",
        entry_hint: "/agent body 后指定章号",
    },
    CapabilityMeta {
        id: CapabilityId::BodyAudit,
        kind: CapabilityKind::Audit,
        description: "正文审计 B3",
        entry_hint: "/write audit",
    },
    CapabilityMeta {
        id: CapabilityId::DriveChapter,
        kind: CapabilityKind::Thread,
        description: "默认写章：细纲+技法→审细纲→db_query正文→审正文→采纳",
        entry_hint: "/write <章号>",
    },
    CapabilityMeta {
        id: CapabilityId::WritingProgress,
        kind: CapabilityKind::Progress,
        description: "写作进度",
        entry_hint: "/write status",
    },
    CapabilityMeta {
        id: CapabilityId::MaintainScan,
        kind: CapabilityKind::Progress,
        description: "库体检",
        entry_hint: "/maintain",
    },
    CapabilityMeta {
        id: CapabilityId::MaintainAudit,
        kind: CapabilityKind::Audit,
        description: "维护审计",
        entry_hint: "/maintain audit",
    },
    CapabilityMeta {
        id: CapabilityId::EditorAudit,
        kind: CapabilityKind::Audit,
        description: "编辑审定",
        entry_hint: "/editor audit",
    },
    CapabilityMeta {
        id: CapabilityId::ExtractRun,
        kind: CapabilityKind::Extract,
        description: "技法提取",
        entry_hint: "/extract run",
    },
    CapabilityMeta {
        id: CapabilityId::TurnNudge,
        kind: CapabilityKind::Turn,
        description: "注入阶段 nudge 并跑一轮",
        entry_hint: "Goal continue",
    },
    CapabilityMeta {
        id: CapabilityId::GateWriteback,
        kind: CapabilityKind::Gate,
        description: "写库确认门闩",
        entry_hint: "pending card",
    },
];

#[derive(Default)]
pub struct CapabilityRegistry {
    by_id: HashMap<&'static str, CapabilityMeta>,
}

impl CapabilityRegistry {
    pub fn with_catalog() -> Self {
        let mut r = Self::default();
        for m in CAPABILITY_CATALOG {
            r.by_id.insert(m.id.as_str(), m.clone());
        }
        r
    }

    pub fn get(&self, id: CapabilityId) -> Option<&CapabilityMeta> {
        self.by_id.get(id.as_str())
    }

    pub fn get_str(&self, id: &str) -> Option<&CapabilityMeta> {
        self.by_id.get(id)
    }

    pub fn list(&self) -> Vec<&CapabilityMeta> {
        CAPABILITY_CATALOG.iter().collect()
    }
}
