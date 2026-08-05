//! 人物 Agent 写回：仅 character + relationship。

use crate::{DbError, ProjectRepo};
use xujing_core::{
    PendingWriteback, StateChange, WritebackError, WritebackResult,
};

impl ProjectRepo<'_> {
    /// 人物线程确认入库：只处理 character upsert 与 relationship upsert。
    pub fn commit_character_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
        default_scene_id: Option<&str>,
    ) -> Result<WritebackResult, WritebackError> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;

        let (applied, skipped, warnings) = {
            let repo = ProjectRepo::new(&tx);
            let mut applied = 0usize;
            let mut skipped = 0usize;
            let mut warnings = Vec::new();
            for change in &pending.state_changes.changes {
                match repo.apply_character_agent_change(project_id, change, default_scene_id) {
                    Ok(true) => applied += 1,
                    Ok(false) => {
                        skipped += 1;
                        warnings.push(format!(
                            "跳过未知动作 {}/{}: {}",
                            change.entity, change.action, change.summary
                        ));
                    }
                    Err(e) => {
                        skipped += 1;
                        warnings.push(format!(
                            "跳过失败 {}/{}: {e}",
                            change.entity, change.action
                        ));
                    }
                }
            }
            (applied, skipped, warnings)
        };

        tx.commit()
            .map_err(|e| WritebackError::Commit(e.to_string()))?;
        pending.committed = true;
        Ok(WritebackResult {
            output_id: String::new(),
            applied,
            skipped,
            warnings,
        })
    }

    pub(crate) fn apply_character_agent_change(
        &self,
        project_id: &str,
        change: &StateChange,
        default_scene_id: Option<&str>,
    ) -> Result<bool, DbError> {
        let entity = change.entity.to_ascii_lowercase();
        let action = change.action.to_ascii_lowercase();
        match (entity.as_str(), action.as_str()) {
            ("character", "upsert") | ("character", "update") => {
                self.upsert_character_from_payload(project_id, &change.payload)?;
                Ok(true)
            }
            ("relationship", "upsert") | ("relationship", "append") => {
                self.upsert_relationship(project_id, &change.payload)?;
                let _ = default_scene_id;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
