//! 爽点 Agent 写回：仅 outline_volume / outline_chapter 的爽点字段，及可选 crafts_shuangdian。

use crate::{DbError, ProjectRepo};
use xujing_core::{
    CraftExtractKind, CraftProfileRow, PendingWriteback, StateChange, WritebackError,
    WritebackResult,
};

impl ProjectRepo<'_> {
    /// 爽点线程确认入库。
    pub fn commit_shuangdian_pending(
        &self,
        project_id: &str,
        pending: &mut PendingWriteback,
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
                match repo.apply_shuangdian_agent_change(project_id, change) {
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

    pub(crate) fn apply_shuangdian_agent_change(
        &self,
        project_id: &str,
        change: &StateChange,
    ) -> Result<bool, DbError> {
        let entity = change.entity.to_ascii_lowercase();
        let action = change.action.to_ascii_lowercase();
        match (entity.as_str(), action.as_str()) {
            ("outline_volume", "upsert") | ("outline_volume", "update") => {
                self.patch_volume_shuangdian(project_id, &change.payload)?;
                Ok(true)
            }
            ("outline_chapter", "upsert") | ("outline_chapter", "update") => {
                self.patch_chapter_shuangdian(project_id, &change.payload)?;
                Ok(true)
            }
            ("craft_shuangdian", "upsert") | ("craft_shuangdian", "update") => {
                self.upsert_agent_shuangdian_craft(project_id, &change.payload)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn resolve_active_doc_id(&self, project_id: &str, payload: &serde_json::Value) -> Result<String, DbError> {
        if let Some(id) = payload
            .get("doc_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Ok(id);
        }
        let st = self.get_outline_state(project_id)?;
        st.and_then(|s| s.active_doc_id)
            .ok_or_else(|| DbError::Message("无 active_doc：请先 /agent outline 建大纲".into()))
    }

    fn patch_volume_shuangdian(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let doc_id = self.resolve_active_doc_id(project_id, payload)?;
        let volume_no = payload
            .get("volume_no")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(1);
        let shuang = payload
            .get("shuangdian_json")
            .or_else(|| payload.get("shuangdian"))
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("[]").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "[]".into());
        let n = self.conn.execute(
            "UPDATE outline_volumes SET shuangdian_json = ?1, updated_at = datetime('now')
             WHERE doc_id = ?2 AND volume_no = ?3",
            rusqlite::params![shuang, doc_id, volume_no],
        )?;
        if n == 0 {
            return Err(DbError::Message(format!(
                "卷{volume_no}不存在，请先由大纲写卷纲"
            )));
        }
        Ok(())
    }

    fn patch_chapter_shuangdian(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let doc_id = self.resolve_active_doc_id(project_id, payload)?;
        let chapter_no = payload
            .get("chapter_no")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(1);
        let shuang = payload
            .get("shuangdian")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if shuang.is_empty() {
            return Err(DbError::Message(format!(
                "第{chapter_no}章 shuangdian 不能为空（调节章请写明意图）"
            )));
        }
        let n = self.conn.execute(
            "UPDATE outline_chapters SET shuangdian = ?1, updated_at = datetime('now')
             WHERE doc_id = ?2 AND chapter_no = ?3",
            rusqlite::params![shuang, doc_id, chapter_no],
        )?;
        if n == 0 {
            return Err(DbError::Message(format!(
                "第{chapter_no}章不存在，请先由大纲写章纲"
            )));
        }
        Ok(())
    }

    fn upsert_agent_shuangdian_craft(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), DbError> {
        let title = payload
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("本书爽点计划")
            .trim()
            .to_string();
        let prompt_block = payload
            .get("prompt_block")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if prompt_block.is_empty() {
            return Err(DbError::Message(
                "craft_shuangdian 须含非空 prompt_block".into(),
            ));
        }
        let one_liner = payload
            .get("one_liner")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let profile_json = payload
            .get("profile_json")
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("{}").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| {
                serde_json::json!({
                    "source": "agent:project_plan",
                    "prompt_block": prompt_block,
                })
                .to_string()
            });
        let craft = CraftProfileRow {
            title,
            source_path: "agent:project_plan".into(),
            one_liner,
            style_path: "爽点·本书计划".into(),
            prompt_block,
            profile_json,
            ..Default::default()
        };
        self.upsert_craft_profile(CraftExtractKind::Shuangdian, project_id, &craft)?;
        Ok(())
    }
}
