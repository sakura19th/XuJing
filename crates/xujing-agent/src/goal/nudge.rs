//! Goal 阶段 nudge 文案（模板优先，缺失则回退短文案）。

use std::path::{Path, PathBuf};

use serde_json::json;
use xujing_core::{GoalPlanItem, ThreadGoal};
use xujing_templates::TemplateEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NudgeDomain {
    Worldbuild,
    Outline,
    OutlineFreeze,
    Body,
    Drive,
    Maintain,
}

impl NudgeDomain {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worldbuild => "worldbuild",
            Self::Outline => "outline",
            Self::OutlineFreeze => "outline_freeze",
            Self::Body => "body",
            Self::Drive => "drive",
            Self::Maintain => "maintain",
        }
    }
}

fn templates_dir(project_root: &Path) -> std::path::PathBuf {
    let local = project_root.join("templates");
    if local.is_dir() {
        return local;
    }
    // 仓库根 / 开发时相对路径
    let candidates = [
        PathBuf::from("templates"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("templates"),
    ];
    for c in candidates {
        if c.is_dir() {
            return c;
        }
    }
    xujing_assets::templates_dir().unwrap_or_else(|| project_root.join("templates"))
}

/// 组装「本项任务」提示（审计/写作派发共用）。
/// 只含本项 title/brief/章号；总目标由编排层持有，不注入域 Agent。
pub fn render_goal_item_task_brief(
    project_root: &Path,
    goal: &ThreadGoal,
    item: &GoalPlanItem,
) -> String {
    let is_audit = item.capability.contains("audit");
    let is_revision = goal_item_wants_revision(goal, item);
    let ctx = json!({
        "item_title": item.title,
        "item_brief": item.brief,
        "item_chapter_no": item.chapter_no,
        "item_capability": item.capability,
        "is_audit": is_audit,
        "is_revision": is_revision,
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_item_task.jinja", &ctx) {
            let t = s.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    fallback_item_task(item, is_audit, is_revision)
}

fn goal_item_wants_revision(goal: &ThreadGoal, item: &GoalPlanItem) -> bool {
    super::planner::goal_wants_revision(goal, item)
}

/// 审计工具 args 用的短 focus / scope_note：优先 brief，否则 title（勿空串）。
pub fn goal_item_audit_focus(item: &GoalPlanItem) -> String {
    if let Some(b) = item.brief.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return b.to_string();
    }
    item.title.trim().to_string()
}

pub fn render_domain_nudge(
    project_root: &Path,
    goal: &ThreadGoal,
    domain: NudgeDomain,
    chapter_no: Option<i64>,
    item: Option<&GoalPlanItem>,
) -> String {
    let item_task = item.map(|i| render_goal_item_task_brief(project_root, goal, i));
    let ctx = json!({
        "domain": domain.as_str(),
        "body_chapter_limit": goal.body_chapter_limit_label(),
        "chapter_no": chapter_no,
        "item_title": item.map(|i| i.title.as_str()),
        "item_brief": item.and_then(|i| i.brief.as_deref()),
        "item_task": item_task,
    });
    let template = match domain {
        NudgeDomain::Worldbuild => "goal_nudge_worldbuild.jinja",
        NudgeDomain::Outline => "goal_nudge_outline.jinja",
        NudgeDomain::OutlineFreeze => "goal_nudge_outline_freeze.jinja",
        NudgeDomain::Body => "goal_nudge_body.jinja",
        NudgeDomain::Drive => "goal_nudge_drive.jinja",
        NudgeDomain::Maintain => "goal_nudge_maintain.jinja",
    };
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render(template, &ctx) {
            return s;
        }
    }
    fallback_nudge(goal, domain, chapter_no, item)
}

/// 审计红灯后的自动修补派发：注入审计摘录，强制拟写入修红灯与黄灯项。
pub fn render_audit_fix_nudge(
    project_root: &Path,
    goal: &ThreadGoal,
    domain: NudgeDomain,
    chapter_no: Option<i64>,
    item: Option<&GoalPlanItem>,
    audit_excerpt: &str,
    audit_mode: &str,
    current_body: Option<&str>,
) -> String {
    let item_task = item.map(|i| render_goal_item_task_brief(project_root, goal, i));
    let domain_label = match domain {
        NudgeDomain::Worldbuild => "建设定",
        NudgeDomain::Outline | NudgeDomain::OutlineFreeze => "大纲",
        NudgeDomain::Body => "正文",
        NudgeDomain::Drive => "Drive",
        NudgeDomain::Maintain => "维护",
    };
    // 注入当前章正文（旧稿）：修补轮必须在此稿上定点改句，禁止整章换皮重写。
    let current_body_block = current_body
        .map(|b| {
            let trimmed = b.trim();
            if trimmed.chars().count() < 40 {
                return "（库中暂无有效旧稿正文，可依摘录重写正文。）".to_string();
            }
            format!("【当前章正文（旧稿，只在此稿上定点修改，未点名处逐字保留）】\n{trimmed}\n【旧稿结束】")
        })
        .unwrap_or_else(|| "（库中暂无旧稿正文。）".to_string());
    let ctx = json!({
        "domain": domain.as_str(),
        "domain_label": domain_label,
        "body_chapter_limit": goal.body_chapter_limit_label(),
        "chapter_no": chapter_no,
        "item_title": item.map(|i| i.title.as_str()),
        "item_brief": item.and_then(|i| i.brief.as_deref()),
        "item_task": item_task,
        "audit_excerpt": audit_excerpt,
        "audit_mode": if audit_mode == "minimal" { "minimal" } else { "strict" },
        "current_body": current_body_block,
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_nudge_audit_fix.jinja", &ctx) {
            let t = s.trim();
            if !t.is_empty() {
                return s;
            }
        }
    }
    let mut s = format!(
        "【编排派发 · {domain_label}审计修补】\n\
审计总评红灯，本轮必须按下列审计结论修补并写库，禁止只讨论不写入。\n"
    );
    if let Some(task) = item_task {
        s.push_str(&task);
        s.push('\n');
    }
    if let Some(ch) = chapter_no {
        s.push_str(&format!("相关章号：第{ch}章\n"));
    }
    s.push_str("【最近审计摘录】\n");
    s.push_str(if audit_excerpt.trim().is_empty() {
        "（无摘录，请按红/黄灯项常识补齐后写库）"
    } else {
        audit_excerpt
    });
    s.push('\n');
    s.push_str(current_body_block.as_str());
    s.push('\n');
    let fix_rule = if audit_mode == "minimal" {
        "要求：只修红灯致命项（按审计摘录中可定位的致命证据修补），黄灯可留待正文推进时再补；须消掉可定位红灯证据，禁止口头「已修」；绿灯勿动。必须完整输出【本轮拟写入】…【拟写入结束】；禁止「本轮不写入 / 等确认后再写」。确认由编排层完成。修完后编排层将自动再审计。\n跨 entity 一致性（强制）：同一规则常同时存在于多个实体（如降维倍率写于 power_system 与 scene；首通/金手指权属写于 power_system、scene、conflict_seed）。修改任何规则前先用 db_query 定位该规则在其它实体的全部引用点并逐一同步一致，禁止只改审计点名处。\n收敛自检：若摘录红项与上一轮修补前重复，说明前轮修补未收敛或引入新矛盾，须回到规则出处从根因改，禁止整条重写后宣称已修。\n数值/公式自洽（强制）：改动涉及数字、公式、区间（积分、属性点、次数、时长、人数、阈值等）时，须核对改动处与该规则在全库其它引用处的常量一致（例：校准后灵觉 1→5 需 4 属性点=40 积分，而非 1 属性点）；改一处却新造数值矛盾视为未收敛，须回到规则出处统一后再写库。\n写库 upsert 按 entry_type+title / name 精确匹配：title/name 沿用原条目原名，禁止加「（审计修补版）」等后缀新建重复条目（双源漂移）；确需保留旧版参考时并入原条目段落或写入 meta_json。"
    } else {
        "要求：红灯与黄灯都须修（含审计摘录清单逐项中的红/黄；自拟五维红按黄灯级处理）；须消掉可定位证据，禁止口头「已修」；绿灯勿动。必须完整输出【本轮拟写入】…【拟写入结束】；禁止「本轮不写入 / 等确认后再写」。确认由编排层完成。修完后编排层将自动再审计。\n跨 entity 一致性（强制）：同一规则常同时存在于多个实体（如降维倍率写于 power_system 与 scene；首通/金手指权属写于 power_system、scene、conflict_seed）。修改任何规则前先用 db_query 定位该规则在其它实体的全部引用点并逐一同步一致，禁止只改审计点名处。\n收敛自检：若摘录红项与上一轮修补前重复，说明前轮修补未收敛或引入新矛盾，须回到规则出处从根因改，禁止整条重写后宣称已修。\n数值/公式自洽（强制）：改动涉及数字、公式、区间（积分、属性点、次数、时长、人数、阈值等）时，须核对改动处与该规则在全库其它引用处的常量一致（例：校准后灵觉 1→5 需 4 属性点=40 积分，而非 1 属性点）；改一处却新造数值矛盾视为未收敛，须回到规则出处统一后再写库。\n写库 upsert 按 entry_type+title / name 精确匹配：title/name 沿用原条目原名，禁止加「（审计修补版）」等后缀新建重复条目（双源漂移）；确需保留旧版参考时并入原条目段落或写入 meta_json。"
    };
    s.push_str(fix_rule);
    let _ = goal;
    s
}

fn fallback_item_task(item: &GoalPlanItem, is_audit: bool, is_revision: bool) -> String {
    let mut s = format!("【本项任务】\n本项必须完成：{}", item.title);
    if let Some(b) = item.brief.as_ref().map(|x| x.trim()).filter(|x| !x.is_empty()) {
        s.push_str(&format!("\n补充说明：{b}"));
    }
    if let Some(ch) = item.chapter_no {
        s.push_str(&format!("\n相关章号：第{ch}章"));
    }
    if is_audit {
        s.push_str(
            "\n验收口径：须按本项标题与补充说明做专项检查；禁止只做无关全局巡检后敷衍交差。",
        );
    } else {
        s.push_str("\n交付要求：本轮只推进本项交付物；勿偏离本项标题。");
        s.push_str(
            "\n写库要求：本轮必须输出完整【本轮拟写入】；禁止「讨论稿 / 本轮不写入 / 等确认后再写」。确认由编排层卡片完成。",
        );
        if is_revision {
            s.push_str(
                "\n修订项：须实质改写并落库，勿只复述旧审计黄灯。正文修订须覆盖写出新正文并拟写入；库中已有旧章正文不是完成条件。",
            );
        }
    }
    s
}

pub fn render_continuation_nudge(project_root: &Path, goal: &ThreadGoal) -> String {
    let ctx = json!({
        "objective": goal.objective,
        "body_chapter_limit": goal.body_chapter_limit_label(),
        "status": goal.status.as_str(),
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_continuation.jinja", &ctx) {
            return s;
        }
    }
    format!(
        "继续推进会话 Goal（勿缩小目标）：\n<objective>\n{}\n</objective>\n\
完成前请用证据自检；真正完成时调用 update_goal(status=complete)；\
同一阻塞连续多轮无法进展才 update_goal(status=blocked)。",
        goal.objective
    )
}

fn capability_list_csv() -> String {
    use crate::goal::capability::CAPABILITY_CATALOG;
    CAPABILITY_CATALOG
        .iter()
        .map(|m| m.id.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render_goal_plan_prompt(
    project_root: &Path,
    goal: &ThreadGoal,
    snapshot_summary: &str,
    max_items: u32,
) -> String {
    let ctx = json!({
        "objective": goal.objective,
        "snapshot_summary": snapshot_summary,
        "last_gap": goal.last_gap,
        "max_items": max_items,
        "capability_list": capability_list_csv(),
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_plan.jinja", &ctx) {
            return s;
        }
    }
    format!(
        "为 Goal 制定 checklist JSON（最多 {max_items} 项）。\n目标：{}\n库：{}\n缺口：{}\ncapability：{}",
        goal.objective,
        snapshot_summary,
        goal.last_gap,
        capability_list_csv()
    )
}

pub fn render_goal_verify_prompt(
    project_root: &Path,
    goal: &ThreadGoal,
    snapshot_summary: &str,
    max_items: u32,
) -> String {
    let caps = capability_list_csv();
    let ctx = json!({
        "objective": goal.objective,
        "checklist": goal.format_checklist(),
        "snapshot_summary": snapshot_summary,
        "max_items": max_items,
        "capability_list": caps,
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_verify.jinja", &ctx) {
            return s;
        }
    }
    format!(
        "验收 Goal 是否完成，输出 JSON decision（complete|continue|blocked）。\n\
         continue 时 new_items 须为对象数组（含 title、capability 字符串 id），禁止纯字符串元素；capability：{caps}。\n\
         目标：{}\n计划：{}\n库：{}",
        goal.objective,
        goal.format_checklist(),
        snapshot_summary
    )
}

/// 计划项完成裁判提示。
pub fn render_goal_item_done_prompt(
    project_root: &Path,
    goal: &ThreadGoal,
    item: &xujing_core::GoalPlanItem,
    snapshot_summary: &str,
    audit_excerpt: &str,
    commit_evidence: &str,
    max_judge_rounds: u32,
    audit_light: &str,
    audit_fix_rounds: u32,
    max_audit_fix_rounds: u32,
    auto_accept_audit_exhaust: bool,
) -> String {
    let ctx = json!({
        "objective": goal.objective,
        "item_id": item.id,
        "item_title": item.title,
        "item_capability": item.capability,
        "item_chapter_no": item.chapter_no,
        "judge_rounds": item.judge_rounds,
        "max_judge_rounds": max_judge_rounds.max(1),
        "checklist": goal.format_checklist(),
        "snapshot_summary": snapshot_summary,
        "audit_excerpt": audit_excerpt,
        "commit_evidence": commit_evidence,
        "audit_light": audit_light,
        "audit_fix_rounds": audit_fix_rounds,
        "max_audit_fix_rounds": max_audit_fix_rounds.max(1),
        "auto_accept_audit_exhaust": auto_accept_audit_exhaust,
        "goal_confirm_unattended": matches!(goal.confirm, xujing_core::GoalConfirm::Unattended),
        "is_audit_item": item.capability.contains("audit"),
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_item_done.jinja", &ctx) {
            return s;
        }
    }
    format!(
        "判断计划项是否完成，输出 JSON {{\"done\":bool,\"evidence\":\"…\",\"reason\":\"…\",\"retry\":bool}}。\n\
目标：{}\n项：[{}] {} ({})\n计划：{}\n库：{}\n审计灯色：{}\n修补轮次：{}/{}\nauto_accept={}\n审计摘录：{}\n写库证据：{}",
        goal.objective,
        item.id,
        item.title,
        item.capability,
        goal.format_checklist(),
        snapshot_summary,
        audit_light,
        audit_fix_rounds,
        max_audit_fix_rounds,
        auto_accept_audit_exhaust,
        audit_excerpt,
        commit_evidence
    )
}

/// `/goal-auto` 门闩代确认提示。
pub fn render_goal_gate_prompt(
    project_root: &Path,
    objective: &str,
    gate_header: &str,
    gate_question: &str,
    option_labels: &[(String, String)],
    context_summary: &str,
) -> String {
    let letters = ["a", "b", "c"];
    let options: Vec<serde_json::Value> = option_labels
        .iter()
        .enumerate()
        .take(3)
        .map(|(i, (label, desc))| {
            json!({
                "letter": letters.get(i).copied().unwrap_or("a"),
                "label": label,
                "description": desc,
            })
        })
        .collect();
    let ctx = json!({
        "objective": objective,
        "gate_header": gate_header,
        "gate_question": gate_question,
        "options": options,
        "context_summary": context_summary,
    });
    if let Ok(eng) = TemplateEngine::from_dir_cached(&templates_dir(project_root)) {
        if let Ok(s) = eng.render("goal_gate_judge.jinja", &ctx) {
            return s;
        }
    }
    let mut opts = String::new();
    for (i, (label, desc)) in option_labels.iter().enumerate().take(3) {
        let letter = letters.get(i).copied().unwrap_or("?");
        opts.push_str(&format!("{letter}. {label} — {desc}\n"));
    }
    format!(
        "Goal 代确认。输出 JSON {{\"choice\":\"a\",\"reason\":\"…\"}}。\n\
门闩：{gate_header}\n问题：{gate_question}\n选项：\n{opts}\n目标：{objective}\n上下文：{context_summary}"
    )
}

fn fallback_nudge(
    goal: &ThreadGoal,
    domain: NudgeDomain,
    chapter_no: Option<i64>,
    item: Option<&GoalPlanItem>,
) -> String {
    let task = item
        .map(|i| {
            fallback_item_task(
                i,
                i.capability.contains("audit"),
                goal_item_wants_revision(goal, i),
            )
        })
        .unwrap_or_default();
    let task_block = if task.is_empty() {
        String::new()
    } else {
        format!("\n\n{task}\n")
    };
    match domain {
        NudgeDomain::Worldbuild => format!(
            "【编排派发 · 建设定】{task_block}\n请继续推进建设定必做清单；一次只推一层；需要写库时输出【本轮拟写入】。"
        ),
        NudgeDomain::Outline => format!(
            "【编排派发 · 大纲】{task_block}\n请按 O1–O4 推进方向级纲领（细纲 O7 默认不推）；本项目标范围内一次交齐且每章写满。扩纲用 outline_* scopes，勿拉 chapters 全文。除非本项点名，勿调用 outline_audit；方向齐即可冻结开写。须完整【本轮拟写入】…【拟写入结束】。"
        ),
        NudgeDomain::OutlineFreeze => format!(
            "【编排派发 · 大纲冻结】{task_block}\n方向级纲领已齐即可冻结（outline status=frozen）；允许带着非致命洞；审计仅本项点名时做。写库前说明冻结理由。"
        ),
        NudgeDomain::Body => {
            let ch = chapter_no.unwrap_or(1);
            format!(
                "【编排派发 · 正文】{task_block}\nGoal 写项：写第{}章（正文主导）：技法→短卡→正文→完整拟写入闭合。禁止调用 body_audit、禁止同轮按审计回改、禁止贴出【审计】报告。上限章号 {}。",
                ch,
                goal.body_chapter_limit_label()
            )
        }
        NudgeDomain::Drive => {
            let ch = chapter_no.unwrap_or(1);
            format!(
                "【编排派发 · Drive 闭环】{task_block}\n请跑完第{ch}章 drive 闭环（细纲门闩→正文门闩→采纳写库）。未采纳禁止拟写入。"
            )
        }
        NudgeDomain::Maintain => format!(
            "【编排派发 · 维护】{task_block}\n请按 M0–M3 推进库维护：盘点/扫描后直接输出含 action（update/delete/merge）的【本轮拟写入】…【拟写入结束】并入库；确认由编排层门闩卡片完成，禁止只出审计报告/盘点结论而不落库。"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_core::{GoalConfirm, GoalPlanItem, ThreadGoal};

    fn sample_goal() -> ThreadGoal {
        let mut g = ThreadGoal::new_active("重新编排前三章", -1, GoalConfirm::Assist);
        g.items.push(GoalPlanItem {
            id: "1".into(),
            title: "审计前三章大纲网文结构".into(),
            capability: "outline.audit".into(),
            thread: Some("outline".into()),
            chapter_no: None,
            extract_kind: None,
            extract_source: None,
            max_chapters: None,
            brief: Some("仅前三章：五要素、第一爽点、起承转合；勿审终局".into()),
            status: Default::default(),
            evidence: String::new(),
            judge_rounds: 0,
        });
        g
    }

    #[test]
    fn audit_focus_prefers_brief() {
        let g = sample_goal();
        let item = &g.items[0];
        assert!(goal_item_audit_focus(item).contains("仅前三章"));
    }

    #[test]
    fn audit_focus_falls_back_to_title() {
        let g = sample_goal();
        let mut item = g.items[0].clone();
        item.brief = None;
        assert_eq!(goal_item_audit_focus(&item), "审计前三章大纲网文结构");
    }

    #[test]
    fn domain_nudge_includes_item_task_without_objective() {
        let g = sample_goal();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let nudge = render_domain_nudge(
            &root,
            &g,
            NudgeDomain::Outline,
            None,
            Some(&g.items[0]),
        );
        assert!(
            nudge.contains("审计前三章大纲网文结构"),
            "nudge missing item title: {nudge}"
        );
        assert!(
            nudge.contains("本项") || nudge.contains("本项任务"),
            "nudge missing task block: {nudge}"
        );
        assert!(
            !nudge.contains("总目标") && !nudge.contains(&g.objective),
            "domain nudge must not include goal objective: {nudge}"
        );
        assert!(
            !nudge.contains("确认档") && !nudge.contains("goal_confirm"),
            "domain nudge must not include confirm mode: {nudge}"
        );
    }

    #[test]
    fn item_task_brief_marks_audit_without_objective() {
        let g = sample_goal();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let brief = render_goal_item_task_brief(&root, &g, &g.items[0]);
        assert!(brief.contains("专项") || brief.contains("验收口径"));
        assert!(brief.contains("审计前三章大纲网文结构"));
        assert!(
            !brief.contains("总目标") && !brief.contains(&g.objective),
            "item task must not include goal objective: {brief}"
        );
    }

    #[test]
    fn item_done_prompt_includes_commit_evidence() {
        let g = sample_goal();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut item = g.items[0].clone();
        item.title = "依审计反馈修订前三章大纲".into();
        item.capability = "outline.progress".into();
        let prompt = render_goal_item_done_prompt(
            &root,
            &g,
            &item,
            "outline=reviewing",
            "",
            "计划项 [2] 已写入大纲：3 条变更\noutline_chapter#1 空号",
            2,
            "none",
            0,
            2,
            false,
        );
        assert!(
            prompt.contains("已写入大纲") || prompt.contains("写库证据") || prompt.contains("成功写库"),
            "missing commit evidence: {prompt}"
        );
        assert!(prompt.contains("优先") || prompt.contains("reviewing"));
    }

    #[test]
    fn revision_task_forbids_discussion_only() {
        let mut g = sample_goal();
        g.objective = "修订前三章大纲".into();
        g.items[0].title = "依审计反馈修订前三章大纲".into();
        g.items[0].capability = "outline.progress".into();
        g.items[0].brief = None;
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let brief = render_goal_item_task_brief(&root, &g, &g.items[0]);
        assert!(
            brief.contains("拟写入") || brief.contains("本轮不写入"),
            "missing write requirement: {brief}"
        );
    }

    #[test]
    fn body_nudge_forbids_inline_audit() {
        let mut g = sample_goal();
        g.items[0].title = "重写第二章".into();
        g.items[0].capability = "body.set_chapter".into();
        g.items[0].thread = Some("body".into());
        g.items[0].chapter_no = Some(2);
        g.items[0].brief = Some("覆盖旧版，从零重写".into());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let nudge = render_domain_nudge(
            &root,
            &g,
            NudgeDomain::Body,
            Some(2),
            Some(&g.items[0]),
        );
        assert!(
            nudge.contains("【编排派发 · 正文】"),
            "missing body dispatch marker: {nudge}"
        );
        assert!(
            !nudge.contains("必须调用 body_audit"),
            "Goal body write must not require inline body_audit: {nudge}"
        );
        assert!(
            nudge.contains("body_audit")
                && (nudge.contains("禁止调用") || nudge.contains("**禁止**调用")),
            "missing forbid body_audit: {nudge}"
        );
        assert!(
            nudge.contains("拟写入"),
            "missing write-back requirement: {nudge}"
        );
    }

    #[test]
    fn maintain_nudge_demands_write_block() {
        let mut g = sample_goal();
        g.objective = "清理世界库重复条目".into();
        g.items[0].title = "盘点并删除重复设定条目".into();
        g.items[0].capability = "maintain.scan".into();
        g.items[0].thread = Some("maintain".into());
        g.items[0].brief = Some("盘点后直接输出含 action:delete/update/merge 的拟写入块并入库".into());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let nudge = render_domain_nudge(
            &root,
            &g,
            NudgeDomain::Maintain,
            None,
            Some(&g.items[0]),
        );
        assert!(
            nudge.contains("【编排派发 · 维护】"),
            "missing maintain dispatch marker: {nudge}"
        );
        assert!(
            nudge.contains("拟写入") && nudge.contains("action"),
            "maintain nudge must demand write block with action: {nudge}"
        );
        assert!(
            nudge.contains("盘点并删除重复设定条目"),
            "nudge missing item title: {nudge}"
        );
        assert!(
            !nudge.contains(&g.objective),
            "maintain nudge must not include goal objective: {nudge}"
        );
    }
}
