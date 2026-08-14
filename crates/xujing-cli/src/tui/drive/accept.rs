//! Drive 子模块。
use super::*;

/// 采纳正文：stage=Accepting 后渲染采纳 nudge 并启动生成轮（写库由编排层执行）。
pub(crate) fn start_drive_accept(
    params: &mut RunParams,
    ui_mode: &mut UiMode,
    lines: &mut Vec<ChatLine>,
    turn: &mut u32,
    tools: &Arc<ToolRegistry>,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
    follow_bottom: &mut bool,
) {
    let Some(drive) = params.session_meta.drive.clone() else {
        lines.push(err("Drive 状态丢失"));
        return;
    };
    if let Some(d) = params.session_meta.drive.as_mut() {
        d.stage = DriveStage::Accepting;
    }
    persist_drive_runtime(params);
    let nudge = render_drive_accept(
        &params.project_root,
        drive.chapter_no,
        &drive.prose_draft,
        &drive.beats_draft,
    );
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

pub(crate) fn apply_drive_accept_outline_with_repo(
    repo: &ProjectRepo<'_>,
    params: &RunParams,
    pending: &mut PendingWriteback,
) -> Result<(), String> {
    let Some(drive) = params.session_meta.drive.as_ref() else {
        return Ok(());
    };
    let chapter_no = drive.chapter_no;
    let title = parse_drive_title(&drive.prose_draft)
        .or_else(|| parse_drive_title(&drive.beats_draft))
        .unwrap_or_else(|| "未命名".into());
    let ending_hook = drive
        .beats_draft
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("ending_hook:")
                .or_else(|| l.trim().strip_prefix("ending_hook："))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default();
    let beats = parse_drive_beat_summaries(&drive.beats_draft);
    let core_event = beats
        .first()
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let chapter_id = repo
        .ensure_outline_chapter_for_drive(
            &params.project_id,
            chapter_no,
            &title,
            &core_event,
            &ending_hook,
        )
        .map_err(|e| e.to_string())?;
    let _ = repo.upsert_drive_beats(&chapter_id, &beats);
    let _ = repo.set_writing_chapter(&params.project_id, chapter_no, Some(chapter_id.as_str()), None);

    // 编排层确定性写入 chapter_body：正文 SSOT = 会话草稿，不依赖模型抄写整章。
    // 修正后即使模型拟写入把 body 抄错（空/过短/含 title 头），也以草稿为准。
    let (draft_title, body_plain) = split_prose_draft(&drive.prose_draft);
    let title = if draft_title.is_empty() { title } else { draft_title };
    if body_plain.trim().is_empty() {
        return Ok(());
    }
    let mut payload = serde_json::Map::new();
    payload.insert("chapter_no".into(), serde_json::json!(chapter_no));
    payload.insert("title".into(), serde_json::Value::String(title.clone()));
    payload.insert(
        "outline_chapter_id".into(),
        serde_json::Value::String(chapter_id),
    );
    payload.insert("body".into(), serde_json::Value::String(body_plain));
    payload.insert("status".into(), serde_json::Value::String("accepted".into()));

    let changes = &mut pending.state_changes.changes;
    let change = if let Some(existing) = changes
        .iter_mut()
        .find(|c| c.entity == "chapter_body")
    {
        // 保留模型附带的 word_count / audit_json / writing_card_json（若有）
        if let Some(obj) = existing.payload.as_object_mut() {
            for k in ["word_count", "audit_json", "writing_card_json"] {
                if let Some(v) = obj.remove(k) {
                    payload.insert(k.into(), v);
                }
            }
        }
        existing
    } else {
        changes.push(StateChange {
            entity: "chapter_body".into(),
            action: "upsert".into(),
            summary: String::new(),
            payload: serde_json::Value::Object(serde_json::Map::new()),
        });
        changes.last_mut().unwrap()
    };
    change.entity = "chapter_body".into();
    change.action = "upsert".into();
    change.summary = format!("第{chapter_no}章 {title}");
    change.payload = serde_json::Value::Object(payload);
    Ok(())
}
