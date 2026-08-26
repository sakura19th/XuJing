//! history/save/gc/extract slash
use super::*;

/// 匹配本族 slash 则处理并返回 true；未匹配返回 false。
pub(crate) async fn handle_slash_extract_gc(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    ui_mode: &mut UiMode,
    follow_bottom: &mut bool,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
) -> bool {
    if let Some(arg) = message.strip_prefix("__HISTORY__") {
        let n: usize = arg.trim().parse().unwrap_or(10);
        match params.session_store.load(&params.session_meta.id) {
            Ok((_, events)) => {
                let start = events.len().saturating_sub(n);
                for ev in &events[start..] {
                    lines.push(event_to_line(ev));
                }
                if events.is_empty() {
                    lines.push(sys("transcript 为空。"));
                }
            }
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }

    if message.starts_with("__SAVE__") {
        params.session_meta.turn_count = *turn;
        if params.session_meta.goal.is_some() {
            sync_meta_from_shared_goal(params);
            sync_goal_runtime_into_meta(params);
            sync_shared_goal_from_meta(params);
        }
        match params.session_store.save_meta(&params.session_meta) {
            Ok(()) => lines.push(sys("会话元数据已保存。")),
            Err(e) => lines.push(err(e.to_string())),
        }
        return true;
    }

    if let Some(rest) = message.strip_prefix("__GC__") {
        if !matches!(ui_mode, UiMode::Idle) {
            lines.push(err("请在空闲时提取（生成中或待确认状态下不可 /gc）。"));
            return true;
        }
        if rest == "list" {
            match list_gc_summary(params) {
                Ok(s) => lines.push(sys(s)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if rest == "runs" {
            match list_gc_runs_summary(params) {
                Ok(s) => lines.push(sys(s)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if let Some(run_id) = rest.strip_prefix("resume__") {
            start_gc_resume(run_id, ui_mode, lines, params, gen_tx, follow_bottom);
            return true;
        }
        let Some(run_args) = rest.strip_prefix("run__") else {
            lines.push(err(
                "用法：/gc | /gc run [pe|co|wv|cc|sd|vo|ws|fh|pl|all] [文件] [--chapter[=N|A-B]|--chunk[=N|A-B]] [--sequential|--parallel] | /gc runs | /gc resume [run]\n--chapter 按章；--chunk 按 [extractor].chunk_tokens 装箱；有 = 再读范围。all 默认 chunk、点名主角+4、按箱对齐并行（[extractor].max_parallel，不切窗）；--sequential 同箱串行。别名 /global-crafts",
            ));
            return true;
        };
        let (target, file_part, extract_unit, max_chunks, max_chapters, focus_character, parallel) =
            match parse_gc_run_args(run_args) {
            Ok(v) => v,
            Err(e) => {
                lines.push(err(e));
                return true;
            }
        };
        let extractor_root = match extractor_root_of(params) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e));
                return true;
            }
        };
        let path = match resolve_extract_target(&extractor_root, &file_part) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e.replace("/extract run", "/gc run")));
                return true;
            }
        };
        match target {
            GcRunTarget::All => {
                start_global_all_extract(
                    path,
                    extract_unit,
                    max_chunks,
                    max_chapters,
                    focus_character,
                    parallel,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
            }
            GcRunTarget::Domain(kind) => {
                if parallel {
                    lines.push(sys(
                        "提示：--parallel 仅对 /gc run all 生效；单域提取忽略该旗标。",
                    ));
                }
                start_global_domain_extract(
                    kind,
                    path,
                    extract_unit,
                    max_chunks,
                    max_chapters,
                    focus_character,
                    ui_mode,
                    lines,
                    params,
                    gen_tx,
                    follow_bottom,
                );
            }
        }
        return true;
    }

    if let Some(rest) = message.strip_prefix("__EXTRACT__") {
        if !matches!(ui_mode, UiMode::Idle) {
            lines.push(err("请在空闲时提取（生成中或待确认状态下不可 /extract）。"));
            return true;
        }
        if rest == "list" {
            match list_extractor_summary(params) {
                Ok(s) => lines.push(sys(s)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if rest == "runs" {
            match list_extractor_runs_summary(params) {
                Ok(s) => lines.push(sys(s)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if let Some(run_id) = rest.strip_prefix("resume__") {
            start_extract_resume(run_id, None, ui_mode, lines, params, gen_tx, follow_bottom);
            return true;
        }
        if let Some(rest) = rest.strip_prefix("back__") {
            // back__{stage}__{run_id}
            let mut parts = rest.splitn(2, "__");
            let stage_s = parts.next().unwrap_or("").trim();
            let run_id = parts.next().unwrap_or("").trim();
            let Some(stage) = ExtractStage::parse(stage_s) else {
                lines.push(err(
                    "用法：/extract back <analyzing|merged|audit|confirm> [run_id]",
                ));
                return true;
            };
            start_extract_resume(
                run_id,
                Some(stage),
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        if let Some(rev_args) = rest.strip_prefix("reverse__") {
            let (kind, file_part, max_chunks, max_chapters, brief) =
                match parse_extract_reverse_args(rev_args) {
                    Ok(v) => v,
                    Err(e) => {
                        lines.push(err(e));
                        return true;
                    }
                };
            let extractor_root = match extractor_root_of(params) {
                Ok(p) => p,
                Err(e) => {
                    lines.push(err(e));
                    return true;
                }
            };
            let path = match resolve_extract_target(&extractor_root, &file_part) {
                Ok(p) => p,
                Err(e) => {
                    lines.push(err(e));
                    return true;
                }
            };
            start_world_reverse_extract(
                kind,
                path,
                max_chunks,
                max_chapters,
                brief,
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        let Some(run_args) = rest.strip_prefix("run__") else {
            lines.push(err(
                "用法：/extract | /extract run [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief \"…\"] | /extract reverse [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief \"…\"] | /extract runs | /extract resume [run] | /extract back <stage> [run]\nrun kind：writing_style(默认) | outline_master|master | outline_volume_chapter|vc | outline_beats|beats | character|char | shuangdian|sd | custom|adhoc|自由|自定义\n全局技法请用 /gc run pe|co|wv|cc|sd|vo|ws|fh|pl|all（写入 ~/.xujing/global_crafts.db）\nreverse kind：同项目 kind（默认 writing_style）；custom 须 --brief；outline_volume_chapter 逆向只写卷纲\n--chunks / --chapters：N 或 A-B / A..B / A-；--brief：自定义意图（可选别名 --custom=…）",
            ));
            return true;
        };
        // 误用 /extract run reverse* → 指向 /extract reverse
        {
            let peek = match strip_extract_max_chunks(run_args.trim()) {
                Ok((p, _, _, _, _)) => p,
                Err(e) => {
                    lines.push(err(e));
                    return true;
                }
            };
            let first = peek.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if first == "reverse"
                || first == "reverse_outline"
                || first.starts_with("reverse_")
                || first == "逆向"
                || first == "逆向大纲"
            {
                lines.push(err(
                    "逆向请用 /extract reverse [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief \"…\"]，不再走 /extract run reverse…",
                ));
                return true;
            }
        }
        // 误用 /extract run pe|co|wv → /gc
        {
            let peek = match strip_extract_max_chunks(run_args.trim()) {
                Ok((p, _, _, _, _)) => p,
                Err(e) => {
                    lines.push(err(e));
                    return true;
                }
            };
            let first = peek.split_whitespace().next().unwrap_or("");
            if let Some(k) = CraftExtractKind::parse(first) {
                if k.writes_global_craft() {
                    let alias = match k {
                        CraftExtractKind::ChapterOutline => "co",
                        CraftExtractKind::Worldview => "wv",
                        CraftExtractKind::CharacterCase => "cc",
                        CraftExtractKind::ShuangdianCase => "sd",
                        CraftExtractKind::VolumeOutline => "vo",
                        CraftExtractKind::WritingStyleCase => "ws",
                        CraftExtractKind::Foreshadowing => "fh",
                        CraftExtractKind::PlotLoop => "pl",
                        _ => "pe",
                    };
                    lines.push(err(format!(
                        "{}已迁至全局技法入口。请用：/gc run {alias} [文件] [--chapter[=]|--chunk[=]]\n（别名 /global-crafts）",
                        k.label()
                    )));
                    return true;
                }
            }
        }
        let (kind, file_part, max_chunks, max_chapters, brief) =
            match parse_extract_run_args(run_args) {
                Ok(v) => v,
                Err(e) => {
                    lines.push(err(e));
                    return true;
                }
            };
        if kind.writes_global_craft() {
            let alias = match kind {
                CraftExtractKind::ChapterOutline => "co",
                CraftExtractKind::Worldview => "wv",
                CraftExtractKind::CharacterCase => "cc",
                CraftExtractKind::ShuangdianCase => "sd",
                CraftExtractKind::VolumeOutline => "vo",
                CraftExtractKind::WritingStyleCase => "ws",
                CraftExtractKind::Foreshadowing => "fh",
                CraftExtractKind::PlotLoop => "pl",
                _ => "pe",
            };
            lines.push(err(format!(
                "{}已迁至全局技法入口。请用：/gc run {alias} [文件] [--chapter[=]|--chunk[=]]",
                kind.label()
            )));
            return true;
        }
        let extractor_root = match extractor_root_of(params) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e));
                return true;
            }
        };
        let path = match resolve_extract_target(&extractor_root, &file_part) {
            Ok(p) => p,
            Err(e) => {
                lines.push(err(e));
                return true;
            }
        };
        let source_path = xujing_db::ProjectRepo::normalize_craft_source_path(
            params.project_root.to_str().unwrap_or(""),
            &path.to_string_lossy(),
        );
        let existing = {
            let conn = match params.conn.lock() {
                Ok(c) => c,
                Err(e) => {
                    lines.push(err(e.to_string()));
                    return true;
                }
            };
            let repo = ProjectRepo::new(&conn);
            match repo.find_craft_by_source(kind, &params.project_id, &source_path) {
                Ok(v) => v,
                Err(e) => {
                    lines.push(err(e.to_string()));
                    return true;
                }
            }
        };
        if let Some(row) = existing {
            lines.push(sys(format!(
                "已有同源{}「{}」（{} v{}）。继续将覆盖——请确认。",
                kind.label(),
                row.title,
                row.source_path,
                row.version
            )));
            let req = if goal_active(params) {
                choice3_request(
                    "overwrite",
                    "覆盖",
                    &format!("是否覆盖已有同源「{}」并继续提取？", row.title),
                    "覆盖继续(推荐)",
                    "继续提取并覆盖入库",
                    "跳过此项",
                    "不覆盖，跳过本 extract 项",
                    "暂停 Goal",
                    "不覆盖并暂停编排",
                )
            } else {
                yes_no_request(
                    "overwrite",
                    "覆盖",
                    &format!("是否覆盖已有同源「{}」并继续提取？", row.title),
                    "覆盖",
                    "继续提取并覆盖入库",
                    "取消",
                    "放弃本次提取",
                )
            };
            enter_or_llm_gate(
                ui_mode,
                lines,
                params,
                gen_tx,
                follow_bottom,
                req,
                UserInputPurpose::ExtractOverwrite {
                    path,
                    source_path,
                    existing_title: row.title,
                    kind,
                    max_chunks,
                    max_chapters,
                    brief,
                },
            );
            return true;
        }
        start_craft_extract(
            kind,
            path,
            max_chunks,
            max_chapters,
            brief,
            ui_mode,
            lines,
            params,
            gen_tx,
            follow_bottom,
        );
        return true;
    }
    false
}
