//! resolve
use super::*;

impl<'a> ProjectRepo<'a> {
    /// 解析合法大纲 doc_id：校验 payload → active → 已有文档；皆无则自动建最小稿。
    pub fn resolve_or_ensure_outline_doc_id(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        if let Some(id) = payload_str(payload, &["doc_id"]) {
            if let Some(doc) = self.get_outline_doc(id)? {
                if doc.project_id == project_id {
                    return Ok(doc.id);
                }
            }
        }
        if let Some(st) = self.get_outline_state(project_id)? {
            if let Some(id) = st.active_doc_id {
                if let Some(doc) = self.get_outline_doc(&id)? {
                    if doc.project_id == project_id {
                        return Ok(doc.id);
                    }
                }
            }
        }
        if let Some(d) = self.list_outline_docs(project_id)?.into_iter().next() {
            return Ok(d.id);
        }
        let id = self.upsert_outline_doc(
            project_id,
            &serde_json::json!({
                "kind": "full",
                "title": "大纲",
                "status": "drafting",
            }),
        )?;
        let mut st = self.get_outline_state(project_id)?.unwrap_or(OutlineState {
            project_id: project_id.to_string(),
            status: "in_progress".into(),
            active_doc_id: None,
            progress_json: "{}".into(),
        });
        st.active_doc_id = Some(id.clone());
        if st.status.is_empty() {
            st.status = "in_progress".into();
        }
        self.upsert_outline_state(&st)?;
        Ok(id)
    }

    pub(super) fn volume_id_belongs_to_doc(&self, volume_id: &str, doc_id: &str) -> Result<bool, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outline_volumes WHERE id = ?1 AND doc_id = ?2",
            rusqlite::params![volume_id, doc_id],
            |row| row.get(0),
        )?;
        Ok(n > 0)
    }

    pub(super) fn chapter_id_exists(&self, chapter_id: &str) -> Result<bool, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outline_chapters WHERE id = ?1",
            [chapter_id],
            |row| row.get(0),
        )?;
        Ok(n > 0)
    }

    pub(super) fn resolve_volume_id_for_chapter(
        &self,
        doc_id: &str,
        payload: &serde_json::Value,
    ) -> Result<Option<String>, DbError> {
        if let Some(vid) = payload_str(payload, &["volume_id"]) {
            if self.volume_id_belongs_to_doc(vid, doc_id)? {
                return Ok(Some(vid.to_string()));
            }
            if let Some(vn) = parse_volume_placeholder(vid) {
                return Ok(self
                    .conn
                    .query_row(
                        "SELECT id FROM outline_volumes WHERE doc_id = ?1 AND volume_no = ?2",
                        rusqlite::params![doc_id, vn],
                        |row| row.get(0),
                    )
                    .ok());
            }
        }
        let vol_no = payload.get("volume_no").and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        });
        if let Some(vn) = vol_no {
            return Ok(self
                .conn
                .query_row(
                    "SELECT id FROM outline_volumes WHERE doc_id = ?1 AND volume_no = ?2",
                    rusqlite::params![doc_id, vn],
                    |row| row.get(0),
                )
                .ok());
        }
        Ok(None)
    }

    /// 无合法 UUID id 时：优先 active_doc → 同 title → 新建。
    pub(super) fn resolve_outline_doc_id_for_upsert(
        &self,
        project_id: &str,
        title: &str,
    ) -> Result<String, DbError> {
        if let Some(st) = self.get_outline_state(project_id)? {
            if let Some(id) = st.active_doc_id {
                if let Some(doc) = self.get_outline_doc(&id)? {
                    if doc.project_id == project_id {
                        return Ok(doc.id);
                    }
                }
            }
        }
        if !title.is_empty() {
            for d in self.list_outline_docs(project_id)? {
                if d.title == title {
                    return Ok(d.id);
                }
            }
        }
        Ok(Uuid::new_v4().to_string())
    }

    pub(super) fn resolve_chapter_id_for_beat(
        &self,
        payload: &serde_json::Value,
    ) -> Result<String, DbError> {
        if let Some(cid) = payload_str(payload, &["chapter_id"]) {
            if self.chapter_id_exists(cid)? {
                return Ok(cid.to_string());
            }
        }
        let doc_id = payload_str(payload, &["doc_id"]).ok_or_else(|| {
            DbError::NotFound("outline_beat: chapter_id 无效且缺少 doc_id".into())
        })?;
        let ch = payload_i64(payload, &["chapter_no"], 0);
        if ch <= 0 {
            return Err(DbError::NotFound(
                "outline_beat: chapter_id 无效且缺少有效 chapter_no".into(),
            ));
        }
        self.conn
            .query_row(
                "SELECT id FROM outline_chapters WHERE doc_id = ?1 AND chapter_no = ?2",
                rusqlite::params![doc_id, ch],
                |row| row.get(0),
            )
            .map_err(|_| {
                DbError::NotFound(format!(
                    "outline_beat: 未找到 doc_id={doc_id} chapter_no={ch} 对应章节"
                ))
            })
    }
}
