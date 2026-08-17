//! 建设定 lore / worldbuild_state / project_goal。
use super::*;

impl<'a> ProjectRepo<'a> {

    pub fn upsert_lore_entry(
        &self,
        project_id: &str,
        entry_type: &str,
        title: &str,
        content: &str,
        meta_json: &str,
    ) -> Result<LoreEntry, DbError> {
        if let Some(existing) = self.find_lore_by_type_title(project_id, entry_type, title)? {
            self.conn.execute(
                "UPDATE lore_entries SET content = ?1, meta_json = ?2, updated_at = datetime('now') WHERE id = ?3",
                rusqlite::params![content, meta_json, existing.id],
            )?;
            Ok(LoreEntry {
                id: existing.id,
                project_id: project_id.to_string(),
                entry_type: entry_type.to_string(),
                title: title.to_string(),
                content: content.to_string(),
                meta_json: meta_json.to_string(),
            })
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                "INSERT INTO lore_entries (id, project_id, entry_type, title, content, meta_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![id, project_id, entry_type, title, content, meta_json],
            )?;
            Ok(LoreEntry {
                id,
                project_id: project_id.to_string(),
                entry_type: entry_type.to_string(),
                title: title.to_string(),
                content: content.to_string(),
                meta_json: meta_json.to_string(),
            })
        }
    }


    pub fn find_lore_by_type_title(
        &self,
        project_id: &str,
        entry_type: &str,
        title: &str,
    ) -> Result<Option<LoreEntry>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, entry_type, title, content, meta_json FROM lore_entries
             WHERE project_id = ?1 AND entry_type = ?2 AND title = ?3 LIMIT 1",
        )?;
        let mut rows = stmt.query_map(rusqlite::params![project_id, entry_type, title], |row| {
            Ok(LoreEntry {
                id: row.get(0)?,
                project_id: row.get(1)?,
                entry_type: row.get(2)?,
                title: row.get(3)?,
                content: row.get(4)?,
                meta_json: row.get(5)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    pub fn list_lore_entries(
        &self,
        project_id: &str,
        entry_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LoreEntry>, DbError> {
        if let Some(t) = entry_type {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, entry_type, title, content, meta_json FROM lore_entries
                 WHERE project_id = ?1 AND entry_type = ?2 ORDER BY updated_at DESC LIMIT ?3",
            )?;
            let rows = stmt.query_map(rusqlite::params![project_id, t, limit as i64], |row| {
                Ok(LoreEntry {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    entry_type: row.get(2)?,
                    title: row.get(3)?,
                    content: row.get(4)?,
                    meta_json: row.get(5)?,
                })
            })?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, entry_type, title, content, meta_json FROM lore_entries
                 WHERE project_id = ?1 ORDER BY updated_at DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(rusqlite::params![project_id, limit as i64], |row| {
                Ok(LoreEntry {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    entry_type: row.get(2)?,
                    title: row.get(3)?,
                    content: row.get(4)?,
                    meta_json: row.get(5)?,
                })
            })?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        }
    }

    /// 仅 id/type/title（不含 content），供正文阶段标题清单注入，避免整库读正文。
    pub fn list_lore_entry_titles(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<(String, String, String)>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, entry_type, title FROM lore_entries
             WHERE project_id = ?1 ORDER BY updated_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![project_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    /// 按 id 列表查设定条目，返回顺序与传入 ids 一致；缺失 id 跳过。
    /// IN 查询不保序，此处按 ids 重排（正文生成按章引用注入用）。
    pub fn list_lore_entries_by_ids(
        &self,
        project_id: &str,
        ids: &[&str],
    ) -> Result<Vec<LoreEntry>, DbError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let unique: Vec<&str> = {
            let mut seen: Vec<&str> = Vec::new();
            for id in ids {
                if !seen.contains(id) {
                    seen.push(*id);
                }
            }
            seen
        };
        let placeholders = vec!["?"; unique.len()].join(",");
        let sql = format!(
            "SELECT id, project_id, entry_type, title, content, meta_json FROM lore_entries
             WHERE project_id = ?1 AND id IN ({placeholders})"
        );
        let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(unique.len() + 1);
        params.push(&project_id);
        for id in &unique {
            params.push(id);
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok(LoreEntry {
                id: row.get(0)?,
                project_id: row.get(1)?,
                entry_type: row.get(2)?,
                title: row.get(3)?,
                content: row.get(4)?,
                meta_json: row.get(5)?,
            })
        })?;
        let found: Vec<LoreEntry> = rows.filter_map(|r| r.ok()).collect();
        // 按传入 ids 顺序重排
        let mut out = Vec::with_capacity(found.len());
        for id in &unique {
            if let Some(e) = found.iter().find(|e| &e.id == id) {
                out.push(e.clone());
            }
        }
        Ok(out)
    }

    pub fn count_lore_entries(
        &self,
        project_id: &str,
        entry_type: Option<&str>,
    ) -> Result<usize, DbError> {
        let n: i64 = if let Some(t) = entry_type {
            self.conn.query_row(
                "SELECT COUNT(*) FROM lore_entries WHERE project_id = ?1 AND entry_type = ?2",
                rusqlite::params![project_id, t],
                |row| row.get(0),
            )?
        } else {
            self.conn.query_row(
                "SELECT COUNT(*) FROM lore_entries WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )?
        };
        Ok(n as usize)
    }


    pub fn get_worldbuild_state(
        &self,
        project_id: &str,
    ) -> Result<Option<WorldbuildState>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT project_id, status, progress_json FROM worldbuild_state WHERE project_id = ?1",
        )?;
        let mut rows = stmt.query_map([project_id], |row| {
            Ok(WorldbuildState {
                project_id: row.get(0)?,
                status: row.get(1)?,
                progress_json: row.get(2)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    pub fn upsert_worldbuild_state(&self, state: &WorldbuildState) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO worldbuild_state (project_id, status, progress_json, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(project_id) DO UPDATE SET
               status = excluded.status,
               progress_json = excluded.progress_json,
               updated_at = datetime('now')",
            rusqlite::params![state.project_id, state.status, state.progress_json],
        )?;
        Ok(())
    }


    /// 项目级 Goal：读最近一次持久化的 ThreadGoal（整体 JSON）；无记录或解析失败返回 None。
    pub fn get_project_goal(
        &self,
        project_id: &str,
    ) -> Result<Option<ThreadGoal>, DbError> {
        let row: Option<String> = self
            .conn
            .query_row(
                "SELECT goal_json FROM project_goal WHERE project_id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(json) = row else { return Ok(None) };
        if json.trim().is_empty() || json.trim() == "{}" {
            return Ok(None);
        }
        match serde_json::from_str::<ThreadGoal>(&json) {
            Ok(g) => Ok(Some(g)),
            Err(_) => Ok(None),
        }
    }


    /// 项目级 Goal：整体序列化写入（后写覆盖）。
    pub fn set_project_goal(
        &self,
        project_id: &str,
        goal: &ThreadGoal,
    ) -> Result<(), DbError> {
        let json = serde_json::to_string(goal).map_err(|e| DbError::Message(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO project_goal (project_id, goal_json, updated_at)
             VALUES (?1, ?2, datetime('now'))
             ON CONFLICT(project_id) DO UPDATE SET
               goal_json = excluded.goal_json,
               updated_at = datetime('now')",
            rusqlite::params![project_id, json],
        )?;
        Ok(())
    }


    /// 项目级 Goal：清除（/goal clear 时调用）。
    pub fn clear_project_goal(&self, project_id: &str) -> Result<(), DbError> {
        self.conn
            .execute("DELETE FROM project_goal WHERE project_id = ?1", [project_id])?;
        Ok(())
    }


    /// 建设定写回：只应用 state_changes，不写 outputs。
    pub fn commit_worldbuild_pending(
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
                if let Err(msg) = worldbuild_body_guard(change) {
                    skipped += 1;
                    warnings.push(format!(
                        "跳过过短 {}/{}: {msg}",
                        change.entity, change.action
                    ));
                    continue;
                }
                match repo.apply_one_change(project_id, change, default_scene_id) {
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
                        let msg = e.to_string();
                        if msg.contains("与已入库一致") {
                            warnings.push(format!(
                                "与已入库一致，跳过 {}/{}: {}",
                                change.entity, change.action, change.summary
                            ));
                        } else {
                            warnings.push(format!(
                                "跳过失败 {}/{}: {e}",
                                change.entity, change.action
                            ));
                        }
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


    /// 生成 WORLD.md 硬约束摘要（≤ max_bytes）。
    pub fn render_world_md_summary(
        &self,
        project_id: &str,
        max_bytes: usize,
    ) -> Result<String, DbError> {
        let mut out = String::from("# 世界观\n\n");
        let types = [
            ("premise", "类型·卖点·主旨"),
            ("power_system", "力量体系"),
            ("world_rule", "世界规则"),
            ("society", "社会与经济"),
            ("geography", "地理"),
            ("faction", "势力"),
            ("conflict_seed", "冲突种子"),
            ("background", "初始背景"),
            ("timeline", "大事年表"),
        ];
        for (ty, title) in types {
            let entries = self.list_lore_entries(project_id, Some(ty), 20)?;
            if entries.is_empty() {
                continue;
            }
            out.push_str(&format!("## {title}\n\n"));
            for e in entries {
                out.push_str(&format!("### {}\n\n{}\n\n", e.title, e.content));
            }
        }
        if out.as_bytes().len() > max_bytes {
            let mut truncated = String::new();
            for ch in out.chars() {
                if truncated.as_bytes().len() + ch.len_utf8() > max_bytes.saturating_sub(3) {
                    break;
                }
                truncated.push(ch);
            }
            truncated.push('…');
            return Ok(truncated);
        }
        Ok(out)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;

    #[test]
    fn list_lore_entries_by_ids_preserves_input_order() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("lore.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let e1 = repo
            .upsert_lore_entry(&p.id, "power_system", "灵气", "灵气浓度决定修行上限。", "{}")
            .unwrap();
        let e2 = repo
            .upsert_lore_entry(&p.id, "world_rule", "禁空令", "城内禁止飞行。", "{}")
            .unwrap();
        let e3 = repo
            .upsert_lore_entry(&p.id, "faction", "青云宗", "正道第一宗门。", "{}")
            .unwrap();

        // 故意乱序传入，期望按传入顺序返回
        let ids = [e2.id.as_str(), e1.id.as_str(), e3.id.as_str()];
        let out = repo.list_lore_entries_by_ids(&p.id, &ids).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].title, "禁空令");
        assert_eq!(out[1].title, "灵气");
        assert_eq!(out[2].title, "青云宗");

        // 空输入
        assert!(repo.list_lore_entries_by_ids(&p.id, &[]).unwrap().is_empty());

        // 去重：重复 id 只返回一次
        let dup = [e1.id.as_str(), e1.id.as_str()];
        let out = repo.list_lore_entries_by_ids(&p.id, &dup).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].title, "灵气");
    }
}
