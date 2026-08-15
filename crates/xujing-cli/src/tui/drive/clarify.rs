//! Drive 写章前效果澄清：铰链提问 / 【效果】草案 → 用户确认后才 GenBeats。
use super::*;
use xujing_agent::{extract_effect_draft, render_drive_clarify, render_drive_clarify_continue};

/// 用户原文是否像「确认效果、可以出细纲」。
pub(crate) fn looks_like_effect_confirm(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    // 过长更像补充说明，不当作纯确认
    if t.chars().count() > 40 {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    const KEYS: &[&str] = &[
        "确认",
        "可以了",
        "可以",
        "好了",
        "开始写",
        "开始",
        "出细纲",
        "写细纲",
        "ok",
        "okay",
        "yes",
        "y",
        "没问题",
        "就这样",
        "按这个",
        "按此",
    ];
    KEYS.iter().any(|k| {
        if k.is_ascii() && k.len() <= 3 {
            lower == *k || lower == format!("{k}!")
        } else if *k == "可以" {
            t == "可以" || t.starts_with("可以了") || t.starts_with("可以，") || t.starts_with("可以。")
        } else if *k == "开始" {
            t == "开始" || t.starts_with("开始写") || t.starts_with("开始吧")
        } else {
            t == *k || t.starts_with(k)
        }
    })
}

/// 将 effect_draft 并入 brief；返回锁定后的 brief。无草案时返回 None。
pub(crate) fn lock_effect_into_brief(drive: &mut DriveRuntime) -> Option<String> {
    let effect = drive.effect_draft.trim();
    if effect.is_empty() {
        return None;
    }
    let original = drive.brief.trim();
    let locked = if original.is_empty()
        || original == format!("写第{}章", drive.chapter_no)
        || effect.contains(original)
    {
        effect.to_string()
    } else {
        format!("【用户初始要求】\n{original}\n\n{effect}")
    };
    drive.brief = locked.clone();
    Some(locked)
}

/// 人手路径启动澄清；无人值守直接细纲。
pub(crate) fn launch_drive_generation(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let unattended = goal_unattended(params);
    let (chapter_no, brief) = params
        .session_meta
        .drive
        .as_ref()
        .map(|d| (d.chapter_no, d.brief.clone()))
        .unwrap_or((0, String::new()));
    if unattended {
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::GenBeats;
        }
        persist_drive_runtime(params);
        let nudge = render_drive_beats_gen(&params.project_root, chapter_no, &brief);
        lines.push(sys(format!(
            "Drive · 第{chapter_no}章 · 无人值守跳过效果澄清 · 生成细纲…"
        )));
        start_generation(
            nudge,
            ui_mode,
            lines,
            turn,
            params,
            tools,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::Clarify;
        d.effect_draft.clear();
    }
    persist_drive_runtime(params);
    let nudge = render_drive_clarify(&params.project_root, chapter_no, &brief);
    lines.push(sys(format!(
        "Drive · 第{chapter_no}章 · 先确认本章效果（确认前不出细纲）…"
    )));
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

/// 把【效果】锁进 brief 并启动细纲生成。
pub(crate) fn lock_effect_and_start_beats(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let (chapter_no, locked_brief) = {
        let Some(d) = params.session_meta.drive.as_mut() else {
            lines.push(err("Drive 状态丢失"));
            return;
        };
        let Some(locked) = lock_effect_into_brief(d) else {
            d.stage = DriveStage::WaitingClarify;
            persist_drive_runtime(params);
            lines.push(sys(
                "尚无【效果】草案。请先补充本章效果，或等下一轮澄清产出草案后再确认。",
            ));
            return;
        };
        d.stage = DriveStage::GenBeats;
        (d.chapter_no, locked)
    };
    persist_drive_runtime(params);
    let nudge = render_drive_beats_gen(&params.project_root, chapter_no, &locked_brief);
    lines.push(sys(format!(
        "Drive · 第{chapter_no}章 · 效果已确认 · 生成细纲（草稿不入库）…"
    )));
    start_generation(
        nudge,
        ui_mode,
        lines,
        turn,
        params,
        tools,
        gen_tx,
        follow_bottom,
    );
}

pub(crate) fn show_drive_clarify_gate(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    lines.push(sys(
        "Drive 效果草案已就绪。请选择：继续说明 / 确认并出细纲。",
    ));
    enter_or_llm_gate(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        yes_no_request(
            "drive_clarify",
            "效果确认",
            "本章效果是否按草案执行？",
            "确认并出细纲",
            "锁定效果，进入细纲→审计→正文闭环",
            "继续说明",
            "输入补充或修改意见后再澄清",
        ),
        UserInputPurpose::DriveClarifyGate,
    );
}

pub(crate) fn handle_drive_clarify_gate(
    resp: &UserInputResponse,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let label = resp.selected_label("drive_clarify").unwrap_or("");
    if label.contains("确认") {
        lock_effect_and_start_beats(
            params,
            ui_mode,
            lines,
            turn,
            tools,
            gen_tx,
            follow_bottom,
        );
        return;
    }
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::WaitingClarify;
    }
    persist_drive_runtime(params);
    lines.push(sys("请输入效果补充或修改意见后发送。"));
}

/// Clarify 轮结束后：有【效果】则开门闩；否则等待用户补充。
pub(crate) fn handle_clarify_after_turn(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    narrative: &str,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) -> bool {
    let Some(drive) = params.session_meta.drive.as_mut() else {
        return false;
    };
    if !matches!(drive.stage, DriveStage::Clarify) {
        return false;
    }
    let draft = extract_effect_draft(narrative);
    if !draft.trim().is_empty() {
        drive.effect_draft = draft;
        persist_drive_runtime(params);
        show_drive_clarify_gate(params, ui_mode, lines, gen_tx, follow_bottom);
        return true;
    }
    drive.stage = DriveStage::WaitingClarify;
    persist_drive_runtime(params);
    lines.push(sys(
        "请回答上方铰链，或补充本章效果后发送；说「确认」且已有【效果】草案后才会出细纲。",
    ));
    true
}

/// WaitingClarify：口头确认 → 返回细纲 nudge；否则续轮澄清模板。
/// 口头确认但无草案时返回空串提示（调用方仍会送入生成，故改返回 continue 让模型再问）。
pub(crate) fn rewrite_waiting_clarify_user_text(
    params: &mut RunParams,
    text: String,
) -> Option<String> {
    let drive = params.session_meta.drive.as_ref()?;
    if !matches!(drive.stage, DriveStage::WaitingClarify) {
        return None;
    }
    let chapter_no = drive.chapter_no;
    let brief = drive.brief.clone();
    let effect_draft = drive.effect_draft.clone();
    if looks_like_effect_confirm(&text) {
        if let Some(d) = params.session_meta.drive.as_mut() {
            if let Some(locked) = lock_effect_into_brief(d) {
                d.stage = DriveStage::GenBeats;
                persist_drive_runtime(params);
                return Some(render_drive_beats_gen(
                    &params.project_root,
                    chapter_no,
                    &locked,
                ));
            }
        }
        // 无草案：当作补充续轮，提示用户先给效果
        if let Some(d) = params.session_meta.drive.as_mut() {
            d.stage = DriveStage::Clarify;
        }
        persist_drive_runtime(params);
        return Some(render_drive_clarify_continue(
            &params.project_root,
            chapter_no,
            &brief,
            &effect_draft,
            "用户说确认，但尚无【效果】草案。请根据已有对话补出完整【效果】块，或继续铰链提问。",
        ));
    }
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::Clarify;
    }
    persist_drive_runtime(params);
    Some(render_drive_clarify_continue(
        &params.project_root,
        chapter_no,
        &brief,
        &effect_draft,
        &text,
    ))
}
