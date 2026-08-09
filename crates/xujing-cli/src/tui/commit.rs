//! 写库：do_commit 按线程域落库。
use super::*;

/// do_commit 结果：写库摘要 + 是否「拟写入含 chapter_body 但未入库」。
pub(crate) struct CommitOutcome {
    pub msg: String,
    /// 拟写入含 chapter_body 但写库失败（正文过短/解析为空/缺 outline_chapter_id 等）。
    /// 编排据此**不**标记「Drive 已采纳入库」，并计入 Goal 交付失败（≤2 次后暂停）。
    pub body_failed: bool,
}

pub(crate) fn do_commit(
    params: &mut RunParams,
    pending: &mut PendingWriteback,
    turn: u32,
) -> Result<CommitOutcome, String> {
    let is_editor = params.status.agent_thread == "editor";
    let is_wb = params.status.agent_thread == "worldbuild";
    let is_outline = params.status.agent_thread == "outline";
    let is_body = params.status.agent_thread == "body";
    let is_polish = params.status.agent_thread == "polish";
    let is_drive = params.status.agent_thread == "drive";
    let is_maintain = params.status.agent_thread == "maintain";
    let is_character = params.status.agent_thread == "character";
    let is_shuangdian = params.status.agent_thread == "shuangdian";
    let mut sync_world_md = false;
    let mut body_failed;
    let mut msg;
    {
        let conn = params.conn.lock().map_err(|e| e.to_string())?;
        let repo = ProjectRepo::new(&conn);
        let mut result = if is_editor {
            let xujing_dir = params.project_root.join(".xujing");
            repo.commit_editor_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
                Some(xujing_dir.as_path()),
                Some(params.db_path.as_path()),
            )
            .map_err(|e| e.to_string())?
        } else if is_wb {
            sync_world_md = pending.state_changes.changes.iter().any(|c| {
                c.entity.eq_ignore_ascii_case("lore_entry")
                    && c.payload
                        .get("entry_type")
                        .or_else(|| c.payload.get("type"))
                        .and_then(|v| v.as_str())
                        .map(|t| {
                            matches!(
                                t,
                                "premise"
                                    | "power_system"
                                    | "world_rule"
                                    | "society"
                                    | "geography"
                                    | "faction"
                                    | "conflict_seed"
                                    | "background"
                                    | "timeline"
                            )
                        })
                        .unwrap_or(false)
            });
            repo.commit_worldbuild_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
            )
            .map_err(|e| e.to_string())?
        } else if is_outline {
            repo.commit_outline_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
            )
            .map_err(|e| e.to_string())?
        } else if is_body || is_polish || is_drive {
            if is_drive {
                apply_drive_accept_outline_with_repo(&repo, params, pending)?;
            }
            repo.commit_body_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
            )
            .map_err(|e| e.to_string())?
        } else if is_maintain {
            let xujing_dir = params.project_root.join(".xujing");
            repo.commit_maintain_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
                Some(xujing_dir.as_path()),
                Some(params.db_path.as_path()),
            )
            .map_err(|e| e.to_string())?
        } else if is_character {
            repo.commit_character_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
            )
            .map_err(|e| e.to_string())?
        } else if is_shuangdian {
            repo.commit_shuangdian_pending(&params.project_id, pending)
                .map_err(|e| e.to_string())?
        } else {
            repo.commit_pending(
                &params.project_id,
                pending,
                params.default_scene_id.as_deref(),
            )
            .map_err(|e| e.to_string())?
        };

        // 正文写章：拟写入含 chapter_body 但写库跳过/失败 → 视为正文未交付。
        body_failed = pending
            .state_changes
            .changes
            .iter()
            .any(|c| c.entity == "chapter_body")
            && result
                .warnings
                .iter()
                .any(|w| w.contains("chapter_body") && w.contains("跳过失败"));

        if is_wb || is_editor {
            let (checklist, _) = xujing_db::load_checklist(&params.project_root);
            if let Err(e) =
                xujing_db::reevaluate_and_persist(&repo, &params.project_id, &checklist)
            {
                result
                    .warnings
                    .push(format!("建设定进度回写失败: {e}"));
            }
            if sync_world_md {
                if let Ok(md) = repo.render_world_md_summary(&params.project_id, 8 * 1024) {
                    let path = params.project_root.join("WORLD.md");
                    let _ = std::fs::write(&path, md);
                }
            }
        }
        if is_outline || is_editor {
            let (checklist, _) = xujing_db::load_outline_checklist(&params.project_root);
            if let Err(e) =
                xujing_db::reevaluate_outline_and_persist(&repo, &params.project_id, &checklist)
            {
                result
                    .warnings
                    .push(format!("大纲进度回写失败: {e}"));
            }
        }
        if is_body || is_polish || is_editor {
            let (checklist, _) = xujing_db::load_body_checklist(&params.project_root);
            if let Err(e) =
                xujing_db::reevaluate_body_and_persist(&repo, &params.project_id, &checklist)
            {
                result
                    .warnings
                    .push(format!("写作进度回写失败: {e}"));
            }
        }

        // 解析阶段警告并入 commit 摘要
        for w in &pending.state_changes.warnings {
            if !result.warnings.iter().any(|x| x == w) {
                result.warnings.push(w.clone());
            }
        }

        msg = if is_editor {
            format!("已由 editor 统一写入：{} 条变更", result.applied)
        } else if is_wb {
            format!("已写入设定：{} 条变更", result.applied)
        } else if is_outline {
            format!("已写入大纲：{} 条变更", result.applied)
        } else if is_polish {
            format!(
                "已写入润色正文：{} 条变更。若与章纲/卷纲方向有偏差，可说「更新纲领」或 /agent outline 回改；默认不改。",
                result.applied
            )
        } else if is_body {
            format!(
                "已写入正文与世界状态：{} 条变更。若与章纲/卷纲方向有偏差，可说「更新纲领」或 /agent outline 回改；默认不改。",
                result.applied
            )
        } else if is_character {
            format!("已写入人物/关系：{} 条变更", result.applied)
        } else if is_shuangdian {
            format!("已写入爽点：{} 条变更", result.applied)
        } else if is_maintain {
            format!("已写入维护变更：{} 条变更", result.applied)
        } else {
            format!("已写入数据库：叙事 + {} 条变更", result.applied)
        };
        let mut skip_hints: Vec<String> = Vec::new();
        if result.skipped > 0 {
            msg.push_str(&format!("（跳过 {}）", result.skipped));
        }
        if !result.warnings.is_empty() {
            let preview: Vec<&str> = result
                .warnings
                .iter()
                .take(3)
                .map(|s| s.as_str())
                .collect();
            msg.push_str("；");
            msg.push_str(&preview.join("；"));
            if result.warnings.len() > 3 {
                msg.push_str(&format!("…等{}条警告", result.warnings.len()));
            }
            skip_hints = result
                .warnings
                .iter()
                .filter(|w| {
                    w.contains("过短")
                        || w.contains("跳过")
                        || w.contains("outline_volume")
                        || w.contains("卷")
                })
                .cloned()
                .take(8)
                .collect();
        }
        // 写库完成后再 checkpoint，保证快照主库文件含本轮全部写入（WAL 模式）
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        drop(repo);
        drop(conn);
        params.goal_last_commit_skip_hints = skip_hints;
        // 正文未入库时显式提示，禁止被「已入库」文案掩盖
        if body_failed {
            msg.push_str(" · chapter_body 未入库（正文写库失败）");
        }
        // Goal 修订项：记录本项成功写库，供 ready 门闩与裁判证据
        if result.applied > 0 && !body_failed {
            if params.status.agent_thread == "drive" {
                if let Some(d) = params.session_meta.drive.as_mut() {
                    d.stage = DriveStage::Done;
                }
                persist_drive_runtime(params);
                msg.push_str(" · Drive 已采纳入库");
            }
            if let Some(item_id) = params.goal_active_item_id.clone() {
                if !params
                    .goal_committed_item_ids
                    .iter()
                    .any(|id| id == &item_id)
                {
                    params.goal_committed_item_ids.push(item_id.clone());
                }
                let mut evidence = format!("计划项 [{item_id}] {msg}");
                let summaries = pending.change_summaries();
                for s in summaries.iter().take(6) {
                    evidence.push('\n');
                    evidence.push_str(s);
                }
                if summaries.len() > 6 {
                    evidence.push_str(&format!("\n…共 {} 条变更摘要", summaries.len()));
                }
                if evidence.chars().count() > 1200 {
                    evidence = evidence.chars().take(1200).collect::<String>() + "…";
                }
                params.goal_last_commit_evidence = evidence;

                // 审计红灯自动修补：bump 轮次并清审计旗，下一轮 ForceAudit
                let is_audit_fix = params.goal_audit_fix_active.as_ref() == Some(&item_id);
                if is_audit_fix {
                    bump_audit_fix_rounds(params, &item_id);
                    let item = params
                        .session_meta
                        .goal
                        .as_ref()
                        .and_then(|g| g.items.iter().find(|i| i.id == item_id).cloned());
                    if let Some(item) = item {
                        clear_audit_flags_after_fix(params, &item);
                        let rounds = audit_fix_rounds_of(params, &item_id);
                        let _ = params.session_store.append(
                            &params.session_meta.id,
                            &TranscriptEvent::new(
                                turn,
                                TranscriptKind::System,
                                format!(
                                    "Goal · 审计修补已写库（第 {rounds} 次），将自动再审计"
                                ),
                            ),
                        );
                    }
                    params.goal_audit_fix_active = None;
                }
            }
        }
    }

    refresh_worldbuild_status(params);
    refresh_outline_status(params);

    let snap = params
        .snapshot_store
        .save_from_db(&params.db_path)
        .map_err(|e| e.to_string())?;
    params.session_meta.current_snapshot_id = Some(snap.id.clone());
    params.session_meta.turn_count = turn;
    if params.session_meta.goal.is_some() {
        sync_goal_runtime_into_meta(params);
        sync_shared_goal_from_meta(params);
    }
    let _ = params.session_store.save_meta(&params.session_meta);
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(turn, TranscriptKind::SnapshotBound, format!("snapshot {}", snap.id))
            .with_snapshot(snap.id.clone()),
    );

    let mut out = format!(
        "{}；快照 {}…",
        msg,
        snap.id.chars().take(8).collect::<String>()
    );
    if is_wb && params.status.worldbuild_status == "complete" {
        out.push_str(" 建设定清单已完成，可用 /agent outline 整理大纲，或 /agent main 开始叙事。");
    }
    if is_outline && params.status.outline_status == "frozen" {
        out.push_str(" 大纲已冻结，可用 /write <章号>（Drive 默认）写正文，或 /agent body 自由写，或 /agent main 自由叙事。");
    }
    // commit 摘要写入 transcript（含跳过/过短警告），resume 可见
    let _ = params.session_store.append(
        &params.session_meta.id,
        &TranscriptEvent::new(turn, TranscriptKind::System, out.clone()),
    );
    Ok(CommitOutcome {
        msg: out,
        body_failed,
    })
}

