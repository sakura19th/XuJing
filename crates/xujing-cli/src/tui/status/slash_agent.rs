//! 域 Agent slash：agent/skip/worldbuild/outline/write/drive/maintain/editor
use super::*;

/// 匹配本族 slash 则处理并返回 true；未匹配返回 false。
pub(crate) async fn handle_slash_agent(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    ui_mode: &mut UiMode,
    follow_bottom: &mut bool,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
) -> bool {
    if let Some(arg) = message.strip_prefix("__AGENT__") {
        let arg = arg.trim();
        if arg.is_empty() || arg == "list" {
            lines.push(sys("线程：main（叙事）"));
            lines.push(sys("线程：worldbuild（建设定）"));
            lines.push(sys("线程：outline（大纲）"));
            lines.push(sys("线程：body（正文）"));
            lines.push(sys("线程：maintain（库维护）"));
            lines.push(sys("线程：character（人物卡）"));
            lines.push(sys("线程：shuangdian（爽点）"));
            lines.push(sys("线程：editor（编辑审定；写库仅统一入库轮）"));
            lines.push(sys("线程：polish（正文润色；微调或大改结构；技法+抗AI；确认入库）"));
            lines.push(sys("线程：drive（正文驱动闭环；细纲门闩→正文门闩→采纳写库）"));
            for (id, title) in params.subagents.list() {
                lines.push(sys(format!("线程：{id}（{title}）")));
            }
            lines.push(sys(format!(
                "当前：{}",
                params.status.agent_thread
            )));
            return true;
        }
        let target = if arg == "main"
            || arg == "lore"
            || arg == "worldbuild"
            || arg == "outline"
            || arg == "body"
            || arg == "maintain"
            || arg == "character"
            || arg == "shuangdian"
            || arg == "editor"
            || arg == "polish"
            || arg == "drive"
        {
            arg
        } else {
            lines.push(err(
                "用法：/agent 或 /agent main|worldbuild|outline|body|maintain|character|shuangdian|editor|polish|drive|lore",
            ));
            return true;
        };
        if target == params.status.agent_thread {
            lines.push(sys(format!("当前已是 agent：{target}")));
            return true;
        }
        params.status.agent_thread = target.to_string();
        if target == "lore" {
            ensure_lore_registered(params);
        }
        if target == "main" {
            params.session_force_main = true;
        }
        if target == "worldbuild" {
            params.session_force_main = false;
            // 从 deferred 回到建设定
            if let Ok(conn) = params.conn.lock() {
                let repo = ProjectRepo::new(&conn);
                if let Ok(Some(mut st)) = repo.get_worldbuild_state(&params.project_id) {
                    if st.status == "deferred" {
                        st.status = "in_progress".into();
                        let _ = repo.upsert_worldbuild_state(&st);
                    }
                }
            }
            refresh_worldbuild_status(params);
        }
        if target == "outline" {
            params.session_force_main = false;
            refresh_outline_status(params);
        }
        if target == "body" {
            params.session_force_main = false;
            if let Ok(conn) = params.conn.lock() {
                let repo = ProjectRepo::new(&conn);
                let _ = repo.ensure_writing_state(&params.project_id);
            }
        }
        if target == "maintain" {
            params.session_force_main = false;
        }
        if target == "character" {
            params.session_force_main = false;
        }
        if target == "shuangdian" {
            params.session_force_main = false;
            refresh_outline_status(params);
        }
        if target == "editor" {
            params.session_force_main = false;
            clear_editor_fix_state(params);
        }
        if target == "polish" {
            params.session_force_main = false;
            if let Ok(conn) = params.conn.lock() {
                let repo = ProjectRepo::new(&conn);
                let _ = repo.ensure_writing_state(&params.project_id);
            }
        }
        if target == "drive" {
            params.session_force_main = false;
            if let Ok(conn) = params.conn.lock() {
                let repo = ProjectRepo::new(&conn);
                let _ = repo.ensure_writing_state(&params.project_id);
            }
        }
        persist_agent_thread(params);
        let msg = format!("已切换 agent → {target}");
        push_sys_marker(params, lines, *turn, &msg);
        return true;
    }

    if message.starts_with("__SKIP__") {
        if params.status.agent_thread != "worldbuild" {
            lines.push(err("/skip 仅在 worldbuild 线程有效"));
            return true;
        }
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            if let Ok(Some(mut st)) = repo.get_worldbuild_state(&params.project_id) {
                st.status = "deferred".into();
                let _ = repo.upsert_worldbuild_state(&st);
            } else {
                let _ = repo.upsert_worldbuild_state(&xujing_db::WorldbuildState {
                    project_id: params.project_id.clone(),
                    status: "deferred".into(),
                    progress_json: "{}".into(),
                });
            }
        }
        refresh_worldbuild_status(params);
        params.status.agent_thread = "main".into();
        params.session_force_main = true;
        persist_agent_thread(params);
        push_sys_marker(
            params,
            lines,
            *turn,
            "已切换 agent → main · 已延后建设定（deferred）；随时 /agent worldbuild 继续。",
        );
        return true;
    }

    if let Some(arg) = message.strip_prefix("__WORLDBUILD__") {
        let arg = arg.trim();
        if arg.is_empty() || arg == "status" {
            refresh_worldbuild_status(params);
            match worldbuild_status_text(params) {
                Ok(msg) => lines.push(sys(msg)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if arg == "audit" {
            let already = params.status.agent_thread == "worldbuild";
            params.status.agent_thread = "worldbuild".into();
            params.session_force_main = false;
            refresh_worldbuild_status(params);
            persist_agent_thread(params);
            if !already {
                push_sys_marker(
                    params,
                    lines,
                    *turn,
                    "已切换 agent → worldbuild · 正在执行 worldbuild_audit…",
                );
            } else {
                lines.push(sys("已在 worldbuild 线程 · 正在执行 worldbuild_audit…"));
            }
            start_slash_audit(
                "worldbuild_audit",
                serde_json::json!({}),
                ui_mode,
                lines,
                &params.tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        // 其它参数：切到 worldbuild
        let already = params.status.agent_thread == "worldbuild";
        params.status.agent_thread = "worldbuild".into();
        params.session_force_main = false;
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            if let Ok(Some(mut st)) = repo.get_worldbuild_state(&params.project_id) {
                if st.status == "deferred" {
                    st.status = "in_progress".into();
                    let _ = repo.upsert_worldbuild_state(&st);
                }
            }
        }
        refresh_worldbuild_status(params);
        persist_agent_thread(params);
        if already {
            lines.push(sys("当前已是 agent：worldbuild。请倾倒想法，或查看 /worldbuild status。"));
        } else {
            push_sys_marker(
                params,
                lines,
                *turn,
                "已切换 agent → worldbuild · 请倾倒想法，或查看 /worldbuild status。",
            );
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__OUTLINE__") {
        let arg = arg.trim();
        if arg.is_empty() || arg == "status" {
            refresh_outline_status(params);
            match outline_status_text(params) {
                Ok(msg) => lines.push(sys(msg)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if arg == "audit" {
            let already = params.status.agent_thread == "outline";
            params.status.agent_thread = "outline".into();
            params.session_force_main = false;
            refresh_outline_status(params);
            persist_agent_thread(params);
            if !already {
                push_sys_marker(
                    params,
                    lines,
                    *turn,
                    "已切换 agent → outline · 正在执行 outline_audit…",
                );
            } else {
                lines.push(sys("已在 outline 线程 · 正在执行 outline_audit…"));
            }
            start_slash_audit(
                "outline_audit",
                serde_json::json!({}),
                ui_mode,
                lines,
                &params.tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        let already = params.status.agent_thread == "outline";
        params.status.agent_thread = "outline".into();
        params.session_force_main = false;
        refresh_outline_status(params);
        persist_agent_thread(params);
        if already {
            lines.push(sys(
                "当前已是 agent：outline。可用 /outline status 或 /outline audit。",
            ));
        } else {
            push_sys_marker(
                params,
                lines,
                *turn,
                "已切换 agent → outline · 请确认建设定交接后整理大纲，或 /outline status。",
            );
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__WRITE__") {
        let arg = arg.trim();
        if arg.is_empty() || arg == "status" {
            match writing_status_text(params) {
                Ok(msg) => lines.push(sys(msg)),
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        if arg == "audit" {
            let already = params.status.agent_thread == "body";
            params.status.agent_thread = "body".into();
            params.session_force_main = false;
            persist_agent_thread(params);
            if !already {
                push_sys_marker(
                    params,
                    lines,
                    *turn,
                    "已切换 agent → body · 正在执行 body_audit…",
                );
            } else {
                lines.push(sys("已在 body 线程 · 正在执行 body_audit…"));
            }
            // 尽量从最近助手正文提取 chapter_text，并解析同号 chapter_no
            let chapter_text = last_assistant_body_excerpt(&params.history_events);
            let chapter_no = resolve_write_audit_chapter_no(params, &chapter_text);
            let mut args = serde_json::Map::new();
            if !chapter_text.is_empty() {
                args.insert(
                    "chapter_text".into(),
                    serde_json::Value::String(chapter_text),
                );
            }
            if let Some(n) = chapter_no {
                args.insert("chapter_no".into(), serde_json::json!(n));
            }
            start_slash_audit(
                "body_audit",
                serde_json::Value::Object(args),
                ui_mode,
                lines,
                &params.tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        if let Ok(chapter_no) = arg.parse::<i64>() {
            if chapter_no < 1 {
                lines.push(err("章号须 ≥ 1"));
                return true;
            }
            match set_writing_chapter(params, chapter_no) {
                Ok(msg) => {
                    params.status.agent_thread = "body".into();
                    params.session_force_main = false;
                    persist_agent_thread(params);
                    push_sys_marker(params, lines, *turn, &msg);
                }
                Err(e) => lines.push(err(e)),
            }
            return true;
        }
        let already = params.status.agent_thread == "body";
        params.status.agent_thread = "body".into();
        params.session_force_main = false;
        if let Ok(conn) = params.conn.lock() {
            let repo = ProjectRepo::new(&conn);
            let _ = repo.ensure_writing_state(&params.project_id);
        }
        persist_agent_thread(params);
        if already {
            lines.push(sys(
                "当前已是 agent：body。可用 /write status、/write audit 或 /write <章号>。",
            ));
        } else {
            push_sys_marker(
                params,
                lines,
                *turn,
                "已切换 agent → body · 先核对写作包，再出写作卡；或 /write <章号> 指定章节。",
            );
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__DRIVE__") {
        handle_drive_slash(
            arg.trim(),
            ui_mode,
            lines,
            turn,
            params,
            &params.tools.clone(),
            gen_tx,
            follow_bottom,
        );
        return true;
    }

    if let Some(arg) = message.strip_prefix("__MAINTAIN__") {
        let arg = arg.trim().to_ascii_lowercase();
        if arg == "audit" {
            let already = params.status.agent_thread == "maintain";
            params.status.agent_thread = "maintain".into();
            params.session_force_main = false;
            persist_agent_thread(params);
            if !already {
                lines.push(sys(
                    "已切换 agent → maintain · 正在执行 maintain_audit…",
                ));
            } else {
                lines.push(sys("已在 maintain 线程 · 正在执行 maintain_audit…"));
            }
            start_slash_audit(
                "maintain_audit",
                serde_json::json!({}),
                ui_mode,
                lines,
                &params.tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        // status 或空：显示体检 + 切入线程
        let scan = match params.conn.lock() {
            Ok(conn) => {
                let repo = ProjectRepo::new(&conn);
                repo.render_maintain_scan_block(
                    &params.project_id,
                    xujing_db::DEFAULT_SHORT_LORE_CHARS,
                )
                .unwrap_or_else(|e| format!("体检失败：{e}"))
            }
            Err(e) => format!("锁库失败：{e}"),
        };
        let already = params.status.agent_thread == "maintain";
        params.status.agent_thread = "maintain".into();
        params.session_force_main = false;
        persist_agent_thread(params);
        lines.push(sys(scan));
        if already {
            lines.push(sys(
                "当前已是 agent：maintain。可用 /maintain status 或 /maintain audit。",
            ));
        } else {
            push_sys_marker(
                params,
                lines,
                *turn,
                "已切换 agent → maintain · 对照体检整理库；或 /maintain audit。",
            );
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__EDITOR__") {
        let arg = arg.trim().to_ascii_lowercase();
        if arg == "audit" {
            let already = params.status.agent_thread == "editor";
            params.status.agent_thread = "editor".into();
            params.session_force_main = false;
            clear_editor_fix_state(params);
            persist_agent_thread(params);
            if !already {
                lines.push(sys("已切换 agent → editor · 正在执行 editor_audit…"));
            } else {
                lines.push(sys("已在 editor 线程 · 正在执行 editor_audit…"));
            }
            start_slash_audit(
                "editor_audit",
                serde_json::json!({}),
                ui_mode,
                lines,
                &params.tools,
                gen_tx,
                follow_bottom,
            );
            return true;
        }
        let already = params.status.agent_thread == "editor";
        params.status.agent_thread = "editor".into();
        params.session_force_main = false;
        clear_editor_fix_state(params);
        persist_agent_thread(params);
        if already {
            lines.push(sys(
                "当前已是 agent：editor。说明审计范围，或 /editor audit。",
            ));
        } else {
            push_sys_marker(
                params,
                lines,
                *turn,
                "已切换 agent → editor · 说明审计范围后自动查库审定；或 /editor audit。",
            );
        }
        return true;
    }

    // /goal（Assist）或 /goal-auto（Unattended）
    false
}
