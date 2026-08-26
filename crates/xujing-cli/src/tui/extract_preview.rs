//! 提取进度预览：按域隔离尾窗与思维链（不计 render.rs 硬顶）。
use super::*;

pub(crate) fn progress_stage_label(p: &ExtractProgress) -> Option<String> {
    Some(match p {
        ExtractProgress::Chunked {
            chapters,
            chunks,
            extract_unit,
        } => match extract_unit {
            Some(xujing_craft::ExtractUnitMode::Chapter) => {
                format!("提取 · 已按章拆分 {chapters} 章")
            }
            Some(xujing_craft::ExtractUnitMode::TokenChunk) => {
                format!("提取 · 已按 token 装箱 {chunks} 段")
            }
            None => {
                if *chapters == 0 {
                    format!("提取 · 已切分 {chunks} 段")
                } else if chapters == chunks {
                    format!("提取 · 已按章拆分 {chapters} 章 → {chunks} 段")
                } else {
                    format!("提取 · 已按章拆分 {chapters} 章 → 装箱 {chunks} 段")
                }
            }
        },
        ExtractProgress::Analyzing { index, total } => {
            format!("提取 · 分析 {index}/{total}")
        }
        ExtractProgress::Merging => "提取 · 汇总档案".into(),
        ExtractProgress::AuditingOutline => "审计 · 抽取细纲/抽样".into(),
        ExtractProgress::AuditingGenerate => "审计 · 生成/仿写".into(),
        ExtractProgress::AuditingScore => "审计 · 评分".into(),
        ExtractProgress::Revising => "审计 · 修订档案".into(),
        ExtractProgress::Stage { label } => label.clone(),
        ExtractProgress::LlmDelta { .. }
        | ExtractProgress::Thinking { .. }
        | ExtractProgress::ReasoningDelta { .. } => return None,
    })
}

pub(crate) fn thinking_dots(frame: u8) -> &'static str {
    match frame % 4 {
        0 => "·",
        1 => "··",
        2 => "···",
        _ => "····",
    }
}

pub(crate) fn refresh_thinking_line(lines: &mut Vec<ChatLine>, frame: u8) {
    let text = format!("思考中 {}", thinking_dots(frame));
    refresh_activity_status_line(lines, &text);
}

/// 生成/审计紧凑模式：主聊仅保留一条活动状态行（原地 `set_text`）。
pub(crate) fn refresh_activity_status_line(lines: &mut Vec<ChatLine>, text: &str) {
    if let Some(idx) = lines.iter().rposition(|l| matches!(l.kind, LineKind::Thinking)) {
        lines[idx].set_text(text.to_string());
        return;
    }
    lines.retain(|l| !matches!(l.kind, LineKind::Thinking));
    lines.push(ChatLine::new(LineKind::Thinking, text.to_string()));
}

pub(crate) fn clear_activity_status_line(lines: &mut Vec<ChatLine>) {
    lines.retain(|l| !matches!(l.kind, LineKind::Thinking));
}

/// `UiMode::Generating` 动画 tick：在已有阶段文案后追加动效点。
/// 正文已开始流式且状态行已清时不重建，避免状态行插到正文下方闪烁。
pub(crate) fn tick_generating_activity(lines: &mut Vec<ChatLine>, preview: &ExtractPreviewState, frame: u8) {
    let has_status = lines.iter().any(|l| matches!(l.kind, LineKind::Thinking));
    if !has_status && current_turn_narrative_idx(lines).is_some() {
        return;
    }
    let base = preview
        .focused()
        .map(|b| b.stage.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Agent · 生成中");
    refresh_activity_status_line(lines, &format!("{base} {}", thinking_dots(frame)));
}

fn touch_domain_stage(preview: &mut ExtractPreviewState, stage: &str, thinking: bool) {
    let key = extract_progress_domain_key(stage);
    let entry = preview
        .by_domain
        .entry(key.clone())
        .or_insert_with(|| ExtractPreviewBuf {
            stage: stage.to_string(),
            acc: String::new(),
            thinking,
            think_frame: 0,
        });
    if entry.stage != stage {
        entry.stage = stage.to_string();
    }
    entry.thinking = thinking;
    preview.focus = Some(key);
}

pub(crate) fn tick_extract_thinking(lines: &mut Vec<ChatLine>, preview: &mut ExtractPreviewState) {
    if preview.is_empty() {
        return;
    }
    let Some(buf) = preview.focused_mut() else {
        return;
    };
    if !buf.thinking || !buf.acc.is_empty() {
        return;
    }
    buf.think_frame = buf.think_frame.wrapping_add(1);
    refresh_thinking_line(lines, buf.think_frame);
}

fn refresh_parallel_status_line(lines: &mut Vec<ChatLine>, preview: &ExtractPreviewState) {
    if preview.by_domain.len() < 2 {
        return;
    }
    let mut parts: Vec<String> = preview
        .by_domain
        .iter()
        .map(|(k, b)| {
            let short = b.stage.rsplit(" · ").next().unwrap_or(b.stage.as_str());
            format!("{k}:{short}")
        })
        .collect();
    parts.sort();
    let text = format!("【并行】{}", parts.join(" · "));
    if let Some(i) = lines.iter().position(|l| {
        matches!(l.kind, LineKind::ExtractStage) && l.text.starts_with("【并行】")
    }) {
        lines[i].set_text(text);
    } else {
        lines.push(ChatLine::new(LineKind::ExtractStage, text));
    }
}

fn ensure_domain_buf(
    lines: &mut Vec<ChatLine>,
    preview: &mut ExtractPreviewState,
    stage: &str,
    thinking: bool,
    compact: bool,
) {
    let key = extract_progress_domain_key(stage);
    let switching = preview.focus.as_ref().map(|f| f != &key).unwrap_or(false);
    if switching {
        lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
    }

    let same_focus = preview.focus.as_deref() == Some(key.as_str());
    let (stage_changed, had_acc) = preview
        .by_domain
        .get(&key)
        .map(|b| (b.stage != stage, !b.acc.is_empty()))
        .unwrap_or((true, false));

    if stage_changed && had_acc && same_focus {
        if let Some(buf) = preview.by_domain.get(&key) {
            let display = pretty_extract_tail(&buf.acc, 10);
            refresh_extract_preview_lines(lines, &display);
        }
        if let Some(buf) = preview.by_domain.get_mut(&key) {
            buf.acc.clear();
        }
    }

    let is_new = !preview.by_domain.contains_key(&key);
    let entry = preview.by_domain.entry(key.clone()).or_insert_with(|| {
        ExtractPreviewBuf {
            stage: stage.to_string(),
            acc: String::new(),
            thinking,
            think_frame: 0,
        }
    });
    if stage_changed || is_new {
        entry.stage = stage.to_string();
        entry.thinking = thinking;
        entry.think_frame = 0;
        if compact {
            refresh_activity_status_line(lines, stage);
        } else {
            let dup = lines
                .last()
                .map(|l| matches!(l.kind, LineKind::ExtractStage) && l.text == stage)
                .unwrap_or(false);
            if !dup && !stage.starts_with("【并行】") {
                lines.push(ChatLine::new(LineKind::ExtractStage, stage.to_string()));
            }
        }
    }
    preview.focus = Some(key);
}

fn touch_domain_buf(preview: &mut ExtractPreviewState, stage: &str) {
    let key = extract_progress_domain_key(stage);
    let entry = preview.by_domain.entry(key).or_insert_with(|| ExtractPreviewBuf {
        stage: stage.to_string(),
        acc: String::new(),
        thinking: true,
        think_frame: 0,
    });
    if entry.stage != stage {
        entry.stage = stage.to_string();
    }
}

pub(crate) fn apply_extract_progress(
    lines: &mut Vec<ChatLine>,
    preview: &mut ExtractPreviewState,
    thinking: &mut ThinkingPanel,
    progress: ExtractProgress,
    compact: bool,
) {
    match progress {
        ExtractProgress::ReasoningDelta { stage, text } => {
            let key = extract_progress_domain_key(&stage);
            let is_focus = preview.focus.as_deref() == Some(key.as_str()) || preview.focus.is_none();
            if is_focus {
                if compact {
                    touch_domain_stage(preview, &stage, true);
                    if thinking.stream_to_chat {
                        if let Some(buf) = preview.focused_mut() {
                            buf.thinking = true;
                            buf.stage = format!("思维链 · {stage}");
                        }
                        refresh_activity_status_line(
                            lines,
                            preview.focused().map(|b| b.stage.as_str()).unwrap_or(&stage),
                        );
                    }
                } else {
                    ensure_domain_buf(lines, preview, &stage, true, false);
                }
            } else {
                touch_domain_buf(preview, &stage);
            }
            thinking.append_domain(&key, &text);
            // 思维链正文只进侧栏；主聊最多一行动效（不写 ExtractPreview 墙）
            if !compact && is_focus && thinking.stream_to_chat {
                if let Some(buf) = preview.focused_mut() {
                    buf.thinking = true;
                    buf.stage = format!("思维链 · {stage}");
                }
                // 高频 delta 下不动 think_frame，交给 100ms tick 推进动画
                refresh_thinking_line(lines, preview
                    .focused()
                    .map(|b| b.think_frame)
                    .unwrap_or(0));
            }
            if !compact {
                refresh_parallel_status_line(lines, preview);
            }
        }
        ExtractProgress::Thinking { stage } => {
            if compact {
                touch_domain_stage(preview, &stage, true);
                if let Some(buf) = preview.focused_mut() {
                    if buf.acc.is_empty() && thinking.stream_to_chat {
                        buf.thinking = true;
                    }
                }
                refresh_activity_status_line(lines, &stage);
            } else {
                ensure_domain_buf(lines, preview, &stage, true, false);
                if let Some(buf) = preview.focused_mut() {
                    if buf.acc.is_empty() && thinking.stream_to_chat {
                        buf.thinking = true;
                    }
                }
                if let Some(buf) = preview.focused() {
                    let key = extract_progress_domain_key(&stage);
                    if buf.thinking && buf.acc.is_empty() && thinking.domain_text(&key).is_empty() {
                        refresh_thinking_line(lines, buf.think_frame);
                    }
                }
                refresh_parallel_status_line(lines, preview);
            }
        }
        ExtractProgress::LlmDelta { stage, text } => {
            thinking.stop_chat_stream();
            if compact {
                touch_domain_stage(preview, &stage, false);
                if let Some(buf) = preview.focused_mut() {
                    buf.thinking = false;
                    buf.acc.push_str(&text);
                }
                refresh_activity_status_line(lines, &stage);
            } else {
                ensure_domain_buf(lines, preview, &stage, false, false);
                if let Some(buf) = preview.focused_mut() {
                    buf.thinking = false;
                    buf.acc.push_str(&text);
                }
                lines.retain(|l| !matches!(l.kind, LineKind::Thinking));
                if let Some(buf) = preview.focused() {
                    refresh_extract_preview_lines(lines, &buf.acc);
                }
                refresh_parallel_status_line(lines, preview);
            }
        }
        other => {
            if let Some(label) = progress_stage_label(&other) {
                let key = extract_progress_domain_key(&label);
                let same_domain = preview.focus.as_deref() == Some(key.as_str());
                if same_domain && !compact {
                    finalize_extract_preview_inner(lines, preview);
                    lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
                    thinking.clear_domain(&key);
                }
                let waiting_llm = !matches!(other, ExtractProgress::Chunked { .. });
                if compact {
                    touch_domain_stage(preview, &label, waiting_llm);
                    if let Some(buf) = preview.by_domain.get_mut(&key) {
                        buf.acc.clear();
                        buf.thinking = waiting_llm;
                        buf.think_frame = 0;
                    }
                    refresh_activity_status_line(lines, &label);
                } else {
                    ensure_domain_buf(lines, preview, &label, waiting_llm, false);
                    if let Some(buf) = preview.by_domain.get_mut(&key) {
                        buf.acc.clear();
                        buf.thinking = waiting_llm;
                        buf.think_frame = 0;
                        buf.stage = label;
                    }
                    if waiting_llm && preview.focus.as_deref() == Some(key.as_str()) {
                        refresh_thinking_line(lines, preview
                            .focused()
                            .map(|b| b.think_frame)
                            .unwrap_or(0));
                    }
                    refresh_parallel_status_line(lines, preview);
                }
            }
        }
    }
}

pub(crate) fn finalize_extract_preview(lines: &mut Vec<ChatLine>, preview: &mut ExtractPreviewState) {
    clear_activity_status_line(lines);
    finalize_extract_preview_inner(lines, preview);
    preview.clear();
}

pub(crate) fn finalize_extract_preview_inner(
    lines: &mut Vec<ChatLine>,
    preview: &mut ExtractPreviewState,
) {
    // 动效状态行不保留到终态（含 Esc 中断等 acc 为空的路径）
    lines.retain(|l| !matches!(l.kind, LineKind::Thinking));
    if preview.is_empty() {
        return;
    }
    let Some(buf) = preview.focused() else {
        return;
    };
    if buf.acc.trim().is_empty() {
        return;
    }
    let display = pretty_extract_tail(&buf.acc, 10);
    refresh_extract_preview_lines(lines, &display);
}

pub(crate) fn refresh_extract_preview_lines(lines: &mut Vec<ChatLine>, acc: &str) {
    lines.retain(|l| !matches!(l.kind, LineKind::ExtractPreview));
    for line in extract_tail_lines(acc, 10) {
        lines.push(ChatLine::new(LineKind::ExtractPreview, line));
    }
}

pub(crate) fn extract_tail_lines(text: &str, max_lines: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..]
        .iter()
        .map(|s| {
            let t = s.trim_end();
            if t.chars().count() > 120 {
                format!("{}…", t.chars().take(119).collect::<String>())
            } else {
                t.to_string()
            }
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// 若整段可解析为 JSON，pretty 后再取尾 10 行；否则原样取尾。
pub(crate) fn pretty_extract_tail(raw: &str, max_lines: usize) -> String {
    let trimmed = raw.trim();
    let pretty = if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| trimmed.to_string())
    } else {
        let start = trimmed.find(['{', '[']).unwrap_or(0);
        let slice = &trimmed[start..];
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(slice) {
            serde_json::to_string_pretty(&v).unwrap_or_else(|_| trimmed.to_string())
        } else {
            trimmed.to_string()
        }
    };
    extract_tail_lines(&pretty, max_lines).join("\n")
}
