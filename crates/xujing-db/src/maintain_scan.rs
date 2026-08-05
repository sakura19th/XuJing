//! 整库确定性体检（Maintain M0）。

use crate::{DbError, ProjectRepo};
use serde::{Deserialize, Serialize};

/// lore content 过短默认阈值（字）。
pub const DEFAULT_SHORT_LORE_CHARS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MaintainScanIssue {
    pub code: String,
    pub severity: String,
    pub table: String,
    pub row_key: String,
    pub summary: String,
    pub suggested_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MaintainScanReport {
    pub issues: Vec<MaintainScanIssue>,
}

impl MaintainScanReport {
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn count_by_severity(&self, severity: &str) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity.eq_ignore_ascii_case(severity))
            .count()
    }
}

impl ProjectRepo<'_> {
    /// 确定性扫描：空必填、同名重复、孤儿引用、占位残留、短 lore。
    pub fn scan_maintain(
        &self,
        project_id: &str,
        short_lore_chars: usize,
    ) -> Result<MaintainScanReport, DbError> {
        let mut issues = Vec::new();
        let short_thresh = if short_lore_chars == 0 {
            DEFAULT_SHORT_LORE_CHARS
        } else {
            short_lore_chars
        };

        self.scan_empty_required(project_id, &mut issues)?;
        self.scan_duplicate_names(project_id, &mut issues)?;
        self.scan_orphan_refs(project_id, &mut issues)?;
        self.scan_placeholders(project_id, &mut issues)?;
        self.scan_short_lore(project_id, short_thresh, &mut issues)?;

        Ok(MaintainScanReport { issues })
    }

    pub fn render_maintain_scan_block(
        &self,
        project_id: &str,
        short_lore_chars: usize,
    ) -> Result<String, DbError> {
        let report = self.scan_maintain(project_id, short_lore_chars)?;
        Ok(format_maintain_scan_report(&report))
    }
}

pub fn format_maintain_scan_report(report: &MaintainScanReport) -> String {
    if report.issues.is_empty() {
        return "【库体检】无发现问题。\n".into();
    }
    let red = report.count_by_severity("red");
    let yellow = report.count_by_severity("yellow");
    let mut out = format!(
        "【库体检】共 {} 项（红 {} / 黄 {}）\n",
        report.issues.len(),
        red,
        yellow
    );
    for (i, iss) in report.issues.iter().enumerate() {
        out.push_str(&format!(
            "{}. [{}] {} · {} · key={} · 建议 {}\n   {}\n",
            i + 1,
            iss.severity,
            iss.code,
            iss.table,
            iss.row_key,
            iss.suggested_action,
            iss.summary
        ));
    }
    out
}

impl ProjectRepo<'_> {
    fn scan_empty_required(
        &self,
        project_id: &str,
        issues: &mut Vec<MaintainScanIssue>,
    ) -> Result<(), DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, entry_type, title, content FROM lore_entries WHERE project_id=?1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for r in rows {
            let (id, ty, title, content) = r?;
            if title.trim().is_empty() {
                issues.push(MaintainScanIssue {
                    code: "empty_lore_title".into(),
                    severity: "red".into(),
                    table: "lore_entries".into(),
                    row_key: id.clone(),
                    summary: format!("设定条目 [{ty}] 标题为空"),
                    suggested_action: "update".into(),
                });
            }
            if content.trim().is_empty() {
                issues.push(MaintainScanIssue {
                    code: "empty_lore_content".into(),
                    severity: "red".into(),
                    table: "lore_entries".into(),
                    row_key: id,
                    summary: format!("设定条目 [{ty}]「{title}」正文为空"),
                    suggested_action: "update_or_delete".into(),
                });
            }
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, name FROM characters WHERE project_id=?1 AND TRIM(name)=''",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (id, _) = r?;
            issues.push(MaintainScanIssue {
                code: "empty_character_name".into(),
                severity: "red".into(),
                table: "characters".into(),
                row_key: id,
                summary: "角色名为空".into(),
                suggested_action: "update_or_delete".into(),
            });
        }
        Ok(())
    }

    fn scan_duplicate_names(
        &self,
        project_id: &str,
        issues: &mut Vec<MaintainScanIssue>,
    ) -> Result<(), DbError> {
        // characters
        let mut stmt = self.conn.prepare(
            "SELECT LOWER(TRIM(name)) AS n, GROUP_CONCAT(id), COUNT(*) AS c
             FROM characters WHERE project_id=?1 AND TRIM(name)!=''
             GROUP BY LOWER(TRIM(name)) HAVING c > 1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for r in rows {
            let (name, ids, c) = r?;
            issues.push(MaintainScanIssue {
                code: "dup_character_name".into(),
                severity: "yellow".into(),
                table: "characters".into(),
                row_key: ids.clone(),
                summary: format!("角色同名「{name}」共 {c} 条：{ids}"),
                suggested_action: "merge".into(),
            });
        }

        // lore by title (case-insensitive)
        let mut stmt = self.conn.prepare(
            "SELECT LOWER(TRIM(title)) AS n, GROUP_CONCAT(id), COUNT(*) AS c
             FROM lore_entries WHERE project_id=?1 AND TRIM(title)!=''
             GROUP BY LOWER(TRIM(title)) HAVING c > 1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for r in rows {
            let (title, ids, c) = r?;
            issues.push(MaintainScanIssue {
                code: "dup_lore_title".into(),
                severity: "yellow".into(),
                table: "lore_entries".into(),
                row_key: ids.clone(),
                summary: format!("设定同标题「{title}」共 {c} 条：{ids}"),
                suggested_action: "merge".into(),
            });
        }

        // scenes
        let mut stmt = self.conn.prepare(
            "SELECT LOWER(TRIM(name)) AS n, GROUP_CONCAT(id), COUNT(*) AS c
             FROM scenes WHERE project_id=?1 AND TRIM(name)!=''
             GROUP BY LOWER(TRIM(name)) HAVING c > 1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for r in rows {
            let (name, ids, c) = r?;
            issues.push(MaintainScanIssue {
                code: "dup_scene_name".into(),
                severity: "yellow".into(),
                table: "scenes".into(),
                row_key: ids.clone(),
                summary: format!("场景同名「{name}」共 {c} 条：{ids}"),
                suggested_action: "merge".into(),
            });
        }

        // items
        let mut stmt = self.conn.prepare(
            "SELECT LOWER(TRIM(name)) AS n, GROUP_CONCAT(id), COUNT(*) AS c
             FROM items WHERE project_id=?1 AND TRIM(name)!=''
             GROUP BY LOWER(TRIM(name)) HAVING c > 1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for r in rows {
            let (name, ids, c) = r?;
            issues.push(MaintainScanIssue {
                code: "dup_item_name".into(),
                severity: "yellow".into(),
                table: "items".into(),
                row_key: ids.clone(),
                summary: format!("物品同名「{name}」共 {c} 条：{ids}"),
                suggested_action: "merge".into(),
            });
        }
        Ok(())
    }

    fn scan_orphan_refs(
        &self,
        project_id: &str,
        issues: &mut Vec<MaintainScanIssue>,
    ) -> Result<(), DbError> {
        // relationships → characters
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.from_character_id, r.to_character_id
             FROM relationships r
             WHERE r.project_id=?1
               AND (
                 NOT EXISTS (SELECT 1 FROM characters c WHERE c.id=r.from_character_id)
                 OR NOT EXISTS (SELECT 1 FROM characters c WHERE c.id=r.to_character_id)
               )",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for r in rows {
            let (id, from, to) = r?;
            issues.push(MaintainScanIssue {
                code: "orphan_relationship".into(),
                severity: "red".into(),
                table: "relationships".into(),
                row_key: id,
                summary: format!("关系两端角色缺失 from={from} to={to}"),
                suggested_action: "delete".into(),
            });
        }

        // faction_states.lore_entry_id
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.lore_entry_id, f.faction_name
             FROM faction_states f
             WHERE f.project_id=?1
               AND f.lore_entry_id IS NOT NULL AND TRIM(f.lore_entry_id)!=''
               AND NOT EXISTS (
                 SELECT 1 FROM lore_entries l WHERE l.id=f.lore_entry_id
               )",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for r in rows {
            let (id, lore_id, name) = r?;
            issues.push(MaintainScanIssue {
                code: "orphan_faction_lore".into(),
                severity: "yellow".into(),
                table: "faction_states".into(),
                row_key: id,
                summary: format!(
                    "势力「{name}」lore_entry_id={} 不存在",
                    lore_id.unwrap_or_default()
                ),
                suggested_action: "update_or_delete".into(),
            });
        }

        // outline_refs.source_id
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.source_table, r.source_id, r.doc_id
             FROM outline_refs r
             JOIN outline_docs d ON d.id=r.doc_id
             WHERE d.project_id=?1 AND TRIM(r.source_id)!=''",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for r in rows {
            let (id, table, source_id, _doc) = r?;
            let exists = match table.as_str() {
                "lore_entries" | "lore_entry" => self.id_exists("lore_entries", &source_id)?,
                "characters" | "character" => self.id_exists("characters", &source_id)?,
                "scenes" | "scene" => self.id_exists("scenes", &source_id)?,
                "items" | "item" => self.id_exists("items", &source_id)?,
                "events" | "event" => self.id_exists("events", &source_id)?,
                _ => true, // 未知表跳过
            };
            if !exists {
                issues.push(MaintainScanIssue {
                    code: "orphan_outline_ref".into(),
                    severity: "yellow".into(),
                    table: "outline_refs".into(),
                    row_key: id,
                    summary: format!("大纲引用断链 {table}/{source_id}"),
                    suggested_action: "delete".into(),
                });
            }
        }

        // outline_chapters cast_ids / lore_ref_ids JSON
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.chapter_no, c.cast_ids_json, c.lore_ref_ids_json
             FROM outline_chapters c
             JOIN outline_docs d ON d.id=c.doc_id
             WHERE d.project_id=?1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for r in rows {
            let (chid, no, cast_json, lore_json) = r?;
            for cid in parse_id_json_array(&cast_json) {
                if !self.id_exists("characters", &cid)? {
                    issues.push(MaintainScanIssue {
                        code: "orphan_cast_id".into(),
                        severity: "yellow".into(),
                        table: "outline_chapters".into(),
                        row_key: chid.clone(),
                        summary: format!("第{no}章 cast_ids 含不存在角色 {cid}"),
                        suggested_action: "update".into(),
                    });
                }
            }
            for lid in parse_id_json_array(&lore_json) {
                if !self.id_exists("lore_entries", &lid)? {
                    issues.push(MaintainScanIssue {
                        code: "orphan_lore_ref".into(),
                        severity: "yellow".into(),
                        table: "outline_chapters".into(),
                        row_key: chid.clone(),
                        summary: format!("第{no}章 lore_ref_ids 含不存在设定 {lid}"),
                        suggested_action: "update".into(),
                    });
                }
            }
        }
        Ok(())
    }

    fn scan_placeholders(
        &self,
        project_id: &str,
        issues: &mut Vec<MaintainScanIssue>,
    ) -> Result<(), DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name FROM characters WHERE project_id=?1 AND is_placeholder=1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (id, name) = r?;
            issues.push(MaintainScanIssue {
                code: "placeholder_character".into(),
                severity: "yellow".into(),
                table: "characters".into(),
                row_key: id,
                summary: format!("占位角色「{name}」残留"),
                suggested_action: "delete".into(),
            });
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, name FROM scenes WHERE project_id=?1 AND is_placeholder=1",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (id, name) = r?;
            issues.push(MaintainScanIssue {
                code: "placeholder_scene".into(),
                severity: "yellow".into(),
                table: "scenes".into(),
                row_key: id,
                summary: format!("占位场景「{name}」残留"),
                suggested_action: "delete".into(),
            });
        }
        Ok(())
    }

    fn scan_short_lore(
        &self,
        project_id: &str,
        thresh: usize,
        issues: &mut Vec<MaintainScanIssue>,
    ) -> Result<(), DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, entry_type, title, content FROM lore_entries
             WHERE project_id=?1 AND TRIM(content)!=''",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for r in rows {
            let (id, ty, title, content) = r?;
            let n = content.chars().count();
            if n < thresh {
                issues.push(MaintainScanIssue {
                    code: "short_lore".into(),
                    severity: "yellow".into(),
                    table: "lore_entries".into(),
                    row_key: id,
                    summary: format!("设定 [{ty}]「{title}」仅 {n} 字（阈值 {thresh}）"),
                    suggested_action: "update".into(),
                });
            }
        }
        Ok(())
    }

    fn id_exists(&self, table: &str, id: &str) -> Result<bool, DbError> {
        // 仅允许已知表名，防注入
        let sql = match table {
            "lore_entries" => "SELECT COUNT(*) FROM lore_entries WHERE id=?1",
            "characters" => "SELECT COUNT(*) FROM characters WHERE id=?1",
            "scenes" => "SELECT COUNT(*) FROM scenes WHERE id=?1",
            "items" => "SELECT COUNT(*) FROM items WHERE id=?1",
            "events" => "SELECT COUNT(*) FROM events WHERE id=?1",
            _ => return Ok(true),
        };
        let n: i64 = self.conn.query_row(sql, [id], |row| row.get(0))?;
        Ok(n > 0)
    }
}

fn parse_id_json_array(raw: &str) -> Vec<String> {
    let t = raw.trim();
    if t.is_empty() || t == "[]" {
        return Vec::new();
    }
    match serde_json::from_str::<Vec<serde_json::Value>>(t) {
        Ok(arr) => arr
            .into_iter()
            .filter_map(|v| {
                v.as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;

    #[test]
    fn scan_finds_dup_and_orphan() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("t", dir.path().to_str().unwrap())
            .unwrap();

        let c1 = repo
            .insert_character(&p.id, "林远", "主角", "甲")
            .unwrap();
        let _c2 = repo
            .insert_character(&p.id, "林远", "配角", "乙")
            .unwrap();

        repo.conn
            .execute(
                "INSERT INTO relationships (
                    id, project_id, from_character_id, to_character_id, relation_type, description,
                    seq_no, label, appeared_at
                 ) VALUES (?1,?2,?3,?4,'仇敌','',1,'','')",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    p.id,
                    c1.id,
                    "missing-char-id"
                ],
            )
            .unwrap();

        repo.upsert_lore_entry(&p.id, "premise", "", "有内容", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "power_system", "短", "太短了", "{}")
            .unwrap();

        let report = repo.scan_maintain(&p.id, 20).unwrap();
        assert!(report.issues.iter().any(|i| i.code == "dup_character_name"));
        assert!(report
            .issues
            .iter()
            .any(|i| i.code == "orphan_relationship"));
        assert!(report.issues.iter().any(|i| i.code == "empty_lore_title"));
        assert!(report.issues.iter().any(|i| i.code == "short_lore"));

        let text = format_maintain_scan_report(&report);
        assert!(text.contains("【库体检】"));
        assert!(!report.is_clean());
    }
}
