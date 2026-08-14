//! 会话 Goal：长跑目标状态 + 写库门闩 + 仿写意图解析。
//!
//! 借鉴 Codex `/goal`：一条持久 objective、状态机、空闲续轮由上层 Orchestrator 驱动。

use serde::{Deserialize, Serialize};

use crate::{
    decide_writeback, ApprovalPolicy, DbSandbox, WriteOpKind, WritebackDecision,
};

/// Goal 生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    #[default]
    Active,
    Paused,
    Blocked,
    Complete,
}

impl GoalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Complete => "complete",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Complete | Self::Blocked)
    }

    pub fn allows_continue(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Goal 活跃时的写库确认档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GoalConfirm {
    /// 每层写库都弹卡片。
    Assist,
    /// 域内可 Auto；跨域/冻结/红灯仍确认。
    Batch,
    /// 无人值守：门闩由编排层 LLM 代确认（`/goal-auto`），不再静默 SchemaSafe Auto。
    #[default]
    Unattended,
}

impl GoalConfirm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assist => "assist",
            Self::Batch => "batch",
            Self::Unattended => "unattended",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "assist" => Some(Self::Assist),
            "batch" => Some(Self::Batch),
            "unattended" => Some(Self::Unattended),
            _ => None,
        }
    }
}

/// Goal 编排阶段（计划 → 执行打勾 → 主模型验收）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GoalPhase {
    /// 等待 / 正在制定 checklist。
    #[default]
    Planning,
    /// 按项执行。
    Executing,
    /// 全勾后等待主模型验收。
    Verifying,
    /// 主模型已判定完成（与 GoalStatus::Complete 对齐）。
    Complete,
    /// 阻塞（与 GoalStatus::Blocked 对齐）。
    Blocked,
}

impl GoalPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Executing => "executing",
            Self::Verifying => "verifying",
            Self::Complete => "complete",
            Self::Blocked => "blocked",
        }
    }
}

/// 计划项勾选状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GoalItemStatus {
    #[default]
    Pending,
    Done,
    Skipped,
    Failed,
}

impl GoalItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }

    pub fn is_open(self) -> bool {
        matches!(self, Self::Pending)
    }
}

/// Goal checklist 一项（由主模型制定；动作发生后 LLM 裁判打勾）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalPlanItem {
    pub id: String,
    pub title: String,
    /// 须能映射到 Capability 目录（如 `body.set_chapter`）。
    pub capability: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_no: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_source: Option<String>,
    /// 只分析前 N 个编号章（跳过「开篇」）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chapters: Option<usize>,
    /// 自定义提取意图（custom kind）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    #[serde(default)]
    pub status: GoalItemStatus,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub evidence: String,
    /// LLM 项完成裁判「未完成且 retry」次数；达上限则 Halt。
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub judge_rounds: u32,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

/// 会话级持久 Goal（存于 SessionMeta）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadGoal {
    pub objective: String,
    #[serde(default)]
    pub status: GoalStatus,
    /// 编排阶段。
    #[serde(default)]
    pub phase: GoalPhase,
    /// 计划版本（重计划时递增）。
    #[serde(default)]
    pub plan_version: u32,
    /// 主模型验收轮次。
    #[serde(default)]
    pub verify_rounds: u32,
    /// 当前 checklist。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<GoalPlanItem>,
    /// 上次验收缺口（重计划上下文）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_gap: String,
    /// 正文目标章号上限（含）；`0`=不写正文；`<0`=跟计划（未写明章数，由 checklist 决定）。
    #[serde(default)]
    pub body_chapter_limit: i64,
    /// 启动时写作指针章号（用于「连续 N 章」相对上限）。
    #[serde(default)]
    pub body_start_chapter: i64,
    /// 粗估已用 tokens（可选记账）。
    #[serde(default)]
    pub tokens_used: i64,
    /// 最近阻塞原因（Blocked 时）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub block_reason: String,
    /// 参考小说路径（相对项目根或 extractor/）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_source: Option<String>,
    /// 待跑 extract kind 名队列。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extract_queue: Vec<String>,
    /// 已完成的 extract kind。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extract_completed: Vec<String>,
    /// 技法门闩已通过（仿写模式）。
    #[serde(default)]
    pub crafts_ready: bool,
    /// 是否需要跑 reverse（有 reverse_queue 或遗留 want_reverse）。
    #[serde(default)]
    pub want_reverse: bool,
    /// 待跑 reverse kind 队列（与 run 同序）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reverse_queue: Vec<String>,
    /// 已完成的 reverse kind。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reverse_completed: Vec<String>,
    /// 逆向队列已全部完成。
    #[serde(default)]
    pub reverse_done: bool,
    /// 逆向成功后跳过生成式大纲。
    #[serde(default)]
    pub skip_generative_outline: bool,
    /// 仅提取技法/逆向，不开写。
    #[serde(default)]
    pub extract_only: bool,
    /// 仿写模式（要求技法齐再开写）。
    #[serde(default)]
    pub imitate_mode: bool,
    /// 本次 Goal 写库/门闩确认档（`/goal`=Assist，`/goal-auto`=Unattended / LLM 代确认）。
    /// 旧会话缺字段时默认 Unattended，与历史无人值守行为兼容。
    #[serde(default)]
    pub confirm: GoalConfirm,
    /// 审计严格度：`"strict"`=零通融着重审计（写大纲/修订），`"minimal"`=只查致命项够用即放行（推进正文）。
    /// 由 Goal 主模型按用户输入意图在计划 JSON 顶层给出；旧会话缺省 None=strict。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_mode: Option<String>,
    /// 卷纲交付目标卷数（从目标文案或蓝本推断）；`None` 时用 checklist 默认下限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_volumes_target: Option<i64>,
    /// 提取/逆向默认只取前 N 章（意图「前N章」）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chapters: Option<usize>,
    /// 自定义提取默认意图句。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// 编排层运行时（审计旗、修补计数、nudge/commit 证据等）；旧 meta 缺省为空。
    #[serde(default, skip_serializing_if = "ThreadGoalRuntime::is_default")]
    pub runtime: ThreadGoalRuntime,
}

/// 审计域（worldbuild / outline / body）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalAuditDomain {
    Worldbuild,
    Outline,
    Body,
}

impl GoalAuditDomain {
    /// 从 capability（`worldbuild.audit` 等）或 kind（`worldbuild_audit` 等）解析域。
    pub fn parse(s: &str) -> Option<Self> {
        if s.contains("worldbuild") {
            Some(Self::Worldbuild)
        } else if s.contains("outline") {
            Some(Self::Outline)
        } else if s.contains("body") {
            Some(Self::Body)
        } else {
            None
        }
    }
}

/// 审计摘录/报告全文按域各存一份，防止其它域审计覆盖掉待修补域的摘录
/// （修补 nudge 与红灯去重收敛只读本域）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalAuditMemos {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub worldbuild_excerpt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub worldbuild_report: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outline_excerpt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outline_report: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body_excerpt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body_report: String,
}

impl GoalAuditMemos {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// 取某域最近摘录；域无法解析时返回空。
    pub fn excerpt_for(&self, capability_or_kind: &str) -> &str {
        match GoalAuditDomain::parse(capability_or_kind) {
            Some(GoalAuditDomain::Worldbuild) => &self.worldbuild_excerpt,
            Some(GoalAuditDomain::Outline) => &self.outline_excerpt,
            Some(GoalAuditDomain::Body) => &self.body_excerpt,
            None => "",
        }
    }

    /// 取某域最近审计报告全文；域无法解析时返回空。
    pub fn report_for(&self, capability_or_kind: &str) -> &str {
        match GoalAuditDomain::parse(capability_or_kind) {
            Some(GoalAuditDomain::Worldbuild) => &self.worldbuild_report,
            Some(GoalAuditDomain::Outline) => &self.outline_report,
            Some(GoalAuditDomain::Body) => &self.body_report,
            None => "",
        }
    }

    /// 写某域摘录与报告全文（报告截断约 6000 字防爆内存）。
    pub fn set_for(&mut self, capability_or_kind: &str, excerpt: String, report: String) {
        let report = report.chars().take(6000).collect();
        match GoalAuditDomain::parse(capability_or_kind) {
            Some(GoalAuditDomain::Worldbuild) => {
                self.worldbuild_excerpt = excerpt;
                self.worldbuild_report = report;
            }
            Some(GoalAuditDomain::Outline) => {
                self.outline_excerpt = excerpt;
                self.outline_report = report;
            }
            Some(GoalAuditDomain::Body) => {
                self.body_excerpt = excerpt;
                self.body_report = report;
            }
            None => {}
        }
    }
}

/// Goal 编排层易失状态：随 `ThreadGoal` 写入 SessionMeta，`/resume` 与重启后恢复。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadGoalRuntime {
    #[serde(default)]
    pub worldbuild_audit_done: bool,
    #[serde(default)]
    pub worldbuild_audit_red: bool,
    #[serde(default)]
    pub worldbuild_audit_green: bool,
    #[serde(default)]
    pub outline_audit_done: bool,
    #[serde(default)]
    pub outline_audit_red: bool,
    #[serde(default)]
    pub outline_audit_green: bool,
    #[serde(default)]
    pub body_audit_done: bool,
    #[serde(default)]
    pub body_audit_red: bool,
    #[serde(default)]
    pub body_audit_green: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body_audited_chapters: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body_audit_lights: Vec<(i64, String)>,
    #[serde(default)]
    pub maintain_audit_done: bool,
    #[serde(default)]
    pub editor_audit_done: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_commit_skip_hints: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nudge_completed_item_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub force_reexec_item_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_fix_active: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit_fix_rounds: Vec<(String, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub committed_item_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_commit_evidence: String,
    /// 审计摘录/报告全文按域各存一份（worldbuild / outline / body）。
    #[serde(default, skip_serializing_if = "GoalAuditMemos::is_empty")]
    pub audit_memos: GoalAuditMemos,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_fail_rounds: Vec<(String, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_fail_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit_invalid_rounds: Vec<(String, u32)>,
    /// 最近审计黄灯改向建议摘录（注入下一项 nudge 一次后清空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_audit_yellow_hints: Option<String>,
    #[serde(default)]
    pub suppress_nudge_done: bool,
    /// 红灯修补未收敛（同一红项跨轮重复）→ 置位后停止自动修补，转用户介入。
    #[serde(default)]
    pub audit_fix_stalled: bool,
}

impl ThreadGoalRuntime {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

impl ThreadGoal {
    pub fn new_active(
        objective: impl Into<String>,
        body_chapter_limit: i64,
        confirm: GoalConfirm,
    ) -> Self {
        Self {
            objective: objective.into(),
            status: GoalStatus::Active,
            phase: GoalPhase::Planning,
            plan_version: 0,
            verify_rounds: 0,
            items: Vec::new(),
            last_gap: String::new(),
            body_chapter_limit,
            body_start_chapter: 0,
            tokens_used: 0,
            block_reason: String::new(),
            extract_source: None,
            extract_queue: Vec::new(),
            extract_completed: Vec::new(),
            crafts_ready: false,
            want_reverse: false,
            reverse_queue: Vec::new(),
            reverse_completed: Vec::new(),
            reverse_done: false,
            skip_generative_outline: false,
            extract_only: false,
            imitate_mode: false,
            confirm,
            audit_mode: None,
            outline_volumes_target: None,
            max_chapters: None,
            brief: None,
            runtime: ThreadGoalRuntime::default(),
        }
    }

    pub fn short_objective(&self, max_chars: usize) -> String {
        let t = self.objective.trim();
        if t.chars().count() <= max_chars {
            return t.to_string();
        }
        let mut s: String = t.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }

    pub fn needs_crafts_gate(&self) -> bool {
        self.imitate_mode && self.extract_source.is_some()
    }

    pub fn first_pending_item(&self) -> Option<&GoalPlanItem> {
        self.items.iter().find(|i| i.status.is_open())
    }

    pub fn all_items_closed(&self) -> bool {
        !self.items.is_empty() && self.items.iter().all(|i| !i.status.is_open())
    }

    pub fn format_checklist(&self) -> String {
        if self.items.is_empty() {
            return "（尚无计划项）".into();
        }
        let mut out = format!("计划 v{} · phase={}", self.plan_version.max(1), self.phase.as_str());
        for (i, item) in self.items.iter().enumerate() {
            let mark = match item.status {
                GoalItemStatus::Done => "[x]",
                GoalItemStatus::Skipped => "[-]",
                GoalItemStatus::Failed => "[!]",
                GoalItemStatus::Pending => "[ ]",
            };
            out.push_str(&format!("\n{} {}. {}", mark, i + 1, item.title));
            if !item.evidence.is_empty() {
                out.push_str(&format!(" · {}", item.evidence));
            }
        }
        out
    }

    pub fn mark_item_done(&mut self, id: &str, evidence: impl Into<String>) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.status = GoalItemStatus::Done;
            item.evidence = evidence.into();
            return true;
        }
        false
    }

    /// 增加某计划项的 LLM 裁判轮次，返回新值。
    pub fn bump_item_judge_rounds(&mut self, id: &str) -> u32 {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.judge_rounds = item.judge_rounds.saturating_add(1);
            return item.judge_rounds;
        }
        0
    }

    pub fn item_judge_rounds(&self, id: &str) -> u32 {
        self.items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.judge_rounds)
            .unwrap_or(0)
    }

    /// 未写明章数（limit<0）时，用计划项最大 chapter_no 回填上限。
    pub fn sync_body_limit_from_items(&mut self) {
        if self.body_chapter_limit >= 0 {
            return;
        }
        if let Some(n) = self.items.iter().filter_map(|i| i.chapter_no).filter(|&n| n > 0).max() {
            self.body_chapter_limit = n;
        }
    }

    /// 状态栏 / nudge 用的上限文案。
    pub fn body_chapter_limit_label(&self) -> String {
        if self.body_chapter_limit < 0 {
            "跟计划".into()
        } else if self.body_chapter_limit == 0 {
            "0（不写正文）".into()
        } else {
            self.body_chapter_limit.to_string()
        }
    }
}

/// 从目标自然语言启发式解析正文章数上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedBodyTarget {
    OutlineOnly,
    AbsoluteLimit(i64),
    RelativeCount(i64),
    /// 未写明章数：跟主模型 checklist，不设硬上限。
    FollowPlan,
}

pub fn parse_goal_body_target(objective: &str) -> ParsedBodyTarget {
    let s = objective.trim();
    let lower = s.to_lowercase();
    if s.contains("只写大纲")
        || s.contains("冻结核")
        || s.contains("完成大纲")
        || s.contains("自动完成大纲")
        || (s.contains("大纲") && (s.contains("冻结") || s.contains("完成")) && !s.contains("章"))
        || (s.contains("建设定") && !s.contains("章") && !s.contains("正文") && !s.contains("仿写"))
    {
        return ParsedBodyTarget::OutlineOnly;
    }

    // 「前3章」「前三章」「写完前三章」
    if let Some(n) = extract_first_n_chapters(s) {
        return ParsedBodyTarget::AbsoluteLimit(n);
    }

    if let Some(n) = extract_chapter_after(&["写到第", "到第", "至第"], s) {
        return ParsedBodyTarget::AbsoluteLimit(n);
    }
    if let Some(n) = extract_chapter_after(&["第"], s) {
        if s.contains("连续") || lower.contains("chapters") {
            return ParsedBodyTarget::RelativeCount(n);
        }
        if s.contains("写") || s.contains("完成") {
            return ParsedBodyTarget::AbsoluteLimit(n);
        }
    }
    // 「连续写10章」「再写10章」「写10章」
    if let Some(n) = extract_write_n_chapters(s) {
        return ParsedBodyTarget::RelativeCount(n);
    }
    if let Some(n) = extract_chapter_num_after(&["连续", "再写"], s) {
        return ParsedBodyTarget::RelativeCount(n);
    }

    ParsedBodyTarget::FollowPlan
}

/// 从目标文案启发式解析卷纲目标卷数（如「8卷」「八卷」「全8卷」）。
pub fn parse_goal_volumes_target(objective: &str) -> Option<i64> {
    let s = objective.trim();
    // 「全8卷」「共8卷」「8卷卷纲」「写完8卷」
    for prefix in ["全", "共", "完成", "写完", "写齐", ""] {
        let search = if prefix.is_empty() {
            s
        } else if let Some(i) = s.find(prefix) {
            &s[i + prefix.len()..]
        } else {
            continue;
        };
        if let Some(n) = parse_leading_chapter_num(search) {
            let after = skip_leading_chapter_num(search);
            if after.starts_with('卷') && n >= 1 && n <= 50 {
                return Some(n);
            }
        }
    }
    // 「卷纲部分」等无明确数字 → None
    None
}

/// 匹配「前N章」（含中文数字）。
fn extract_first_n_chapters(s: &str) -> Option<i64> {
    let mut search = s;
    while let Some(i) = search.find('前') {
        let rest = &search[i + '前'.len_utf8()..];
        if let Some(n) = parse_leading_chapter_num(rest) {
            let after = skip_leading_chapter_num(rest);
            if after.starts_with('章') {
                return Some(n);
            }
        }
        search = &search[i + '前'.len_utf8()..];
    }
    None
}

/// 匹配「连续写N章」「再写N章」「写N章」「连续N章」。
fn extract_write_n_chapters(s: &str) -> Option<i64> {
    for prefix in ["连续写", "再写", "写", "连续"] {
        if let Some(rest) = find_after(s, prefix) {
            if let Some(n) = parse_leading_chapter_num(rest) {
                let after = skip_leading_chapter_num(rest);
                if after.starts_with('章') {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// 仿写/提取意图解析结果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedGoalIntent {
    pub extract_source: Option<String>,
    pub extract_queue: Vec<String>,
    pub want_reverse: bool,
    pub reverse_queue: Vec<String>,
    pub extract_only: bool,
    pub imitate_mode: bool,
    /// 只取前 N 章（「前三章」等）。
    pub max_chapters: Option<usize>,
    /// 自定义提取意图句（extract_queue 含 custom 时）。
    pub brief: Option<String>,
}

/// 默认仿写提取队列（技法 run）。
pub fn default_imitate_extract_queue() -> Vec<String> {
    vec![
        "writing_style".into(),
        "outline_master".into(),
        "outline_volume_chapter".into(),
        "outline_beats".into(),
        "character".into(),
        "shuangdian".into(),
    ]
}

/// 默认逆向队列（与 run 同序，写世界实例）。
pub fn default_imitate_reverse_queue() -> Vec<String> {
    crate::ReverseKind::default_queue()
        .into_iter()
        .map(|s| s.to_string())
        .collect()
}

pub fn parse_goal_intent(objective: &str) -> ParsedGoalIntent {
    let s = objective.trim();
    let mut intent = ParsedGoalIntent::default();
    intent.extract_source = extract_source_path(s);
    intent.max_chapters = extract_first_n_chapters(s).map(|n| n as usize);

    let imitate = s.contains("仿写")
        || s.contains("学习")
        || s.contains("模仿")
        || (intent.extract_source.is_some()
            && (s.contains("提取") || s.contains("技法") || s.contains("分解")));
    intent.imitate_mode = imitate || intent.extract_source.is_some() && s.contains("创作");

    intent.extract_only = s.contains("只要技法")
        || s.contains("只提取")
        || s.contains("仅提取")
        || (s.contains("提取") && !s.contains("写") && !s.contains("创作") && !s.contains("仿写"));

    intent.want_reverse = s.contains("逆向")
        || s.contains("拆大纲")
        || s.contains("还原大纲")
        || intent.imitate_mode;

    let mapped = map_known_extract_kinds(s);
    let wants_extract = intent.imitate_mode
        || intent.extract_only
        || s.contains("提取")
        || s.contains("技法")
        || s.contains("分解");

    if intent.extract_source.is_some() && wants_extract {
        if !mapped.is_empty() {
            intent.extract_queue = mapped;
            if intent.extract_queue.iter().any(|k| k == "custom") {
                intent.brief = Some(s.to_string());
            }
        } else if intent.imitate_mode && !intent.extract_only {
            intent.extract_queue = default_imitate_extract_queue();
        } else {
            // 对不上已知 kind → 自定义提取
            intent.extract_queue = vec!["custom".into()];
            intent.brief = Some(s.to_string());
        }
    } else if wants_extract && !mapped.is_empty() {
        intent.extract_queue = mapped;
        if intent.extract_queue.iter().any(|k| k == "custom") {
            intent.brief = Some(s.to_string());
        }
    } else if wants_extract && mapped.is_empty() && (s.contains("提取") || intent.extract_only) {
        intent.extract_queue = vec!["custom".into()];
        intent.brief = Some(s.to_string());
    }

    if intent.want_reverse && intent.extract_source.is_some() {
        // 自定义-only 提取默认不跑全量逆向；显式「逆向」或仿写仍排队
        if intent.imitate_mode
            || s.contains("逆向")
            || s.contains("拆大纲")
            || s.contains("还原大纲")
        {
            if intent.extract_queue.len() == 1 && intent.extract_queue[0] == "custom" {
                intent.reverse_queue = vec!["custom".into()];
            } else {
                intent.reverse_queue = default_imitate_reverse_queue();
            }
        }
    }

    intent
}

/// 从目标文案映射已知 extract kind；显式「自定义/自由」才含 custom。
fn map_known_extract_kinds(s: &str) -> Vec<String> {
    let lower = s.to_ascii_lowercase();
    let mut kinds = Vec::new();
    let push = |out: &mut Vec<String>, k: &str| {
        if !out.iter().any(|x| x == k) {
            out.push(k.into());
        }
    };
    if s.contains("文风") || lower.contains("writing_style") {
        push(&mut kinds, "writing_style");
    }
    if s.contains("总纲") || lower.contains("outline_master") {
        push(&mut kinds, "outline_master");
    }
    if s.contains("卷章") || s.contains("卷纲") || lower.contains("outline_volume") {
        push(&mut kinds, "outline_volume_chapter");
    }
    if s.contains("细纲") || lower.contains("outline_beats") || lower.contains("beats") {
        push(&mut kinds, "outline_beats");
    }
    if s.contains("人物") || lower.contains("character") {
        push(&mut kinds, "character");
    }
    if s.contains("爽点") || lower.contains("shuangdian") {
        push(&mut kinds, "shuangdian");
    }
    if lower.contains("custom")
        || lower.contains("adhoc")
        || s.contains("自定义")
        || s.contains("自由提取")
        || s.contains("自由技法")
    {
        push(&mut kinds, "custom");
    }
    kinds
}

fn extract_source_path(s: &str) -> Option<String> {
    // 匹配 extractor/... 或含扩展名的路径 token
    for token in s.split_whitespace() {
        let t = token.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | '「' | '」' | '《' | '》' | '，' | ',' | '。')
        });
        if t.is_empty() {
            continue;
        }
        let lower = t.to_lowercase();
        if lower.starts_with("extractor/")
            || lower.starts_with("extractor\\")
            || lower.ends_with(".txt")
            || lower.ends_with(".md")
            || lower.ends_with(".epub")
            || lower.ends_with(".text")
        {
            return Some(t.replace('\\', "/"));
        }
    }
    // 无空白路径：extractor/foo.txt
    if let Some(i) = s.find("extractor/") {
        let rest = &s[i..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '，' | ',' | '。' | '」' | '"'))
            .unwrap_or(rest.len());
        let path = rest[..end].trim();
        if !path.is_empty() {
            return Some(path.replace('\\', "/"));
        }
    }
    None
}

fn extract_chapter_after(prefixes: &[&str], s: &str) -> Option<i64> {
    for p in prefixes {
        if let Some(rest) = find_after(s, p) {
            if let Some(n) = parse_leading_chapter_num(rest) {
                let after_num = skip_leading_chapter_num(rest);
                if after_num.starts_with('章') {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_chapter_num_after(prefixes: &[&str], s: &str) -> Option<i64> {
    for p in prefixes {
        if let Some(rest) = find_after(s, p) {
            if let Some(n) = parse_leading_chapter_num(rest) {
                return Some(n);
            }
        }
    }
    None
}

fn find_after<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.find(prefix).map(|i| &s[i + prefix.len()..])
}

fn parse_leading_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok().filter(|&n| n > 0)
}

/// 阿拉伯数字或常用中文数字（一～九十九，含十的组合形式）。
fn parse_leading_chapter_num(s: &str) -> Option<i64> {
    if let Some(n) = parse_leading_int(s) {
        return Some(n);
    }
    let s = s.trim_start();
    let chars: Vec<char> = s.chars().take(3).collect();
    parse_chinese_number(&chars)
}

/// 中文数字字符 → 数值（一～九、两）。
fn digit_of_chinese(c: char) -> Option<i64> {
    match c {
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

/// 解析中文数字：一～九十九。
/// 支持：一(1)~九(9)、十(10)、十一(11)~十九(19)、二十(20)~九十九(99)。
fn parse_chinese_number(chars: &[char]) -> Option<i64> {
    if chars.is_empty() {
        return None;
    }
    match chars {
        // 十
        [c] if *c == '十' => Some(10),
        // 十一 ~ 十九（十后跟数字）
        [c1, c2] if *c1 == '十' => digit_of_chinese(*c2).map(|d| 10 + d).or(Some(10)),
        // 二十 ~ 九十九（含二十、三十…）
        [c1, c2] if *c2 == '十' => digit_of_chinese(*c1).map(|d| d * 10),
        // 十一 ~ 十九 后跟非数字（如「十一章」→ 11，忽略「章」）
        [c1, c2, ..] if *c1 == '十' && digit_of_chinese(*c2).is_some() => {
            digit_of_chinese(*c2).map(|d| 10 + d)
        }
        // 二十一 ~ 九十九（十位前必须是数字）
        [c1, c2, c3] if *c2 == '十' && digit_of_chinese(*c1).is_some() => digit_of_chinese(*c1)
            .and_then(|d1| digit_of_chinese(*c3).map(|d3| d1 * 10 + d3))
            // 二十/三十…后跟非数字（如「二十章」→ 20，忽略「章」）
            .or_else(|| digit_of_chinese(*c1).map(|d1| d1 * 10)),
        // 一 ~ 九（单字）
        [c] => digit_of_chinese(*c),
        // 一 ~ 九 后跟非「十」字（如「三章」中的「三」）
        [c1, ..] if digit_of_chinese(*c1).is_some() => digit_of_chinese(*c1),
        _ => None,
    }
}

fn skip_leading_chapter_num(s: &str) -> &str {
    let s = s.trim_start();
    if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return s.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let chars: Vec<char> = s.chars().take(3).collect();
    let n = parse_chinese_number(&chars);
    match n {
        Some(_) if chars.len() >= 1 => {
            // 跳过已解析的字符数
            let skip = match &chars[..] {
                // 十（单字）
                [c1] if *c1 == '十' => 1,
                // 十后跟数字 → 十一 ~ 十九（跳过 2）；否则「十」单独为 10（跳过 1）
                [c1, c2] if *c1 == '十' => {
                    if digit_of_chinese(*c2).is_some() { 2 } else { 1 }
                }
                // 二十、三十… → 跳过 2
                [c1, c2] if *c2 == '十' => 2,
                // 十一 ~ 十九 后跟非数字（如「十一章」→ 跳过 2，忽略「章」）
                [c1, c2, ..] if *c1 == '十' && digit_of_chinese(*c2).is_some() => 2,
                // 二十一 ~ 九十九 → 跳过 3；整十后跟单位字（如「二十章」）→ 跳过 2
                [_, _, c3] if chars.len() == 3 && chars[1] == '十' => {
                    if digit_of_chinese(*c3).is_some() {
                        3
                    } else {
                        2
                    }
                }
                // 一 ~ 九 后跟非「十」字 → 跳过 1
                [c1, ..] if digit_of_chinese(*c1).is_some() => 1,
                _ => 1,
            };
            s.char_indices()
                .nth(skip)
                .map(|(i, _)| &s[i..])
                .unwrap_or("")
        }
        _ => s,
    }
}

/// Goal 写库门闩。
///
/// `audit_fix` 表示当前是否为审计红灯自动修补轮（`goal_audit_fix_active`）。
/// Unattended（/goal-auto）下普通写回仍走 LLM 代确认；但红灯修补轮必须放行入库，
/// 否则代确认 LLM 看到红灯会反复「跳过/暂停」，形成「修补→被拦→再修补」死循环。
/// 入库成功后由编排层清审计旗并自动复审计（先入库再审计）。
pub fn decide_writeback_with_goal(
    sandbox: DbSandbox,
    policy: ApprovalPolicy,
    op: WriteOpKind,
    goal_active: bool,
    confirm: GoalConfirm,
    audit_fix: bool,
) -> WritebackDecision {
    let base = decide_writeback(sandbox, policy, op);
    if !goal_active {
        return base;
    }
    match confirm {
        GoalConfirm::Assist => {
            if matches!(base, WritebackDecision::Auto) && matches!(op, WriteOpKind::SchemaSafe) {
                WritebackDecision::NeedConfirm
            } else {
                base
            }
        }
        GoalConfirm::Batch => base,
        // Unattended（/goal-auto）：与 Assist 一样 NeedConfirm，由编排层 LLM 代确认后再写库。
        // 例外：审计红灯自动修补轮直接放行入库（见函数注释），避免死循环。
        GoalConfirm::Unattended => {
            if audit_fix {
                base
            } else if matches!(base, WritebackDecision::Auto)
                && matches!(op, WriteOpKind::SchemaSafe)
            {
                WritebackDecision::NeedConfirm
            } else {
                base
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_outline_only() {
        assert_eq!(
            parse_goal_body_target("完成建设定并冻结核"),
            ParsedBodyTarget::OutlineOnly
        );
    }

    #[test]
    fn parse_continuous_write_n() {
        assert_eq!(
            parse_goal_body_target("连续写10章"),
            ParsedBodyTarget::RelativeCount(10)
        );
        assert_eq!(
            parse_goal_body_target("再写5章"),
            ParsedBodyTarget::RelativeCount(5)
        );
        assert_eq!(
            parse_goal_body_target("写3章"),
            ParsedBodyTarget::RelativeCount(3)
        );
    }

    #[test]
    fn parse_first_n_chapters() {
        assert_eq!(
            parse_goal_body_target("写完前三章"),
            ParsedBodyTarget::AbsoluteLimit(3)
        );
        assert_eq!(
            parse_goal_body_target("完善前3章人物后写完前三章"),
            ParsedBodyTarget::AbsoluteLimit(3)
        );
    }

    #[test]
    fn parse_chinese_compound_numbers() {
        // 单字：一～九、十
        assert_eq!(parse_leading_chapter_num("一"), Some(1));
        assert_eq!(parse_leading_chapter_num("九"), Some(9));
        assert_eq!(parse_leading_chapter_num("十"), Some(10));
        // 十一～十九
        assert_eq!(parse_leading_chapter_num("十一"), Some(11));
        assert_eq!(parse_leading_chapter_num("十九"), Some(19));
        // 二十～九十
        assert_eq!(parse_leading_chapter_num("二十"), Some(20));
        assert_eq!(parse_leading_chapter_num("九十"), Some(90));
        // 二十一～九十九
        assert_eq!(parse_leading_chapter_num("二十三"), Some(23));
        assert_eq!(parse_leading_chapter_num("九十九"), Some(99));
        // 带「第」前缀由调用方处理；这里测纯数字
        assert_eq!(parse_leading_chapter_num("十一章"), Some(11));
        // 整十后跟非数字单位字
        assert_eq!(parse_leading_chapter_num("二十章"), Some(20));
        assert_eq!(parse_leading_chapter_num("五十卷"), Some(50));
    }

    #[test]
    fn skip_leading_chinese_compound_numbers() {
        assert_eq!(skip_leading_chapter_num("十章"), "章");
        assert_eq!(skip_leading_chapter_num("十一章"), "章");
        assert_eq!(skip_leading_chapter_num("二十三章"), "章");
        assert_eq!(skip_leading_chapter_num("九十九章"), "章");
        assert_eq!(skip_leading_chapter_num("二十章"), "章");
    }

    #[test]
    fn parse_unspecified_follows_plan() {
        assert_eq!(
            parse_goal_body_target("完善人物和爽点"),
            ParsedBodyTarget::FollowPlan
        );
    }

    #[test]
    fn sync_body_limit_from_items() {
        let mut g = ThreadGoal::new_active("随便写", -1, GoalConfirm::Unattended);
        g.items = vec![
            GoalPlanItem {
                id: "1".into(),
                title: "写第1章".into(),
                capability: "body.set_chapter".into(),
                thread: Some("body".into()),
                chapter_no: Some(1),
                extract_kind: None,
                extract_source: None,
                max_chapters: None,
                brief: None,
                status: GoalItemStatus::Pending,
                evidence: String::new(),
                judge_rounds: 0,
            },
            GoalPlanItem {
                id: "2".into(),
                title: "写第3章".into(),
                capability: "body.set_chapter".into(),
                thread: Some("body".into()),
                chapter_no: Some(3),
                extract_kind: None,
                extract_source: None,
                max_chapters: None,
                brief: None,
                status: GoalItemStatus::Pending,
                evidence: String::new(),
                judge_rounds: 0,
            },
        ];
        g.sync_body_limit_from_items();
        assert_eq!(g.body_chapter_limit, 3);
        assert_eq!(g.body_chapter_limit_label(), "3");
    }

    #[test]
    fn parse_imitate_intent() {
        let i = parse_goal_intent("仿写 extractor/样例.txt 写到第10章");
        assert_eq!(i.extract_source.as_deref(), Some("extractor/样例.txt"));
        assert!(i.imitate_mode);
        assert!(i.want_reverse);
        assert!(!i.extract_queue.is_empty());
        assert!(!i.reverse_queue.is_empty());
    }

    #[test]
    fn parse_intent_first_n_chapters_custom() {
        let i = parse_goal_intent("从前三章提取对话节奏 extractor/样例.txt");
        assert_eq!(i.max_chapters, Some(3));
        assert_eq!(i.extract_queue, vec!["custom".to_string()]);
        assert!(i.brief.as_deref().unwrap_or("").contains("对话节奏"));
        assert_eq!(i.extract_source.as_deref(), Some("extractor/样例.txt"));
    }

    #[test]
    fn parse_intent_known_kind_writing_style() {
        let i = parse_goal_intent("只提取文风 extractor/a.txt");
        assert!(i.extract_only);
        assert_eq!(i.extract_queue, vec!["writing_style".to_string()]);
        assert!(i.brief.is_none());
    }

    #[test]
    fn parse_volumes_target() {
        assert_eq!(parse_goal_volumes_target("先完成大纲和卷纲部分"), None);
        assert_eq!(parse_goal_volumes_target("写完8卷卷纲"), Some(8));
        assert_eq!(parse_goal_volumes_target("全八卷"), Some(8));
        assert_eq!(parse_goal_volumes_target("共3卷大纲"), Some(3));
    }

    #[test]
    fn unattended_forces_confirm_for_llm_gate() {
        let d = decide_writeback_with_goal(
            DbSandbox::WorkspaceWrite,
            ApprovalPolicy::Untrusted,
            WriteOpKind::SchemaSafe,
            true,
            GoalConfirm::Unattended,
            false,
        );
        assert_eq!(d, WritebackDecision::NeedConfirm);
    }

    #[test]
    fn unattended_audit_fix_bypasses_confirm() {
        let d = decide_writeback_with_goal(
            DbSandbox::WorkspaceWrite,
            ApprovalPolicy::OnRequest,
            WriteOpKind::SchemaSafe,
            true,
            GoalConfirm::Unattended,
            true,
        );
        assert_eq!(d, WritebackDecision::Auto);
    }

    #[test]
    fn assist_forces_confirm() {
        let d = decide_writeback_with_goal(
            DbSandbox::WorkspaceWrite,
            ApprovalPolicy::OnRequest,
            WriteOpKind::SchemaSafe,
            true,
            GoalConfirm::Assist,
            false,
        );
        assert_eq!(d, WritebackDecision::NeedConfirm);
    }

    #[test]
    fn assist_audit_fix_still_confirms() {
        // Assist 模式保留用户门闩：即便修补轮也弹卡，不静默入库。
        let d = decide_writeback_with_goal(
            DbSandbox::WorkspaceWrite,
            ApprovalPolicy::OnRequest,
            WriteOpKind::SchemaSafe,
            true,
            GoalConfirm::Assist,
            true,
        );
        assert_eq!(d, WritebackDecision::NeedConfirm);
    }

    #[test]
    fn thread_goal_confirm_defaults_unattended() {
        let json = r#"{"objective":"写一章","body_chapter_limit":1}"#;
        let g: ThreadGoal = serde_json::from_str(json).expect("deserialize");
        assert_eq!(g.confirm, GoalConfirm::Unattended);
        let g2 = ThreadGoal::new_active("写一章", 1, GoalConfirm::Assist);
        assert_eq!(g2.confirm, GoalConfirm::Assist);
    }

    #[test]
    fn thread_goal_runtime_roundtrip() {
        let json = r#"{"objective":"审世界观","body_chapter_limit":0}"#;
        let g: ThreadGoal = serde_json::from_str(json).expect("old meta");
        assert!(g.runtime.is_default());
        // 旧 meta 无 audit_memos 字段时为空（兼容）
        assert!(g.runtime.audit_memos.is_empty());

        let mut g2 = ThreadGoal::new_active("审世界观", 0, GoalConfirm::Unattended);
        g2.runtime.worldbuild_audit_done = true;
        g2.runtime.worldbuild_audit_red = true;
        g2.runtime.audit_fix_rounds = vec![("4".into(), 2)];
        g2.runtime.nudge_completed_item_ids = vec!["1".into()];
        g2.runtime.audit_memos.body_report =
            "- [ai_smell] 灯色：红\n总评：红灯".into();
        let s = serde_json::to_string(&g2).expect("ser");
        let g3: ThreadGoal = serde_json::from_str(&s).expect("de");
        assert!(g3.runtime.worldbuild_audit_done);
        assert!(g3.runtime.worldbuild_audit_red);
        assert_eq!(g3.runtime.audit_fix_rounds, vec![("4".into(), 2)]);
        assert_eq!(g3.runtime.nudge_completed_item_ids, vec!["1".to_string()]);
        assert!(g3.runtime.audit_memos.body_report.contains("ai_smell"));
        assert!(g3.runtime.audit_memos.body_report.contains("总评：红灯"));
    }
}
