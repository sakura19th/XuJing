//! ui_pending
use super::*;


pub fn write_ui_pending(run_dir: &Path, ui: &ExtractUiPending) -> Result<(), EvolutionError> {
    let v = serde_json::to_value(ui)
        .map_err(|e| EvolutionError::Message(e.to_string()))?;
    write_json(run_dir.join("ui_pending.json"), &v)
}

pub fn load_ui_pending(run_dir: &Path) -> Result<ExtractUiPending, EvolutionError> {
    let text = std::fs::read_to_string(run_dir.join("ui_pending.json"))
        .map_err(|e| EvolutionError::Message(format!("读 ui_pending 失败：{e}")))?;
    serde_json::from_str(&text)
        .map_err(|e| EvolutionError::Message(format!("解析 ui_pending 失败：{e}")))
}

pub(super) fn load_pending_crafts(run_dir: &Path) -> Result<PendingCraftUpdate, EvolutionError> {
    let text = std::fs::read_to_string(run_dir.join("pending_crafts.json"))
        .map_err(|e| EvolutionError::Message(format!("读 pending_crafts 失败：{e}")))?;
    if let Ok(pending) = serde_json::from_str::<PendingCraftUpdate>(&text) {
        if pending.row.is_some() {
            return Ok(pending);
        }
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| EvolutionError::Message(format!("解析 pending_crafts 失败：{e}")))?;
    let source = load_checkpoint(run_dir)?
        .map(|c| c.source_path)
        .unwrap_or_default();
    if let Some(ws) = v.get("writing_style").or_else(|| v.get("row")) {
        let craft: WritingStyleCraft = serde_json::from_value(ws.clone())
            .map_err(|e| EvolutionError::Message(format!("解析 writing_style 失败：{e}")))?;
        return Ok(PendingCraftUpdate::writing_style(craft, source));
    }
    // 兼容旧 pending：从 style_profile 重建
    let profile_path = run_dir.join("style_profile.json");
    if profile_path.is_file() {
        let raw = std::fs::read_to_string(&profile_path)
            .map_err(|e| EvolutionError::Message(format!("读 style_profile 失败：{e}")))?;
        if let Some(profile) = parse_style_profile(&raw) {
            let key = if source.is_empty() {
                "extractor/unknown".into()
            } else {
                source.clone()
            };
            return Ok(PendingCraftUpdate::writing_style(
                profile_to_writing_style_row(&profile, &key),
                key,
            ));
        }
    }
    Err(EvolutionError::Message("pending_crafts 无 row/writing_style".into()))
}

/// 若处于 audit/confirm/done，同步恢复 UI；否则返回 None（需 LLM 续跑）。
pub fn try_restore_extract_ui(
    run_dir: &Path,
) -> Result<Option<ExtractResumeResult>, EvolutionError> {
    match infer_stage(run_dir) {
        ExtractStage::Done => Ok(Some(ExtractResumeResult::AlreadyDone {
            run_dir: run_dir.to_path_buf(),
        })),
        ExtractStage::Audit => {
            let ui = load_ui_pending(run_dir)?;
            Ok(Some(ExtractResumeResult::RestoreAudit {
                ui,
                run_dir: run_dir.to_path_buf(),
            }))
        }
        ExtractStage::Confirm => {
            let pending = load_pending_crafts(run_dir).or_else(|_| {
                load_ui_pending(run_dir).map(|ui| ui.pending)
            })?;
            Ok(Some(ExtractResumeResult::RestoreConfirm {
                pending,
                run_dir: run_dir.to_path_buf(),
            }))
        }
        _ => Ok(None),
    }
}
