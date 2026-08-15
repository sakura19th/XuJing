//! snapshot


/// 从 DB 快照的编排输入（由 TUI/runtime 填充，避免 agent crate 锁 DB）。
#[derive(Debug, Clone, Default)]
pub struct DomainSnapshot {
    pub worldbuild_status: String,
    pub outline_status: String,
    pub outline_required_complete: bool,
    pub worldbuild_audit_done: bool,
    pub worldbuild_audit_red: bool,
    pub worldbuild_audit_green: bool,
    pub outline_audit_done: bool,
    pub outline_audit_red: bool,
    /// 总评绿灯（摘要用；打勾改由 LLM 裁判，不再作谓词）。
    pub outline_audit_green: bool,
    pub current_chapter_no: i64,
    pub max_outline_chapter_no: i64,
    pub current_chapter_has_body: bool,
    /// 已有正文的章号列表。
    pub chapters_with_body: Vec<i64>,
    /// 已跑过正文审计的章号（任意灯色）。
    pub body_audited_chapters: Vec<i64>,
    /// 各章正文审计总评灯色：`(chapter_no, "red"|"yellow"|"green")`。
    pub body_audit_lights: Vec<(i64, String)>,
    /// 最近一次正文审计（摘要用；按章就绪/裁判不依赖此字段）。
    pub body_audit_done: bool,
    pub body_audit_red: bool,
    pub body_audit_green: bool,
    pub crafts_present: bool,
    /// 从零开书且无文风锚（style_reference.txt / 文风卡 / 题材种子 三者皆无）。
    /// 仅当为 true 且写第 1 章无前文正文时，编排层在开写前 Halt 请用户提供文风锚。
    pub style_anchor_missing: bool,
    pub maintain_audit_done: bool,
    pub editor_audit_done: bool,
    pub max_plan_items: u32,
    pub max_verify_rounds: u32,
    /// 本会话已完成过 nudge 的计划项 id（修订模式下作 ready 门闩）。
    pub nudge_completed_item_ids: Vec<String>,
    /// 本会话已对计划项成功写库（applied>0）的 id（修订项 ready 须 nudge∧commit）。
    pub committed_item_ids: Vec<String>,
    /// LLM 未通过后强制再执行（跳过 ready，直至动作再跑完）。
    pub force_reexec_item_ids: Vec<String>,
    /// 同一项 LLM 未通过可 retry 的上限（默认 2）。
    pub max_item_judge_rounds: u32,
    /// 审计红灯后已自动修补次数（item_id → rounds）。
    pub audit_fix_rounds: Vec<(String, u32)>,
    /// 审计红灯自动修补→再审上限（默认 2）。
    pub max_audit_fix_rounds: u32,
    /// 审计严格度：`"strict"`=零通融着重审计；`"minimal"`=只查致命项够用即放行。空=strict。
    pub audit_mode: String,
    /// 红灯修补未收敛（同一红项跨轮重复）→ 停止自动修补，直接转裁判/用户介入。
    pub audit_fix_stalled: bool,
}

impl DomainSnapshot {
    /// 生效审计模式：空值回退 `"strict"`。
    pub fn effective_audit_mode(&self) -> &str {
        if self.audit_mode == "minimal" {
            "minimal"
        } else {
            "strict"
        }
    }
}
