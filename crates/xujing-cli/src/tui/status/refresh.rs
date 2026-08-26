//! 状态刷新、resume/rewind、scene/character、用量。
use super::*;

pub(crate) fn usage_summary(params: &RunParams) -> Result<String, String> {
    if !params.usage_enabled {
        return Ok("用量记录已关闭（xujing.toml [usage] enabled = false）。".into());
    }
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let sum = repo
        .sum_usage(&params.project_id)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "用量汇总：调用 {} 次 · prompt≈{} · completion≈{}（粗估 chars/4）",
        sum.call_count, sum.prompt_tokens, sum.completion_tokens
    ))
}

pub(crate) fn handle_scene_cmd(params: &mut RunParams, arg: &str) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let scenes = repo
        .list_scenes(&params.project_id)
        .map_err(|e| e.to_string())?;
    if arg.is_empty() {
        if scenes.is_empty() {
            return Ok("无场景。".into());
        }
        let mut lines = vec!["场景列表：".to_string()];
        for s in &scenes {
            let cur = if Some(s.id.as_str()) == params.default_scene_id.as_deref() {
                " ←当前"
            } else {
                ""
            };
            lines.push(format!("  · {}：{}{cur}", s.name, s.description));
        }
        return Ok(lines.join("\n"));
    }
    let found = scenes
        .iter()
        .find(|s| s.name == arg || s.id.starts_with(arg));
    match found {
        Some(s) => {
            drop(repo);
            drop(conn);
            params.default_scene_id = Some(s.id.clone());
            Ok(format!("已切换默认场景 → {}：{}", s.name, s.description))
        }
        None => Err(format!("未找到场景「{arg}」")),
    }
}

pub(crate) fn handle_character_cmd(params: &RunParams, arg: &str) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let chars = repo
        .list_characters_with_state(&params.project_id)
        .map_err(|e| e.to_string())?;
    if arg.is_empty() {
        if chars.is_empty() {
            return Ok("无角色。".into());
        }
        let mut lines = vec!["角色列表：".to_string()];
        for c in &chars {
            lines.push(format!(
                "  · {}（{}）：{}",
                c.character.name,
                if c.character.role_type.is_empty() {
                    c.character.role.as_str()
                } else {
                    c.character.role_type.as_str()
                },
                c.character.summary_line()
            ));
        }
        lines.push("完整创建/修改请 /agent character；查看详情：/character 名".into());
        return Ok(lines.join("\n"));
    }
    let found = chars.iter().find(|c| c.character.name == arg);
    match found {
        Some(c) => Ok(format!(
            "{}\n状态：{}\n场景id：{}",
            c.character.format_card(),
            c.current_state,
            c.scene_id.as_deref().unwrap_or("-")
        )),
        None => Err(format!("未找到角色「{arg}」")),
    }
}

pub(crate) fn record_usage(params: &RunParams, prompt: u32, completion: u32) {
    if !params.usage_enabled {
        return;
    }
    let Ok(conn) = params.conn.lock() else {
        return;
    };
    let repo = ProjectRepo::new(&conn);
    let _ = repo.insert_usage(
        &params.project_id,
        &params.status.model,
        prompt as i64,
        completion as i64,
    );
}

pub(crate) fn apply_resume(
    params: &mut RunParams,
    id: &str,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    follow_bottom: &mut bool,
    ui_mode: &mut UiMode,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
) -> Result<(), String> {
    let (meta, events) = params
        .session_store
        .load(id)
        .map_err(|e| e.to_string())?;
    params.session_meta = meta;
    params.status.session_short = params.session_meta.id.chars().take(8).collect();
    *turn = params.session_meta.turn_count;
    restore_goal_runtime_from_meta(params);
    sync_shared_goal_from_meta(params);
    if !params.session_meta.agent_thread.is_empty() {
        params.status.agent_thread = params.session_meta.agent_thread.clone();
        if let Ok(mut g) = params.shared_agent.lock() {
            *g = params.status.agent_thread.clone();
        }
        ensure_lore_registered(params);
    }
    lines.clear();
    lines.push(sys(format!(
        "已 resume 会话 {}（agent：{}）。Goal 计划与编排运行时已恢复；世界库保持当前；库回退请用 /rewind。",
        params.status.session_short, params.status.agent_thread
    )));
    for ev in events {
        lines.push(event_to_line(&ev));
    }
    *follow_bottom = true;
    if matches!(ui_mode, UiMode::Idle) {
        let _ = crate::tui::maybe_restore_drive_gate(
            params,
            ui_mode,
            lines,
            gen_tx,
            follow_bottom,
            crate::tui::DriveGateRestoreHint::Interactive,
        );
    }
    Ok(())
}

pub(crate) fn persist_agent_thread(params: &mut RunParams) {
    params.session_meta.agent_thread = params.status.agent_thread.clone();
    if let Ok(mut g) = params.shared_agent.lock() {
        *g = params.status.agent_thread.clone();
    }
    let _ = params.session_store.save_meta(&params.session_meta);
}

/// 屏幕追加系统标志，并写入当前 session transcript（便于 resume 可见）。
pub(crate) fn push_sys_marker(params: &RunParams, lines: &mut Vec<ChatLine>, turn: u32, msg: &str) {
    lines.push(sys(msg.to_string()));
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(turn, TranscriptKind::System, msg.to_string()),
    );
}

pub(crate) fn ensure_lore_registered(params: &mut RunParams) {
    if params.status.agent_thread == "lore" && params.subagents.get("lore").is_none() {
        params.subagents.register(Arc::new(LoreLookupAgent::new(
            params.conn.clone(),
            params.project_id.clone(),
        )));
    }
}

pub(crate) fn apply_rewind(
    params: &mut RunParams,
    to_turn: u32,
    preview: &str,
    full_text: &str,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    follow_bottom: &mut bool,
    input: &mut InputState,
) -> Result<(), String> {
    let id = params.session_meta.id.clone();
    let (meta, events) = params
        .session_store
        .rewind_to(&id, to_turn)
        .map_err(|e| e.to_string())?;
    let had_snap = meta.current_snapshot_id.is_some();
    if let Some(ref snap) = meta.current_snapshot_id {
        restore_world(params, snap)?;
    }
    params.session_meta = meta;
    params.status.session_short = params.session_meta.id.chars().take(8).collect();
    *turn = params.session_meta.turn_count;
    lines.clear();
    let label = if preview.is_empty() {
        format!("turn {to_turn}")
    } else {
        format!("「{preview}」")
    };
    lines.push(sys(format!(
        "已回到 {label} 发送前（同会话），可改口后 Enter 重发。"
    )));
    if !had_snap {
        lines.push(sys(
            "提示：该位置前无 commit 快照，世界库未回退（仅截断对话）。",
        ));
    }
    for ev in events {
        lines.push(event_to_line(&ev));
    }
    input.set_text(full_text);
    *follow_bottom = true;
    Ok(())
}

pub(crate) fn restore_world(params: &mut RunParams, snap: &str) -> Result<(), String> {
    // 释放连接前导出技法，restore 后写回，避免正文快照覆盖技法库
    let crafts_bundle = {
        let guard = params.conn.lock().map_err(|e| e.to_string())?;
        let _ = guard.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let repo = ProjectRepo::new(&guard);
        let _ = repo.purge_example_crafts(&params.project_id);
        repo.export_all_crafts().map_err(|e| e.to_string())?
    };
    // Need to close connection - Mutex guard dropped, but Connection still open holding file lock on Windows!
    // Replace with a temporary in-memory then restore then reopen.
    {
        let mut guard = params.conn.lock().map_err(|e| e.to_string())?;
        *guard = Connection::open_in_memory().map_err(|e| e.to_string())?;
    }
    params
        .snapshot_store
        .restore_to(snap, &params.db_path)
        .map_err(|e| e.to_string())?;
    {
        let mut guard = params.conn.lock().map_err(|e| e.to_string())?;
        *guard = open_db(&params.db_path).map_err(|e| e.to_string())?;
        let repo = ProjectRepo::new(&guard);
        repo.replace_all_crafts(&crafts_bundle)
            .map_err(|e| e.to_string())?;
        let _ = repo.purge_placeholders(&params.project_id);
        let _ = repo.purge_example_crafts(&params.project_id);
    }
    Ok(())
}

pub(crate) fn sync_status(params: &mut RunParams) {
    params.status.sandbox = params.sandbox.lock().unwrap_or_else(|e| e.into_inner()).as_str().to_string();
    params.status.approval = params.approval.lock().unwrap_or_else(|e| e.into_inner()).as_str().to_string();
    params.status.session_short = params.session_meta.id.chars().take(8).collect();
}

pub(crate) fn refresh_worldbuild_status(params: &mut RunParams) {
    let Ok(conn) = params.conn.lock() else {
        return;
    };
    let repo = ProjectRepo::new(&conn);
    if let Ok(Some(st)) = repo.get_worldbuild_state(&params.project_id) {
        params.status.worldbuild_status = st.status;
    }
    let (checklist, _) = xujing_db::load_checklist(&params.project_root);
    if let Ok(prog) = xujing_db::evaluate_checklist(&repo, &params.project_id, &checklist) {
        let (done, total) = prog.done_required_count(&checklist);
        params.status.worldbuild_progress = format!("{done}/{total}");
    }
}

pub(crate) fn refresh_outline_status(params: &mut RunParams) {
    let Ok(conn) = params.conn.lock() else {
        return;
    };
    let repo = ProjectRepo::new(&conn);
    if let Ok(Some(st)) = repo.get_outline_state(&params.project_id) {
        params.status.outline_status = st.status;
    }
    let (checklist, _) = xujing_db::load_outline_checklist(&params.project_root);
    if let Ok(prog) = xujing_db::evaluate_outline_checklist(&repo, &params.project_id, &checklist) {
        let (done, total) = prog.done_required_count(&checklist);
        params.status.outline_progress = format!("{done}/{total}");
    }
}

pub(crate) fn outline_status_text(params: &RunParams) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let (checklist, warns) = xujing_db::load_outline_checklist(&params.project_root);
    let progress = xujing_db::evaluate_outline_checklist(&repo, &params.project_id, &checklist)
        .map_err(|e| e.to_string())?;
    let status = repo
        .get_outline_state(&params.project_id)
        .map_err(|e| e.to_string())?
        .map(|s| s.status)
        .unwrap_or_else(|| "unknown".into());
    let (done, total) = progress.done_required_count(&checklist);
    let mut lines = vec![format!("大纲状态：{status} · 必做 {done}/{total}")];
    for d in &checklist.dimensions {
        let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
            "[x]"
        } else {
            "[ ]"
        };
        let req = if d.required { "必做" } else { "可选" };
        lines.push(format!("{mark} {}（{req}）{}", d.title, d.id));
    }
    if !warns.is_empty() {
        lines.push(format!("清单加载警告：{}", warns.len()));
    }
    if let Ok(block) = repo.render_outline_progress_block(&params.project_id) {
        lines.push(block);
    }
    Ok(lines.join("\n"))
}

pub(crate) fn writing_status_text(params: &RunParams) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let (checklist, warns) = xujing_db::load_body_checklist(&params.project_root);
    let progress = xujing_db::evaluate_body_checklist(&repo, &params.project_id, &checklist)
        .map_err(|e| e.to_string())?;
    let st = repo
        .ensure_writing_state(&params.project_id)
        .map_err(|e| e.to_string())?;
    let (done, total) = progress.done_required_count(&checklist);
    let mut lines = vec![format!(
        "写作状态：{} · 当前第{}章 · 必做 {done}/{total} · 前文注入上限 {}",
        st.status, st.current_chapter_no, params.prev_chapters
    )];
    for d in &checklist.dimensions {
        let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
            "[x]"
        } else {
            "[ ]"
        };
        let req = if d.required { "必做" } else { "可选" };
        lines.push(format!("{mark} {}（{req}）{}", d.title, d.id));
    }
    if !warns.is_empty() {
        lines.push(format!("清单加载警告：{}", warns.len()));
    }
    if let Ok(block) = repo.render_writing_progress_block(&params.project_id) {
        lines.push(block);
    }
    Ok(lines.join("\n"))
}

pub(crate) fn set_writing_chapter(params: &RunParams, chapter_no: i64) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let mut doc_id = None;
    let mut outline_id = None;
    if let Ok(Some(ol)) = repo.get_outline_state(&params.project_id) {
        doc_id = ol.active_doc_id.clone();
        if let Some(ref did) = ol.active_doc_id {
            if let Ok(Some(ch)) = repo.find_outline_chapter_by_no(did, chapter_no) {
                outline_id = Some(ch.id);
            }
        }
    }
    let st = repo
        .set_writing_chapter(
            &params.project_id,
            chapter_no,
            outline_id.as_deref(),
            doc_id.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    let hint = if outline_id.is_some() {
        format!("已定位第{chapter_no}章章纲")
    } else {
        format!("已设当前章为第{chapter_no}章（未找到对应章纲，请先补大纲）")
    };
    Ok(format!(
        "已切换 agent → body · {hint} · writing_state.status={}",
        st.status
    ))
}

pub(crate) fn worldbuild_status_text(params: &RunParams) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let (checklist, warns) = xujing_db::load_checklist(&params.project_root);
    let progress = xujing_db::evaluate_checklist(&repo, &params.project_id, &checklist)
        .map_err(|e| e.to_string())?;
    let status = repo
        .get_worldbuild_state(&params.project_id)
        .map_err(|e| e.to_string())?
        .map(|s| s.status)
        .unwrap_or_else(|| "unknown".into());
    let (done, total) = progress.done_required_count(&checklist);
    let mut lines = vec![format!("建设定状态：{status} · 必做 {done}/{total}")];
    for d in &checklist.dimensions {
        let mark = if progress.dims.get(&d.id).copied().unwrap_or(false) {
            "[x]"
        } else {
            "[ ]"
        };
        let req = if d.required { "必做" } else { "可选" };
        lines.push(format!("  {mark} {} ({req})", d.title));
    }
    for w in warns {
        lines.push(format!("  警告：{w}"));
    }
    Ok(lines.join("\n"))
}

pub(crate) fn make_cmd_ctx(status: &StatusModel) -> CommandContext {
    CommandContext {
        project_name: Some(status.project_name.clone()),
        model: Some(status.model.clone()),
        sandbox: Some(status.sandbox.clone()),
        approval: Some(status.approval.clone()),
        provider: Some(status.provider.clone()),
        session_id: Some(status.session_short.clone()),
        agent_thread: Some(status.agent_thread.clone()),
    }
}
