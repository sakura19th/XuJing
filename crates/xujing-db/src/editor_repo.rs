//! Editor 统一写回：单事务按实体分域 apply。

use crate::maintain_write_block::maintain_changes_need_snapshot;
use crate::ProjectRepo;
use std::path::Path;
use xujing_core::{
    PendingWriteback, StateChange, WorldSnapshotStore, WritebackError, WritebackResult,
};

impl ProjectRepo<'_> {
    /// 编辑统一入库：单事务分域 apply（character/outline/body/worldbuild/maintain/shuangdian）。
    pub fn commit_editor_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
        default_scene_id: Option<&str>,
        xujing_dir: Option<&Path>,
        world_db: Option<&Path>,
    ) -> Result<WritebackResult, WritebackError> {
        let mut warnings = Vec::new();
        if maintain_changes_need_snapshot(&pending.state_changes) {
            if let (Some(xj), Some(db)) = (xujing_dir, world_db) {
                match WorldSnapshotStore::new(xj) {
                    Ok(store) => match store.save_from_db(db) {
                        Ok(info) => warnings.push(format!("已快照 {}", info.id)),
                        Err(e) => {
                            return Err(WritebackError::Commit(format!("删前快照失败: {e}")));
                        }
                    },
                    Err(e) => {
                        return Err(WritebackError::Commit(format!("快照目录失败: {e}")));
                    }
                }
            } else {
                warnings.push("含 delete/merge 但未提供快照路径，已跳过快照".into());
            }
        }

        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;

        let (applied, skipped, mut apply_warnings) = {
            let repo = ProjectRepo::new(&tx);
            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut apply_warnings = Vec::new();
            for change in &pending.state_changes.changes {
                match repo.apply_editor_change(project_id, change, default_scene_id) {
                    Ok(true) => applied += 1,
                    Ok(false) => {
                        skipped += 1;
                        apply_warnings.push(format!(
                            "跳过未知动作 {}/{}: {}",
                            change.entity, change.action, change.summary
                        ));
                    }
                    Err(e) => {
                        skipped += 1;
                        apply_warnings.push(format!(
                            "跳过失败 {}/{}: {e}",
                            change.entity, change.action
                        ));
                    }
                }
            }
            (applied, skipped, apply_warnings)
        };

        tx.commit()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;
        pending.committed = true;
        warnings.append(&mut apply_warnings);
        warnings.extend(pending.state_changes.warnings.iter().cloned());
        Ok(WritebackResult {
            output_id: String::new(),
            applied,
            skipped,
            warnings,
        })
    }

    pub(crate) fn apply_editor_change(
        &self,
        project_id: &str,
        change: &StateChange,
        default_scene_id: Option<&str>,
    ) -> Result<bool, crate::DbError> {
        match classify_editor_apply_domain(change) {
            EditorApplyDomain::Character => {
                self.apply_character_agent_change(project_id, change, default_scene_id)
            }
            EditorApplyDomain::Outline => self.apply_outline_change(project_id, change),
            EditorApplyDomain::Body => {
                self.apply_body_change(project_id, change, default_scene_id)
            }
            EditorApplyDomain::Worldbuild => {
                self.apply_one_change(project_id, change, default_scene_id)
            }
            EditorApplyDomain::Maintain => {
                self.apply_maintain_change(project_id, change, default_scene_id)
            }
            EditorApplyDomain::Shuangdian => self.apply_shuangdian_agent_change(project_id, change),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum EditorApplyDomain {
    Character,
    Outline,
    Body,
    Worldbuild,
    Maintain,
    Shuangdian,
}

fn classify_editor_apply_domain(change: &StateChange) -> EditorApplyDomain {
    let entity = change.entity.to_ascii_lowercase();
    let action = change.action.to_ascii_lowercase();
    if matches!(action.as_str(), "delete" | "merge") {
        return EditorApplyDomain::Maintain;
    }
    if entity == "craft_shuangdian"
        || ((entity == "outline_volume" || entity == "outline_chapter")
            && payload_has_shuangdian(&change.payload))
    {
        return EditorApplyDomain::Shuangdian;
    }
    match entity.as_str() {
        "character" | "relationship" => EditorApplyDomain::Character,
        "outline_doc" | "outline_master" | "outline_volume" | "outline_chapter"
        | "outline_beat" | "outline_ref" | "outline_state" => EditorApplyDomain::Outline,
        "chapter_body" | "character_state" | "writing_state" | "event" | "item"
        | "item_state" | "faction_state" => EditorApplyDomain::Body,
        "lore_entry" | "scene" | "worldbuild_state" => EditorApplyDomain::Worldbuild,
        _ => EditorApplyDomain::Body,
    }
}

fn payload_has_shuangdian(payload: &serde_json::Value) -> bool {
    if let Some(obj) = payload.as_object() {
        for k in obj.keys() {
            let lower = k.to_ascii_lowercase();
            if lower.contains("shuangdian") || lower == "爽点" {
                return true;
            }
        }
        // 字符串值里带爽点标记
        for v in obj.values() {
            if let Some(s) = v.as_str() {
                if s.contains("爽点") || s.to_ascii_lowercase().contains("shuangdian") {
                    return true;
                }
            }
        }
    }
    false
}
