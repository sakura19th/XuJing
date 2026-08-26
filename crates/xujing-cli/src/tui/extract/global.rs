//! extract sub-module
use super::*;

pub(crate) fn start_global_domain_extract(
    kind: CraftExtractKind,
    path: std::path::PathBuf,
    extract_unit: ExtractUnitMode,
    max_chunks: Option<ExtractSlice>,
    max_chapters: Option<ExtractSlice>,
    focus_character: Option<String>,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    params: &RunParams,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
    let chunk_llm = stage_llm_from_params(params, "extract_chunk");
    let merge_llm = stage_llm_from_params(params, "extract_merge");
    let project_id = params.project_id.clone();
    let project_root = params.project_root.to_string_lossy().into_owned();
    let path_str = path.to_string_lossy().into_owned();
    let cancel_bg = cancel.clone();
    let done_tx = gen_tx.clone();
    let prog_forward = gen_tx.clone();
    let chunk_tokens = params.extractor_chunk_tokens;
    let prefer_chapter = params.extractor_prefer_chapter_boundary;
    let window_tokens = params.extractor_window_tokens;

    let domain = match kind {
        CraftExtractKind::ChapterOutline => xujing_db::DOMAIN_CHAPTER_OUTLINE,
        CraftExtractKind::Worldview => xujing_db::DOMAIN_WORLDVIEW,
        CraftExtractKind::CharacterCase => xujing_db::DOMAIN_CHARACTER_CASE,
        CraftExtractKind::ShuangdianCase => xujing_db::DOMAIN_SHUANGDIAN,
        CraftExtractKind::VolumeOutline => xujing_db::DOMAIN_VOLUME_OUTLINE,
        CraftExtractKind::WritingStyleCase => xujing_db::DOMAIN_WRITING_STYLE,
        CraftExtractKind::Foreshadowing => xujing_db::DOMAIN_FORESHADOWING,
        CraftExtractKind::PlotLoop => xujing_db::DOMAIN_PLOT_LOOP,
        _ => xujing_db::DOMAIN_PARAGRAPH_EFFECT,
    };
    let catalog = match open_global_crafts_db() {
        Ok(conn) => {
            let repo = GlobalCraftsRepo::new(&conn);
            repo.effects_catalog_summary(domain, GLOBAL_CATALOG_FULL_LIMIT)
                .unwrap_or_else(|_| "（全局技法库为空）".into())
        }
        Err(_) => "（全局技法库为空）".into(),
    };

    let mode_note = match extract_unit {
        ExtractUnitMode::TokenChunk => {
            format!("，按 token 装箱≈{chunk_tokens}")
        }
        ExtractUnitMode::Chapter => "，按章".to_string(),
    };
    let limit_note = extract_slice_limit_note(max_chapters, max_chunks, false);
    let focus_note = match focus_character.as_deref().map(str::trim) {
        Some(f) if !f.is_empty() => format!(" · 聚焦角色：{f}"),
        _ => String::new(),
    };
    lines.push(sys(format!(
        "提取 · {}（写入全局库{}{}{}）：{} · Esc 可取消",
        kind.label(),
        mode_note,
        limit_note,
        focus_note,
        path.display()
    )));
    *ui_mode = UiMode::Extracting {
        cancel: cancel.clone(),
    };
    *follow_bottom = true;

    let pe = params.paragraph_effect_extractor.clone();
    let co = params.chapter_outline_extractor.clone();
    let wv = params.worldview_extractor.clone();
    let cc = params.character_case_extractor.clone();
    let sdc = params.shuangdian_gc_extractor.clone();
    let vo = params.volume_outline_extractor.clone();
    let wsg = params.writing_style_gc_extractor.clone();
    let fh = params.foreshadowing_extractor.clone();
    let pl = params.plot_loop_extractor.clone();

    tokio::spawn(async move {
        let forward = tokio::spawn(async move {
            while let Some(p) = prog_rx.recv().await {
                let _ = prog_forward.send(GenMsg::ExtractProgress(p));
            }
        });
        let input = EvolutionInput {
            path: Some(path_str),
            project_id,
            craft_types: vec![],
            text_excerpt: None,
            model: chunk_llm.model.clone(),
            temperature: chunk_llm.temperature,
            extra_body: chunk_llm.extra_body.clone(),
            merge_llm: Some(merge_llm),
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(chunk_tokens),
            overlap_tokens: None,
            prefer_chapter_boundary: Some(prefer_chapter),
            extract_unit,
            project_root: Some(project_root),
            cancel: Some(cancel_bg),
            progress: Some(prog_tx),
            max_chunks,
            max_chapters,
            brief: None,
            existing_global_effects_summary: Some(catalog),
            focus_character,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(window_tokens),
        };
        let result = match kind {
            CraftExtractKind::ChapterOutline => co.run_full(input).await.map_err(|e| e.to_string()),
            CraftExtractKind::Worldview => wv.run_full(input).await.map_err(|e| e.to_string()),
            CraftExtractKind::CharacterCase => {
                cc.run_full(input).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::ShuangdianCase => {
                sdc.run_full(input).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::VolumeOutline => {
                vo.run_full(input).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::WritingStyleCase => {
                wsg.run_full(input).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::Foreshadowing => {
                fh.run_full(input).await.map_err(|e| e.to_string())
            }
            CraftExtractKind::PlotLoop => {
                pl.run_full(input).await.map_err(|e| e.to_string())
            }
            _ => pe.run_full(input).await.map_err(|e| e.to_string()),
        };
        let _ = forward.await;
        let _ = done_tx.send(GenMsg::GlobalExtractDone(result));
    });
}

pub(crate) fn handle_global_extract_done(
    full: xujing_craft::ParagraphEffectExtractResult,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    _params: &mut RunParams,
    _gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let _ = ui_mode;
    lines.push(sys(xujing_craft::global_effects_auto_commit_summary(&full)));
    *follow_bottom = true;
}

pub(crate) fn do_commit_global_effects(pending: &mut PendingGlobalEffectsUpdate) -> Result<String, String> {
    let conn = open_global_crafts_db().map_err(|e| e.to_string())?;
    let repo = GlobalCraftsRepo::new(&conn);
    let stats = repo.commit_pending(pending).map_err(|e| e.to_string())?;
    pending.committed = true;
    Ok(format!(
        "已写入全局技法库：效果卡 upsert {} · variants 新增 {} / 更新 {}。可用 Web「全局技法」或 global_crafts_list / global_crafts_get 查阅。",
        stats.effects_upserted, stats.variants_inserted, stats.variants_updated
    ))
}

/// CLI 注入的逆向写库回调：snapshot → LLM merge → apply_merged（只写 reverse 表）。
pub(crate) fn strip_gc_character_flag(rest: &str) -> Result<(String, Option<String>), String> {
    let mut focus = None;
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
        let lower = normalize_cli_flag_token(&token);
        if lower == "--character" {
            if focus.is_some() {
                return Err("--character 重复指定：只允许一个聚焦角色".into());
            }
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let (val_token, val_next) = read_extract_token(&chars, i);
            if val_token.is_empty() {
                return Err("--character 后须写角色名".into());
            }
            focus = Some(unquote_extract(&val_token));
            i = val_next;
            continue;
        }
        if let Some((_, raw)) = lower.split_once("--character=") {
            if raw.is_empty() {
                return Err("--character= 后须写角色名".into());
            }
            focus = Some(unquote_extract(&raw));
            continue;
        }
        kept.push(token);
    }
    Ok((kept.join(" "), focus))
}

/// `/gc` 语境 kind 解析：`sd`/`爽点` 映射全局爽点技法卡（项目级 `/extract run shuangdian` 不动），
/// `ws`/`文风`/`writing_style` 映射全局文风技法卡（项目级 `/extract run writing_style` 不动），
/// `sdc`/`shuangdian_case`/`爽点技法` 亦映射；其余走 `CraftExtractKind::parse`。
/// 注意：`all`/`全部`/`全量` **不**由此返回（见 `parse_gc_run_args`）。
pub(crate) fn parse_gc_kind(s: &str) -> Option<CraftExtractKind> {
    match s.trim().to_lowercase().as_str() {
        "all" | "全部" | "全量" => None,
        "sd" | "爽点" | "sdc" | "shuangdian_case" | "爽点技法" => {
            Some(CraftExtractKind::ShuangdianCase)
        }
        "ws" | "style" | "writing_style" | "文风" | "wsg" | "文风技法" | "writing_style_case" => {
            Some(CraftExtractKind::WritingStyleCase)
        }
        "fh" | "foreshadowing" | "伏笔" | "伏笔技法" => Some(CraftExtractKind::Foreshadowing),
        "pl" | "plot_loop" | "循环" | "剧情循环" | "循环技法" => Some(CraftExtractKind::PlotLoop),
        other => CraftExtractKind::parse(other),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GcRunTarget {
    Domain(CraftExtractKind),
    All,
}

pub(crate) fn is_gc_all_token(s: &str) -> bool {
    matches!(s.trim().to_lowercase().as_str(), "all" | "全部" | "全量")
}

/// 解析全量并行旗标。`--sequential`/`--seq` → `Some(false)`；`--parallel`/`-j` → `Some(true)`；未写 → `None`（all 默认并行）。
pub(crate) fn strip_gc_parallel_flag(rest: &str) -> (String, Option<bool>) {
    let mut forced: Option<bool> = None;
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
        let lower = normalize_cli_flag_token(&token);
        if lower == "--parallel" || lower == "-j" {
            forced = Some(true);
            continue;
        }
        if lower == "--sequential" || lower == "--seq" {
            forced = Some(false);
            continue;
        }
        kept.push(token);
    }
    (kept.join(" "), forced)
}

pub(crate) fn parse_gc_run_args(
    rest: &str,
) -> Result<
    (
        GcRunTarget,
        String,
        ExtractUnitMode,
        Option<ExtractSlice>,
        Option<ExtractSlice>,
        Option<String>,
        bool,
    ),
    String,
> {
    let (rest, parallel_flag) = strip_gc_parallel_flag(rest.trim());
    let (rest, focus_character) = strip_gc_character_flag(rest.trim())?;
    let (rest, mode1, mut max_chunks, mut max_chapters) = strip_gc_slice_flags(rest.trim())?;
    if rest.is_empty() {
        let unit = mode1.unwrap_or(ExtractUnitMode::Chapter);
        return Ok((
            GcRunTarget::Domain(CraftExtractKind::ParagraphEffect),
            String::new(),
            unit,
            max_chunks,
            max_chapters,
            focus_character,
            parallel_flag.unwrap_or(false),
        ));
    }
    let mut parts = rest.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let second = parts.next().unwrap_or("").trim();
    let is_all = is_gc_all_token(first)
        && !first.contains('/')
        && !first.contains('\\')
        && !first.contains('.');
    let looks_like_kind = !first.is_empty()
        && !first.contains('/')
        && !first.contains('\\')
        && !first.contains('.')
        && (is_all || parse_gc_kind(first).is_some());
    let file_raw = if looks_like_kind {
        second.to_string()
    } else {
        rest.to_string()
    };
    // 二次剥离：防止旗标残留在文件名（旧粘贴/异常空格）
    let (file, mode2, chunks2, chapters2) = strip_gc_slice_flags(file_raw.trim())?;
    let (file, parallel2) = strip_gc_parallel_flag(file.trim());
    let forced = parallel2.or(parallel_flag);
    // all 默认并行；单域默认 false（忽略并行旗标语义外）
    let parallel = if is_all {
        forced.unwrap_or(true)
    } else {
        forced.unwrap_or(false)
    };
    let extract_unit = if is_all {
        merge_gc_modes_all(mode1, mode2)?
    } else {
        merge_gc_modes(mode1, mode2)?
    };
    if chunks2.is_some() {
        max_chunks = chunks2;
        max_chapters = None;
    }
    if chapters2.is_some() {
        max_chapters = chapters2;
        max_chunks = None;
    }
    if looks_like_kind {
        if is_all {
            return Ok((
                GcRunTarget::All,
                file,
                extract_unit,
                max_chunks,
                max_chapters,
                focus_character,
                parallel,
            ));
        }
        let kind = parse_gc_kind(first).unwrap();
        if !kind.writes_global_craft() {
            return Err(format!(
                "「{}」是项目技法，请用 /extract run；/gc 仅支持 pe|co|wv|cc|sd|vo|ws|fh|pl|all",
                kind.label()
            ));
        }
        return Ok((
            GcRunTarget::Domain(kind),
            file,
            extract_unit,
            max_chunks,
            max_chapters,
            focus_character,
            parallel,
        ));
    }
    Ok((
        GcRunTarget::Domain(CraftExtractKind::ParagraphEffect),
        file,
        extract_unit,
        max_chunks,
        max_chapters,
        focus_character,
        parallel,
    ))
}

/// 全量默认 TokenChunk；显式 --chapter/--chunk 仍尊重。
pub(crate) fn merge_gc_modes_all(
    a: Option<ExtractUnitMode>,
    b: Option<ExtractUnitMode>,
) -> Result<ExtractUnitMode, String> {
    match (a, b) {
        (Some(ExtractUnitMode::TokenChunk), Some(ExtractUnitMode::Chapter))
        | (Some(ExtractUnitMode::Chapter), Some(ExtractUnitMode::TokenChunk)) => Err(
            "--chunk 与 --chapter 互斥：二选一（按 token 装箱 / 按章）".into(),
        ),
        (Some(u), _) | (_, Some(u)) => Ok(u),
        (None, None) => Ok(ExtractUnitMode::TokenChunk),
    }
}

pub(crate) fn merge_gc_modes(
    a: Option<ExtractUnitMode>,
    b: Option<ExtractUnitMode>,
) -> Result<ExtractUnitMode, String> {
    match (a, b) {
        (Some(ExtractUnitMode::TokenChunk), Some(ExtractUnitMode::Chapter))
        | (Some(ExtractUnitMode::Chapter), Some(ExtractUnitMode::TokenChunk)) => Err(
            "--chunk 与 --chapter 互斥：二选一（按 token 装箱 / 按章）".into(),
        ),
        (Some(u), _) | (_, Some(u)) => Ok(u),
        (None, None) => Ok(ExtractUnitMode::Chapter),
    }
}

/// `/gc` 专用：`--chapter`/`--chapters` 按章；`--chunk`/`--chunks` 按 token 装箱。
/// 返回的 `Option<ExtractUnitMode>`：`None` 表示未写旗标（默认按章由调用方处理）。
pub(crate) fn strip_gc_slice_flags(
    rest: &str,
) -> Result<
    (
        String,
        Option<ExtractUnitMode>,
        Option<ExtractSlice>,
        Option<ExtractSlice>,
    ),
    String,
> {
    let mut chapter_mode = false;
    let mut chunk_mode = false;
    let mut max_chapters = None;
    let mut max_chunks = None;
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
        let lower = normalize_cli_flag_token(&token);
        if apply_gc_flag_token(
            &lower,
            &mut chapter_mode,
            &mut chunk_mode,
            &mut max_chapters,
            &mut max_chunks,
        )? {
            continue;
        }
        // 文件名误粘 `xxx.txt--chunk`
        if let Some((file_bit, flag_bit)) = split_glued_gc_flag(&token) {
            kept.push(file_bit);
            let flag_lower = normalize_cli_flag_token(&flag_bit);
            if apply_gc_flag_token(
                &flag_lower,
                &mut chapter_mode,
                &mut chunk_mode,
                &mut max_chapters,
                &mut max_chunks,
            )? {
                continue;
            }
            kept.push(flag_bit);
            continue;
        }
        kept.push(token);
    }
    if chunk_mode && chapter_mode {
        return Err("--chunk 与 --chapter 互斥：二选一（按 token 装箱 / 按章）".into());
    }
    let mode = if chunk_mode {
        Some(ExtractUnitMode::TokenChunk)
    } else if chapter_mode {
        Some(ExtractUnitMode::Chapter)
    } else {
        None
    };
    Ok((kept.join(" "), mode, max_chunks, max_chapters))
}

pub(crate) fn apply_gc_flag_token(
    lower: &str,
    chapter_mode: &mut bool,
    chunk_mode: &mut bool,
    max_chapters: &mut Option<ExtractSlice>,
    max_chunks: &mut Option<ExtractSlice>,
) -> Result<bool, String> {
    let is_chunk = lower == "--chunk"
        || lower == "--chunks"
        || lower.starts_with("--chunk=")
        || lower.starts_with("--chunks=");
    let is_chapter = lower == "--chapter"
        || lower == "--chapters"
        || lower.starts_with("--chapter=")
        || lower.starts_with("--chapters=");
    if is_chunk {
        if *chapter_mode {
            return Err("--chunk 与 --chapter 互斥：二选一（按 token 装箱 / 按章）".into());
        }
        *chunk_mode = true;
        if let Some((_, raw)) = lower.split_once('=') {
            if raw.is_empty() {
                return Err("--chunk= 后须写 N 或 A-B".into());
            }
            *max_chunks = Some(parse_extract_slice_flag("--chunk", raw)?);
        }
        return Ok(true);
    }
    if is_chapter {
        if *chunk_mode {
            return Err("--chunk 与 --chapter 互斥：二选一（按 token 装箱 / 按章）".into());
        }
        *chapter_mode = true;
        if let Some((_, raw)) = lower.split_once('=') {
            if raw.is_empty() {
                return Err("--chapter= 后须写 N 或 A-B".into());
            }
            *max_chapters = Some(parse_extract_slice_flag("--chapter", raw)?);
        }
        return Ok(true);
    }
    Ok(false)
}

/// 统一 ASCII `-`，并小写（兼容全角/长横线粘贴）。
pub(crate) fn normalize_cli_flag_token(token: &str) -> String {
    token
        .chars()
        .map(|c| match c {
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}'
            | '\u{FF0D}' => '-',
            _ => c,
        })
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `书.txt--chunk` / `书.txt--chunks=3` → `(书.txt, --chunk…)`
pub(crate) fn split_glued_gc_flag(token: &str) -> Option<(String, String)> {
    let lower = normalize_cli_flag_token(token);
    for flag in [
        "--chunks=",
        "--chunk=",
        "--chapters=",
        "--chapter=",
        "--chunks",
        "--chunk",
        "--chapters",
        "--chapter",
    ] {
        if let Some(i) = lower.rfind(flag) {
            if i > 0 {
                let (a, b) = token.split_at(i);
                if !a.is_empty() {
                    return Some((a.to_string(), b.to_string()));
                }
            }
        }
    }
    None
}
