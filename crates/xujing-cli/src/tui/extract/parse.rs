//! extract sub-module
use super::*;

pub(crate) fn handle_extract_done(
    full: WritingStyleExtractResult,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    handle_extract_done_with_round(
        full, 0, ui_mode, lines, turn, params, tools, gen_tx, follow_bottom,
    );
}

pub(crate) fn handle_extract_done_with_round(
    full: WritingStyleExtractResult,
    round: u32,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    _turn: &mut u32,
    params: &mut RunParams,
    _tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let kind_label = full.pending.kind.label();
    let is_style = matches!(full.pending.kind, CraftExtractKind::WritingStyle);
    let summary = audit_report_summary_for(&full.audit, kind_label, is_style);
    push_audit_summary_lines(lines, &summary, full.audit.suggest_pass);

    if goal_unattended(params) {
        if full.audit.suggest_pass {
            lines.push(sys(format!(
                "Goal · {}提取通过，代确认是否入库…",
                kind_label
            )));
            let summary = craft_diff_summary(&full.pending);
            lines.push(sys(summary));
            let req = choice3_request(
                "craft",
                "技法",
                "是否将候选技法写入技法库？",
                "提交(推荐)",
                "确认入库",
                "丢弃候选",
                "不写入技法库",
                "暂停 Goal",
                "丢弃候选并暂停编排",
            );
            enter_or_llm_gate(
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
                req,
                UserInputPurpose::CraftConfirm {
                    pending: full.pending,
                    run_dir: full.run_dir,
                },
            );
            return;
        }
        // 修订轮用尽仍未过：暂停 Goal
        if round >= MAX_AUDIT_REVISE_ROUNDS {
            lines.push(sys(format!(
                "Goal 暂停推进：{}审计未过且修订轮用尽。可 /goal resume。",
                kind_label
            )));
            if let Some(g) = params.session_meta.goal.as_mut() {
                g.block_reason = format!("{}审计未过", kind_label);
            }
            sync_shared_goal_from_meta(params);
            persist_goal(params);
            return;
        }
        lines.push(sys(format!(
            "Goal · {}审计未过，自动修订（第 {} 轮）…",
            kind_label,
            round + 1
        )));
        spawn_style_revise(
            params,
            ui_mode,
            lines,
            gen_tx,
            full.pending,
            full.profile,
            full.audit,
            round + 1,
            full.sample_chapter_title,
            full.sample_chapter_text,
            full.run_dir,
        );
        return;
    }

    lines.push(sys(format!("{}提取完成，进入审计确认", kind_label)));
    enter_style_audit_card(
        ui_mode,
        lines,
        params,
        gen_tx,
        follow_bottom,
        full.pending,
        full.profile,
        full.audit,
        round,
        full.sample_chapter_title,
        full.sample_chapter_text,
        full.run_dir,
    );
}

#[allow(dead_code)]
pub(crate) fn auto_commit_extract_and_continue(
    mut full: WritingStyleExtractResult,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    params: &mut RunParams,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let kind = full.pending.kind;
    match do_commit_crafts(params, &mut full.pending) {
        Ok(msg) => {
            if let Some(ref dir) = full.run_dir {
                let _ = mark_stage(dir, ExtractStage::Done);
            }
            lines.push(sys(msg));
            mark_goal_extract_kind_done(params, kind);
            maybe_continue_goal(ui_mode, lines, turn, params, tools, gen_tx, follow_bottom);
        }
        Err(e) => {
            lines.push(err(e));
            lines.push(sys("Goal 暂停推进：自动入库失败。可 /goal resume。"));
        }
    }
}
pub(crate) fn parse_extract_run_args(
    rest: &str,
) -> Result<
    (
        CraftExtractKind,
        String,
        Option<ExtractSlice>,
        Option<ExtractSlice>,
        Option<String>,
    ),
    String,
> {
    let (rest, max_chunks, max_chapters, brief, imply_custom) =
        strip_extract_max_chunks(rest.trim())?;
    if rest.is_empty() {
        let kind = if imply_custom {
            CraftExtractKind::Custom
        } else {
            CraftExtractKind::WritingStyle
        };
        return Ok((kind, String::new(), max_chunks, max_chapters, brief));
    }
    let mut parts = rest.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let second = parts.next().unwrap_or("").trim();
    // 与 CraftExtractKind::parse 对齐（含 paragraph_effect/pe/段效 等），避免硬编码白名单漏 kind。
    let looks_like_kind = !first.is_empty()
        && !first.contains('/')
        && !first.contains('\\')
        && !first.contains('.')
        && CraftExtractKind::parse(first).is_some();
    if looks_like_kind {
        let kind = CraftExtractKind::parse(first).unwrap_or(CraftExtractKind::WritingStyle);
        Ok((kind, second.to_string(), max_chunks, max_chapters, brief))
    } else if imply_custom {
        Ok((
            CraftExtractKind::Custom,
            rest.to_string(),
            max_chunks,
            max_chapters,
            brief,
        ))
    } else {
        Ok((
            CraftExtractKind::WritingStyle,
            rest.to_string(),
            max_chunks,
            max_chapters,
            brief,
        ))
    }
}

pub(crate) fn parse_extract_reverse_args(
    rest: &str,
) -> Result<
    (
        ReverseKind,
        String,
        Option<ExtractSlice>,
        Option<ExtractSlice>,
        Option<String>,
    ),
    String,
> {
    let (rest, max_chunks, max_chapters, brief, imply_custom) =
        strip_extract_max_chunks(rest.trim())?;
    if rest.is_empty() {
        let kind = if imply_custom {
            ReverseKind::Custom
        } else {
            ReverseKind::WritingStyle
        };
        return Ok((kind, String::new(), max_chunks, max_chapters, brief));
    }
    let mut parts = rest.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let second = parts.next().unwrap_or("").trim();
    let looks_like_kind = !first.contains('/')
        && !first.contains('\\')
        && !first.contains('.')
        && ReverseKind::parse(first).is_some();
    if looks_like_kind {
        let kind = ReverseKind::parse(first).unwrap_or(ReverseKind::WritingStyle);
        Ok((kind, second.to_string(), max_chunks, max_chapters, brief))
    } else if imply_custom {
        Ok((
            ReverseKind::Custom,
            rest.to_string(),
            max_chunks,
            max_chapters,
            brief,
        ))
    } else {
        Ok((
            ReverseKind::WritingStyle,
            rest.to_string(),
            max_chunks,
            max_chapters,
            brief,
        ))
    }
}

/// 从参数中剥离 `--chunks=` / `--chapters=` / `--brief "…"` / `--custom=…`（支持引号与范围）。
/// 返回 `(剩余参数, chunks, chapters, brief, imply_custom_kind)`；`--brief` 优先于 `--custom`。
pub(crate) fn strip_extract_max_chunks(
    rest: &str,
) -> Result<
    (
        String,
        Option<ExtractSlice>,
        Option<ExtractSlice>,
        Option<String>,
        bool,
    ),
    String,
> {
    let mut max_chunks = None;
    let mut max_chapters = None;
    let mut brief_flag = None;
    let mut custom_flag = None;
    let mut kept = Vec::new();
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let (token, next) = read_extract_token(&chars, i);
        i = next;
        if token.is_empty() {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if let Some(raw) = lower
            .strip_prefix("--chunks=")
            .or_else(|| lower.strip_prefix("--chunk="))
        {
            // 保留原始大小写无关；范围数字无大小写
            let raw = token
                .split_once('=')
                .map(|(_, v)| v)
                .unwrap_or(raw);
            max_chunks = Some(parse_extract_slice_flag("--chunks", raw)?);
            continue;
        }
        if let Some(raw) = lower
            .strip_prefix("--chapters=")
            .or_else(|| lower.strip_prefix("--chapter="))
        {
            let raw = token
                .split_once('=')
                .map(|(_, v)| v)
                .unwrap_or(raw);
            max_chapters = Some(parse_extract_slice_flag("--chapters", raw)?);
            continue;
        }
        if lower == "--brief" || lower == "--custom" {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() {
                let (val, next) = read_extract_token(&chars, i);
                i = next;
                if !val.is_empty() {
                    if lower == "--brief" {
                        brief_flag = Some(val);
                    } else {
                        custom_flag = Some(val);
                    }
                }
            }
            continue;
        }
        if let Some(eq) = token.find('=') {
            let (key, val) = token.split_at(eq);
            if key.eq_ignore_ascii_case("--brief") {
                let v = val.trim_start_matches('=');
                if !v.is_empty() {
                    brief_flag = Some(unquote_extract(v));
                }
                continue;
            }
            if key.eq_ignore_ascii_case("--custom") {
                let v = val.trim_start_matches('=');
                if !v.is_empty() {
                    custom_flag = Some(unquote_extract(v));
                }
                continue;
            }
        }
        kept.push(token);
    }
    let imply_custom = custom_flag.is_some();
    let brief = brief_flag.or(custom_flag);
    Ok((
        kept.join(" "),
        max_chunks,
        max_chapters,
        brief,
        imply_custom,
    ))
}

pub(crate) fn parse_extract_slice_flag(flag: &str, raw: &str) -> Result<ExtractSlice, String> {
    ExtractSlice::parse(raw).ok_or_else(|| {
        format!(
            "{flag} 无效：`{raw}`。支持 N（前 N）、A-B / A..B（闭区间）、A- / A..（到末尾）；须 ≥1 且 from≤to"
        )
    })
}

pub(crate) fn extract_slice_limit_note(
    max_chapters: Option<ExtractSlice>,
    max_chunks: Option<ExtractSlice>,
    chunks_per_chapter: bool,
) -> String {
    let mut note = String::new();
    if let Some(s) = max_chapters {
        note.push_str(&format!("，限{}", s.display("章")));
    }
    if let Some(s) = max_chunks {
        if chunks_per_chapter {
            note.push_str(&format!("，每章限{}", s.display("段")));
        } else {
            note.push_str(&format!("，限{}", s.display("段")));
        }
    }
    note
}

pub(crate) fn read_extract_token(chars: &[char], start: usize) -> (String, usize) {
    if start >= chars.len() {
        return (String::new(), start);
    }
    let quote = chars[start];
    if quote == '"' || quote == '\'' {
        let mut out = String::new();
        let mut i = start + 1;
        while i < chars.len() {
            if chars[i] == quote {
                return (out, i + 1);
            }
            if chars[i] == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            out.push(chars[i]);
            i += 1;
        }
        return (out, i);
    }
    let mut i = start;
    while i < chars.len() && !chars[i].is_whitespace() {
        i += 1;
    }
    (chars[start..i].iter().collect(), i)
}

pub(crate) fn unquote_extract(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}
