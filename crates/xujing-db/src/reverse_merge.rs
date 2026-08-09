//! `/extract reverse`：读写 `reverse_runs` / `reverse_payloads`（蓝本只读表，不写世界 SSOT）。

use crate::{DbError, ProjectRepo};
use serde_json::{json, Value};
use uuid::Uuid;
use xujing_core::ReverseKind;

/// 一段逆向合并的统计。
#[derive(Debug, Clone, Default)]
pub struct ReverseMergeStats {
    pub applied: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

/// reverse_payloads 一行。
#[derive(Debug, Clone)]
pub struct ReversePayloadRow {
    pub id: String,
    pub run_id: String,
    pub project_id: String,
    pub kind: String,
    pub source_path: String,
    pub payload_json: String,
    pub updated_at: String,
}

fn empty_shell(kind: ReverseKind) -> Value {
    match kind {
        ReverseKind::WritingStyle => json!({
            "title": "本书文风",
            "content": "",
            "meta_json": {},
        }),
        ReverseKind::OutlineMaster => json!({
            "title": "逆向大纲",
            "one_liner": "",
            "master": {}
        }),
        ReverseKind::OutlineVolumeChapter => {
            json!({ "title": "逆向大纲", "volumes": [], "boundary_notes": "" })
        }
        ReverseKind::OutlineBeats => json!({
            "beats": [],
            "chapters": [],
            "hard_rules": [],
            "causal_chain": [],
            "foreshadows": [],
            "terms": [],
            "tone_channels": { "system_text": null, "character_inner": null }
        }),
        ReverseKind::Character => json!({ "characters": [], "relationships": [] }),
        ReverseKind::Shuangdian => json!({
            "overview": "",
            "catalog": [],
            "volumes": [],
            "chapters": []
        }),
        ReverseKind::Custom => json!({
            "summary": "",
            "findings": [],
            "examples": []
        }),
    }
}

impl ProjectRepo<'_> {
    /// 创建或复用某源的 running reverse_run，返回 run_id。
    pub fn ensure_reverse_run(
        &self,
        project_id: &str,
        source_path: &str,
        kind: ReverseKind,
    ) -> Result<String, DbError> {
        let source_path = source_path.trim();
        // 复用同项目同源仍 running 的 run
        if let Ok(id) = self.conn.query_row(
            "SELECT id FROM reverse_runs WHERE project_id=?1 AND source_path=?2 AND status='running' ORDER BY updated_at DESC LIMIT 1",
            rusqlite::params![project_id, source_path],
            |row| row.get::<_, String>(0),
        ) {
            self.append_reverse_run_kind(&id, kind)?;
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        let kinds = serde_json::to_string(&[kind.as_str()]).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "INSERT INTO reverse_runs (id, project_id, source_path, status, kinds_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'running', ?4, datetime('now'), datetime('now'))",
            rusqlite::params![id, project_id, source_path, kinds],
        )?;
        Ok(id)
    }

    fn append_reverse_run_kind(&self, run_id: &str, kind: ReverseKind) -> Result<(), DbError> {
        let raw: String = self
            .conn
            .query_row(
                "SELECT kinds_json FROM reverse_runs WHERE id=?1",
                [run_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| "[]".into());
        let mut kinds: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        let k = kind.as_str().to_string();
        if !kinds.iter().any(|x| x == &k) {
            kinds.push(k);
        }
        let kinds_json = serde_json::to_string(&kinds).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "UPDATE reverse_runs SET kinds_json=?1, updated_at=datetime('now') WHERE id=?2",
            rusqlite::params![kinds_json, run_id],
        )?;
        Ok(())
    }

    pub fn finish_reverse_run(&self, run_id: &str, status: &str) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE reverse_runs SET status=?1, updated_at=datetime('now') WHERE id=?2",
            rusqlite::params![status, run_id],
        )?;
        Ok(())
    }

    /// 导出当前 kind 蓝本 JSON（优先同源；无则取该 kind 最新一条；再无则空壳）。
    pub fn snapshot_reverse_kind(
        &self,
        project_id: &str,
        kind: ReverseKind,
    ) -> Result<Value, DbError> {
        self.snapshot_reverse_kind_for_source(project_id, kind, "")
    }

    pub fn snapshot_reverse_kind_for_source(
        &self,
        project_id: &str,
        kind: ReverseKind,
        source_path: &str,
    ) -> Result<Value, DbError> {
        if kind == ReverseKind::Custom {
            return self.snapshot_reverse_custom(project_id, source_path);
        }
        let kind_s = kind.as_str();
        let source_path = source_path.trim();
        if !source_path.is_empty() {
            if let Some(row) =
                self.get_reverse_payload(project_id, kind_s, source_path)?
            {
                return Ok(serde_json::from_str(&row.payload_json)
                    .unwrap_or_else(|_| empty_shell(kind)));
            }
        }
        // 回退：该 kind 最新一条
        if let Some(row) = self.latest_reverse_payload(project_id, kind_s)? {
            return Ok(serde_json::from_str(&row.payload_json)
                .unwrap_or_else(|_| empty_shell(kind)));
        }
        Ok(empty_shell(kind))
    }

    fn snapshot_reverse_custom(
        &self,
        project_id: &str,
        source_path: &str,
    ) -> Result<Value, DbError> {
        let source_path = source_path.trim();
        if !source_path.is_empty() {
            let mut stmt = self.conn.prepare(
                "SELECT profile_json FROM reverse_custom
                 WHERE project_id=?1 AND source_path=?2
                 ORDER BY updated_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query(rusqlite::params![project_id, source_path])?;
            if let Some(row) = rows.next()? {
                let raw: String = row.get(0)?;
                return Ok(serde_json::from_str(&raw)
                    .unwrap_or_else(|_| empty_shell(ReverseKind::Custom)));
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT profile_json FROM reverse_custom
             WHERE project_id=?1 ORDER BY updated_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query([project_id])?;
        if let Some(row) = rows.next()? {
            let raw: String = row.get(0)?;
            return Ok(serde_json::from_str(&raw)
                .unwrap_or_else(|_| empty_shell(ReverseKind::Custom)));
        }
        Ok(empty_shell(ReverseKind::Custom))
    }

    /// 应用 LLM 合并后的整包结果 → UPSERT reverse_payloads（不写世界表）。
    pub fn apply_reverse_merged(
        &self,
        project_id: &str,
        kind: ReverseKind,
        merged: &Value,
    ) -> Result<ReverseMergeStats, DbError> {
        self.apply_reverse_merged_for_source(project_id, kind, "", None, merged)
    }

    pub fn apply_reverse_merged_for_source(
        &self,
        project_id: &str,
        kind: ReverseKind,
        source_path: &str,
        run_id: Option<&str>,
        merged: &Value,
    ) -> Result<ReverseMergeStats, DbError> {
        if kind == ReverseKind::Custom {
            return self.apply_reverse_custom(project_id, source_path, merged);
        }
        let source_path = source_path.trim();
        let run_id = match run_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => self.ensure_reverse_run(project_id, source_path, kind)?,
        };
        let payload = serde_json::to_string(merged)
            .map_err(|e| DbError::Migrate(format!("serialize reverse payload: {e}")))?;
        let kind_s = kind.as_str();
        let existing = self.get_reverse_payload(project_id, kind_s, source_path)?;
        let id = existing
            .as_ref()
            .map(|r| r.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.conn.execute(
            "INSERT INTO reverse_payloads (id, run_id, project_id, kind, source_path, payload_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))
             ON CONFLICT(project_id, kind, source_path) DO UPDATE SET
               run_id=excluded.run_id,
               payload_json=excluded.payload_json,
               updated_at=datetime('now')",
            rusqlite::params![id, run_id, project_id, kind_s, source_path, payload],
        )?;
        self.append_reverse_run_kind(&run_id, kind)?;
        Ok(ReverseMergeStats {
            applied: 1,
            skipped: 0,
            warnings: Vec::new(),
        })
    }

    /// 自定义逆向 → reverse_custom（UNIQUE project+source+title）。
    fn apply_reverse_custom(
        &self,
        project_id: &str,
        source_path: &str,
        merged: &Value,
    ) -> Result<ReverseMergeStats, DbError> {
        let source_path = source_path.trim();
        if source_path.is_empty() {
            return Err(DbError::Message("source_path 不能为空".into()));
        }
        let brief = merged
            .get("brief")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let title = merged
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if brief.is_empty() {
                    source_path.to_string()
                } else {
                    brief.chars().take(40).collect()
                }
            });
        let prompt_block = merged
            .get("prompt_block")
            .and_then(|v| v.as_str())
            .or_else(|| merged.get("summary").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let profile_json = serde_json::to_string_pretty(merged)
            .unwrap_or_else(|_| "{}".into());
        let scope_json = merged
            .get("scope_json")
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("{}").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "{}".into());
        self.upsert_reverse_custom(
            project_id,
            &title,
            source_path,
            &brief,
            &scope_json,
            &profile_json,
            &prompt_block,
        )?;
        Ok(ReverseMergeStats {
            applied: 1,
            skipped: 0,
            warnings: Vec::new(),
        })
    }

    /// 兼容旧名。
    pub fn merge_reverse_chunk(
        &self,
        project_id: &str,
        kind: ReverseKind,
        delta: &Value,
    ) -> Result<ReverseMergeStats, DbError> {
        self.apply_reverse_merged(project_id, kind, delta)
    }

    pub fn get_reverse_payload(
        &self,
        project_id: &str,
        kind: &str,
        source_path: &str,
    ) -> Result<Option<ReversePayloadRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, run_id, project_id, kind, source_path, payload_json, updated_at
             FROM reverse_payloads WHERE project_id=?1 AND kind=?2 AND source_path=?3 LIMIT 1",
        )?;
        let mut rows = stmt.query(rusqlite::params![project_id, kind, source_path])?;
        if let Some(row) = rows.next()? {
            Ok(Some(ReversePayloadRow {
                id: row.get(0)?,
                run_id: row.get(1)?,
                project_id: row.get(2)?,
                kind: row.get(3)?,
                source_path: row.get(4)?,
                payload_json: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn latest_reverse_payload(
        &self,
        project_id: &str,
        kind: &str,
    ) -> Result<Option<ReversePayloadRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, run_id, project_id, kind, source_path, payload_json, updated_at
             FROM reverse_payloads WHERE project_id=?1 AND kind=?2
             ORDER BY updated_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(rusqlite::params![project_id, kind])?;
        if let Some(row) = rows.next()? {
            Ok(Some(ReversePayloadRow {
                id: row.get(0)?,
                run_id: row.get(1)?,
                project_id: row.get(2)?,
                kind: row.get(3)?,
                source_path: row.get(4)?,
                payload_json: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list_reverse_payloads(
        &self,
        project_id: &str,
    ) -> Result<Vec<ReversePayloadRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, run_id, project_id, kind, source_path, payload_json, updated_at
             FROM reverse_payloads WHERE project_id=?1 ORDER BY kind, updated_at DESC",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok(ReversePayloadRow {
                id: row.get(0)?,
                run_id: row.get(1)?,
                project_id: row.get(2)?,
                kind: row.get(3)?,
                source_path: row.get(4)?,
                payload_json: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// 人读蓝本块（注入 Agent）；截断过长字段。
    pub fn render_reverse_block(&self, project_id: &str, max_chars: usize) -> Result<String, DbError> {
        let kinds = [
            ReverseKind::OutlineMaster,
            ReverseKind::OutlineVolumeChapter,
            ReverseKind::OutlineBeats,
            ReverseKind::Character,
            ReverseKind::Shuangdian,
            ReverseKind::WritingStyle,
        ];
        let mut parts = Vec::new();
        for kind in kinds {
            let Some(row) = self.latest_reverse_payload(project_id, kind.as_str())? else {
                continue;
            };
            let summary = summarize_reverse_payload(kind, &row.payload_json, 1200);
            if summary.trim().is_empty() {
                continue;
            }
            parts.push(format!(
                "### {}（源 {}）\n{}",
                kind.label(),
                if row.source_path.is_empty() {
                    "（未标注）"
                } else {
                    row.source_path.as_str()
                },
                summary
            ));
        }
        if parts.is_empty() {
            return Ok("（尚无逆向蓝本；可用 /extract reverse 写入 reverse 表）".into());
        }
        let mut out = parts.join("\n\n");
        if out.chars().count() > max_chars {
            out = out.chars().take(max_chars.saturating_sub(1)).collect();
            out.push('…');
        }
        Ok(out)
    }

    pub fn has_any_reverse_payload(&self, project_id: &str) -> Result<bool, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM reverse_payloads WHERE project_id=?1",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(n > 0)
    }
}

fn summarize_reverse_payload(kind: ReverseKind, payload_json: &str, max: usize) -> String {
    let v: Value = serde_json::from_str(payload_json).unwrap_or(json!({}));
    let s = match kind {
        ReverseKind::WritingStyle => {
            let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("本书文风");
            let content = v.get("content").and_then(|x| x.as_str()).unwrap_or("");
            format!("{title}\n{}", truncate_str(content, max))
        }
        ReverseKind::OutlineMaster => {
            let one = v
                .get("one_liner")
                .and_then(|x| x.as_str())
                .or_else(|| {
                    v.get("master")
                        .and_then(|m| m.get("one_liner"))
                        .and_then(|x| x.as_str())
                })
                .unwrap_or("");
            let theme = v
                .get("master")
                .and_then(|m| m.get("theme").or_else(|| m.get("premise")))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            format!("一句话：{}\n主旨/设定：{}", truncate_str(one, 400), truncate_str(theme, 400))
        }
        ReverseKind::OutlineVolumeChapter => {
            let vols = v.get("volumes").and_then(|x| x.as_array());
            let mut lines = Vec::new();
            if let Some(arr) = vols {
                for vol in arr.iter().take(12) {
                    let no = vol
                        .get("volume_no")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0);
                    let title = vol.get("title").and_then(|x| x.as_str()).unwrap_or("");
                    let theme = vol.get("theme").and_then(|x| x.as_str()).unwrap_or("");
                    lines.push(format!(
                        "· 第{no}卷 {title}：{}",
                        truncate_str(theme, 80)
                    ));
                }
                if arr.len() > 12 {
                    lines.push(format!("· …共 {} 卷", arr.len()));
                }
            }
            if lines.is_empty() {
                "（无卷纲）".into()
            } else {
                lines.join("\n")
            }
        }
        ReverseKind::OutlineBeats => {
            let beats = v
                .get("beats")
                .and_then(|x| x.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let chs = v
                .get("chapters")
                .and_then(|x| x.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            format!("章纲约 {chs} 章 · 细纲 beats 约 {beats} 条")
        }
        ReverseKind::Character => {
            let chars = v.get("characters").and_then(|x| x.as_array());
            let mut lines = Vec::new();
            if let Some(arr) = chars {
                for c in arr.iter().take(20) {
                    let name = c.get("name").and_then(|x| x.as_str()).unwrap_or("?");
                    let role = c
                        .get("role_type")
                        .or_else(|| c.get("role"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    lines.push(format!("· {name}（{role}）"));
                }
                if arr.len() > 20 {
                    lines.push(format!("· …共 {} 人", arr.len()));
                }
            }
            if lines.is_empty() {
                "（无人物）".into()
            } else {
                lines.join("\n")
            }
        }
        ReverseKind::Shuangdian => {
            let catalog = v.get("catalog").and_then(|x| x.as_array());
            let mut lines = Vec::new();
            if let Some(ov) = v.get("overview").and_then(|x| x.as_str()) {
                let t = ov.trim();
                if !t.is_empty() {
                    lines.push(format!("归纳：{}", truncate_str(t, 200)));
                }
            }
            if let Some(arr) = catalog {
                for item in arr.iter().take(12) {
                    let ty = item.get("type").and_then(|x| x.as_str()).unwrap_or("?");
                    let freq = item
                        .get("frequency")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0);
                    let dens = item.get("density").and_then(|x| x.as_str()).unwrap_or("");
                    if dens.is_empty() {
                        lines.push(format!("· {ty} ×{freq}"));
                    } else {
                        lines.push(format!("· {ty} ×{freq}（{dens}）"));
                    }
                }
                if arr.len() > 12 {
                    lines.push(format!("· …共 {} 类", arr.len()));
                }
            }
            if lines.is_empty() {
                let vols = v
                    .get("volumes")
                    .and_then(|x| x.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let chs = v
                    .get("chapters")
                    .and_then(|x| x.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                format!("卷爽点节点 {vols} · 章爽点 {chs}")
            } else {
                lines.join("\n")
            }
        }
        ReverseKind::Custom => {
            let summary = v.get("summary").and_then(|x| x.as_str()).unwrap_or("");
            let findings = v
                .get("findings")
                .and_then(|x| x.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if summary.trim().is_empty() {
                format!("自定义逆向 · findings≈{findings}")
            } else {
                format!("{}\n（findings≈{findings}）", truncate_str(summary, 400))
            }
        }
    };
    truncate_str(&s, max)
}

fn truncate_str(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let mut out: String = t.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;

    #[test]
    fn reverse_writes_payload_not_world_outline() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("t.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let pid = "proj-1";
        // minimal project row if needed — migrate already ran via open_db
        let merged = json!({
            "title": "蓝本大纲",
            "one_liner": "测试一句话",
            "master": { "one_liner": "测试一句话", "theme": "主题" }
        });
        let stats = repo
            .apply_reverse_merged_for_source(
                pid,
                ReverseKind::OutlineMaster,
                "extractor/a.txt",
                None,
                &merged,
            )
            .unwrap();
        assert_eq!(stats.applied, 1);

        let snap = repo
            .snapshot_reverse_kind_for_source(pid, ReverseKind::OutlineMaster, "extractor/a.txt")
            .unwrap();
        assert_eq!(snap["one_liner"], "测试一句话");

        // 世界大纲表不应被写入
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM outline_master", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);

        let block = repo.render_reverse_block(pid, 4000).unwrap();
        assert!(block.contains("逆向总纲") || block.contains("测试一句话"));
    }
}
