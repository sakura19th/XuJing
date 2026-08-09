//! Goal/model/craft/usage/scene/character slash
use super::*;

/// 匹配本族 slash 则处理并返回 true；未匹配返回 false。
pub(crate) async fn handle_slash_goal_model(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    ui_mode: &mut UiMode,
    follow_bottom: &mut bool,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
) -> bool {
    let goal_slash = if let Some(arg) = message.strip_prefix("__GOAL_AUTO__") {
        Some((arg, GoalConfirm::Unattended))
    } else if let Some(arg) = message.strip_prefix("__GOAL__") {
        Some((arg, GoalConfirm::Assist))
    } else {
        None
    };
    if let Some((arg, new_confirm)) = goal_slash {
        if !params.goal_enabled {
            lines.push(err("Goal 已在配置中关闭（[goal] enabled = false）"));
            return true;
        }
        let arg = arg.trim();
        match goal_slash_control(arg) {
            None if arg.is_empty() => {
                sync_meta_from_shared_goal(params);
                match &params.session_meta.goal {
                    None => lines.push(sys(
                        "当前无 Goal。用法：/goal <目标>（交互确认）· /goal-auto <目标>（LLM 代确认）· pause|resume|clear|status",
                    )),
                    Some(g) => lines.push(sys(format!(
                        "Goal [{}] phase={} · {}\n正文上限章号：{} · 确认档：{}\n{}",
                        g.status.as_str(),
                        g.phase.as_str(),
                        g.objective,
                        g.body_chapter_limit_label(),
                        g.confirm.as_str(),
                        g.format_checklist(),
                    ))),
                }
                return true;
            }
            Some(GoalSlashControl::Status) => {
                sync_meta_from_shared_goal(params);
                match &params.session_meta.goal {
                    None => lines.push(sys(
                        "当前无 Goal。用法：/goal <目标>（交互确认）· /goal-auto <目标>（LLM 代确认）· pause|resume|clear|status",
                    )),
                    Some(g) => lines.push(sys(format!(
                        "Goal [{}] phase={} · {}\n正文上限章号：{} · 确认档：{}\n{}",
                        g.status.as_str(),
                        g.phase.as_str(),
                        g.objective,
                        g.body_chapter_limit_label(),
                        g.confirm.as_str(),
                        g.format_checklist(),
                    ))),
                }
                return true;
            }
            Some(GoalSlashControl::Clear) => {
                params.session_meta.goal = None;
                sync_shared_goal_from_meta(params);
                persist_goal(params);
                // 项目级记录一并清除，保证新开会话不冒出旧目标
                if let Ok(conn) = params.conn.lock() {
                    let repo = ProjectRepo::new(&conn);
                    let _ = repo.clear_project_goal(&params.project_id);
                }
                clear_all_goal_runtime_params(params);
                lines.push(sys("已清除 Goal。"));
                return true;
            }
            Some(GoalSlashControl::Pause) => {
                sync_meta_from_shared_goal(params);
                if let Some(g) = params.session_meta.goal.as_mut() {
                    if g.status == GoalStatus::Active {
                        g.status = GoalStatus::Paused;
                        sync_shared_goal_from_meta(params);
                        persist_goal(params);
                        lines.push(sys("Goal 已暂停。请输入 `/goal resume`"));
                    } else {
                        lines.push(sys(format!(
                            "Goal 当前状态为 {}，无需 pause。",
                            g.status.as_str()
                        )));
                    }
                } else {
                    lines.push(err("当前无 Goal"));
                }
                return true;
            }
            Some(GoalSlashControl::Resume) => {
                sync_meta_from_shared_goal(params);
                let Some(status) = params.session_meta.goal.as_ref().map(|g| g.status) else {
                    lines.push(err("当前无 Goal"));
                    return true;
                };
                if matches!(status, GoalStatus::Paused | GoalStatus::Blocked) {
                    if let Some(g) = params.session_meta.goal.as_mut() {
                        g.status = GoalStatus::Active;
                        g.block_reason.clear();
                        if matches!(g.phase, GoalPhase::Blocked | GoalPhase::Complete) {
                            g.phase = if g.items.is_empty() {
                                GoalPhase::Planning
                            } else {
                                GoalPhase::Executing
                            };
                        }
                    }
                    // 保留审计红旗：清零配额后若仍红则再派修补，勿抹红旗假完成。
                    reset_goal_continue_quotas(params);
                    sync_shared_goal_from_meta(params);
                    persist_goal(params);
                    lines.push(sys(
                        "Goal 已恢复：已重置修补/交付/裁判等继续配额（保留审计红旗），开始续跑…",
                    ));
                    maybe_continue_goal(
                        ui_mode,
                        lines,
                        turn,
                        params,
                        &params.tools.clone(),
                        gen_tx,
                        follow_bottom,
                    );
                } else if status == GoalStatus::Active {
                    reset_goal_continue_quotas(params);
                    sync_shared_goal_from_meta(params);
                    persist_goal(params);
                    lines.push(sys(
                        "Goal 已是 active：已重置修补/交付/裁判等继续配额（保留审计红旗），尝试续跑…",
                    ));
                    maybe_continue_goal(
                        ui_mode,
                        lines,
                        turn,
                        params,
                        &params.tools.clone(),
                        gen_tx,
                        follow_bottom,
                    );
                } else {
                    lines.push(sys(format!(
                        "Goal 已结束（{}），请 /goal 或 /goal-auto <新目标>。",
                        status.as_str()
                    )));
                }
                return true;
            }
            None => {}
        }

        // 设新目标 = 硬重启会话 Goal（不清世界库）
        let snap_pre = build_domain_snapshot(params);
        let current_ch = snap_pre.current_chapter_no.max(1);
        let has_body = snap_pre.current_chapter_has_body;
        let mut goal = build_goal_from_objective_ex(
            arg,
            current_ch,
            has_body,
            new_confirm,
        );
        // 目标未写明卷数时，尝试用逆向卷纲蓝本 volumes 长度作交付下限
        if goal.outline_volumes_target.is_none() {
            if let Ok(conn) = params.conn.lock() {
                let repo = ProjectRepo::new(&conn);
                if let Ok(Some(n)) = reverse_volumes_count(&repo, &params.project_id) {
                    if n > 1 {
                        goal.outline_volumes_target = Some(n);
                    }
                }
            }
        }
        params.session_meta.goal = Some(goal.clone());
        clear_all_goal_runtime_params(params);
        sync_shared_goal_from_meta(params);
        persist_goal(params);
        lines.push(sys(format!(
            "已新建 Goal（{}）· phase=planning · 正文上限章号 {} · 确认档 {}\n开始制定计划…",
            goal.short_objective(40),
            goal.body_chapter_limit_label(),
            goal.confirm.as_str(),
        )));
        let _ = params.session_store.append(
            &params.session_meta.id,
            &TranscriptEvent::new(
                *turn,
                TranscriptKind::System,
                format!("Goal set ({}): {}", goal.confirm.as_str(), goal.objective),
            ),
        );
        maybe_continue_goal(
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

    if message.starts_with("__CRAFT__") {
        match list_crafts_summary(params) {
            Ok(msg) => lines.push(sys(msg)),
            Err(e) => lines.push(err(e)),
        }
        return true;
    }

    if message.starts_with("__USAGE__") {
        match usage_summary(params) {
            Ok(msg) => lines.push(sys(msg)),
            Err(e) => lines.push(err(e)),
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__SCENE__") {
        let arg = arg.trim();
        match handle_scene_cmd(params, arg) {
            Ok(msg) => lines.push(sys(msg)),
            Err(e) => lines.push(err(e)),
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__CHARACTER__") {
        let arg = arg.trim();
        match handle_character_cmd(params, arg) {
            Ok(msg) => lines.push(sys(msg)),
            Err(e) => lines.push(err(e)),
        }
        return true;
    }

    if let Some(arg) = message.strip_prefix("__MODEL__") {
        let arg = arg.trim();
        if arg.is_empty() {
            let mut names: Vec<_> = params.llm_profiles.keys().cloned().collect();
            names.sort();
            let mut out = String::from("模型 profiles：\n");
            for n in &names {
                let mark = if n == &params.active_profile {
                    "*"
                } else {
                    " "
                };
                if let Some(p) = params.llm_profiles.get(n) {
                    out.push_str(&format!(
                        " {mark} {n} — {}/{}\n",
                        p.provider, p.model
                    ));
                }
            }
            out.push_str(&format!(
                "当前 default：{} → {}/{}\n",
                params.active_profile, params.status.provider, params.status.model
            ));
            let overrides: Vec<_> = params
                .llm_routing
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            if !overrides.is_empty() {
                let mut o = overrides;
                o.sort();
                out.push_str(&format!("路由覆盖：{}", o.join(", ")));
            } else {
                out.push_str("路由：全部跟随 default（空字符串）");
            }
            lines.push(sys(out));
        } else {
            match params.llm_profiles.get(arg).cloned() {
                None => {
                    let mut names: Vec<_> = params.llm_profiles.keys().cloned().collect();
                    names.sort();
                    lines.push(err(format!(
                        "未知 profile「{arg}」。可用：{}",
                        names.join(", ")
                    )));
                }
                Some(profile) => match llm_setup::build_llm_provider(
                    &profile,
                    &params.llm_http_proxy,
                ) {
                    Ok((provider_name, provider)) => {
                        params.provider = provider.clone();
                        params.shared_llm.set_with_sampling(
                            provider.clone(),
                            profile.model.clone(),
                            profile.temperature,
                            profile.extra_body_json(),
                        );
                        params.active_profile = arg.to_string();
                        params.llm_default = arg.to_string();
                        params.status.profile = arg.to_string();
                        params.status.model = profile.model.clone();
                        params.status.provider = provider_name.clone();
                        // 空路由用途跟随新 default
                        for purpose in [
                            "main",
                            "worldbuild",
                            "outline",
                            "body",
                            "maintain",
                            "character",
                            "shuangdian",
                            "editor",
                            "polish",
                            "drive",
                            "drive_prose",
                        ] {
                            if routing_follows_default(params, purpose) {
                                params
                                    .thread_providers
                                    .insert(purpose.to_string(), provider.clone());
                                let agent = match purpose {
                                    "worldbuild" => Some(&params.worldbuild_agent),
                                    "outline" => Some(&params.outline_agent),
                                    "body" => Some(&params.body_agent),
                                    "maintain" => Some(&params.maintain_agent),
                                    "character" => Some(&params.character_agent),
                                    "shuangdian" => Some(&params.shuangdian_agent),
                                    "editor" => Some(&params.editor_agent),
                                    "polish" => Some(&params.polish_agent),
                                    "drive" => Some(&params.drive_agent),
                                    "drive_prose" => None, // 仅 provider；采样在 run_turn 覆盖
                                    _ => Some(&params.agent),
                                };
                                if let Some(a) = agent {
                                    a.set_sampling(
                                        profile.model.clone(),
                                        provider_name.clone(),
                                        profile.temperature,
                                        profile.extra_body_json(),
                                    );
                                }
                            }
                        }
                        lines.push(sys(format!(
                            "已切换 default → {}（{}/{}）；已钉死的 routing 不受影响",
                            arg, params.status.provider, params.status.model
                        )));
                    }
                    Err(e) => lines.push(err(e.to_string())),
                },
            }
        }
        return true;
    }

    false
}
