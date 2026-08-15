//! audit_mode
use super::*;


/// 按用户目标文本推断审计严格度（主模型未显式给出时的确定性兜底）。
/// 「推进正文 / 连续写N章 / 扩章 / 重写正文 / 从零开书 / 建设定」→ minimal；
/// 「大纲 / 梳理 / 规划 / 编排 / 审计 / 修订已有设定」→ strict；其余默认 strict。
/// 判定顺序：**先严格大纲类，再创作类（minimal），再设定类（strict），再正文类（minimal）**——
/// 「建设定」须在「设定」之前判为 minimal；「创作大纲」仍因「大纲」判 strict。
pub fn infer_audit_mode(objective: &str) -> String {
    let t = objective.to_lowercase();
    const STRICT_OUTLINE_KEYWORDS: &[&str] = &[
        "大纲",
        "细纲",
        "卷纲",
        "总纲",
        "梳理",
        "整理",
        "规划",
        "编排",
        "审计",
    ];
    if STRICT_OUTLINE_KEYWORDS.iter().any(|k| t.contains(k)) {
        return "strict".to_string();
    }
    const CREATION_KEYWORDS: &[&str] = &[
        "开书",
        "开新书",
        "创作",
        "新书",
        "从零",
        "建设定",
    ];
    if CREATION_KEYWORDS.iter().any(|k| t.contains(k)) {
        return "minimal".to_string();
    }
    // 修订/补/改「已有设定」仍严格；「建设定」已在上方先判为 minimal。
    const STRICT_SETTING_KEYWORDS: &[&str] = &["设定", "修订设定", "梳理设定", "整理设定"];
    if STRICT_SETTING_KEYWORDS.iter().any(|k| t.contains(k)) {
        return "strict".to_string();
    }
    const MINIMAL_KEYWORDS: &[&str] = &[
        "写正文",
        "连续写",
        "开写",
        "写第",
        "写第几章",
        "扩章",
        "推进正文",
        "写章",
        "正文",
        "开篇",
        "码字",
        "连写",
        "重写",
        "重新写",
        "改写",
        "回改",
        "重编第",
        "修改第",
        "修订第",
        "重写第",
    ];
    if MINIMAL_KEYWORDS.iter().any(|k| t.contains(k)) {
        return "minimal".to_string();
    }
    "strict".to_string()
}

/// 计划项 LLM 裁判轮次默认上限。
pub const MAX_ITEM_JUDGE_ROUNDS: u32 = 2;

/// 审计红灯自动修补→再审默认上限。
pub const MAX_AUDIT_FIX_ROUNDS: u32 = 2;

impl DomainSnapshot {
    pub fn chapter_has_body(&self, chapter_no: i64) -> bool {
        if chapter_no <= 0 {
            return false;
        }
        if self.chapters_with_body.contains(&chapter_no) {
            return true;
        }
        chapter_no == self.current_chapter_no && self.current_chapter_has_body
    }

    /// 最近一章已有正文的章号（入库后指针会 +1，审计不得跟空指针章）。
    pub fn latest_chapter_with_body(&self) -> Option<i64> {
        self.chapters_with_body.iter().copied().filter(|n| *n > 0).max()
    }

    /// Goal 正文审计目标章：优先计划项 chapter_no → 标题章号（含区间取首章）→ 仅标题抽不出章时才回退最近有正文的章 / 指针。
    pub fn body_audit_target_chapter(&self, item: &GoalPlanItem) -> i64 {
        if let Some(ch) = item.chapter_no.filter(|n| *n > 0) {
            return ch;
        }
        if let Some(ch) = parse_chapter_no_from_text(&item.title) {
            return ch;
        }
        self.latest_chapter_with_body()
            .unwrap_or_else(|| self.current_chapter_no.max(1))
    }

    /// 该章是否已跑过正文审计（不要求绿灯）。
    /// 只认 `body_audited_chapters`，禁止用「当前写作指针 + 全局 done」误判他章已审。
    pub fn chapter_body_audited(&self, chapter_no: i64) -> bool {
        chapter_no > 0 && self.body_audited_chapters.contains(&chapter_no)
    }

    /// 该章正文审计总评灯色（`red`/`yellow`/`green`）；未审则 `None`。
    pub fn chapter_body_audit_light(&self, chapter_no: i64) -> Option<&str> {
        self.body_audit_lights
            .iter()
            .find(|(ch, _)| *ch == chapter_no)
            .map(|(_, light)| light.as_str())
    }

    /// 该章总评是否为红灯。
    pub fn chapter_body_audit_red(&self, chapter_no: i64) -> bool {
        self.chapter_body_audit_light(chapter_no) == Some("red")
    }

    pub fn nudge_done_for(&self, item_id: &str) -> bool {
        self.nudge_completed_item_ids.iter().any(|id| id == item_id)
    }

    pub fn commit_done_for(&self, item_id: &str) -> bool {
        self.committed_item_ids.iter().any(|id| id == item_id)
    }

    pub fn force_reexec(&self, item_id: &str) -> bool {
        self.force_reexec_item_ids.iter().any(|id| id == item_id)
    }

    /// 该项已完成的审计修补次数。
    pub fn audit_fix_rounds_of(&self, item_id: &str) -> u32 {
        self.audit_fix_rounds
            .iter()
            .find(|(id, _)| id == item_id)
            .map(|(_, r)| *r)
            .unwrap_or(0)
    }

    /// 红灯后是否仍可自动修补。
    pub fn audit_can_fix(&self, item_id: &str) -> bool {
        self.audit_fix_rounds_of(item_id) < self.max_audit_fix_rounds.max(1)
    }

    /// 审计项是否可交裁判：已审且（无红灯 或 修补轮次已用尽）。
    pub fn audit_ready_to_judge(&self, item_id: &str, done: bool, red: bool) -> bool {
        done && (!red || !self.audit_can_fix(item_id))
    }
}

/// 区间/列举展开上限（对齐常见 `max_plan_items`）。
pub const MAX_CHAPTER_EXPAND: i64 = 12;
