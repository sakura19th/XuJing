//! chapters
use super::*;

impl ProjectRepo<'_> {

    pub fn get_chapter_by_no(
        &self,
        project_id: &str,
        doc_id: &str,
        chapter_no: i64,
    ) -> Result<Option<ChapterRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters WHERE project_id=?1 AND doc_id=?2 AND chapter_no=?3",
        )?;
        let mut rows = stmt.query(rusqlite::params![project_id, doc_id, chapter_no])?;
        Ok(rows.next()?.map(|row| map_chapter(&row)).transpose()?)
    }

    pub fn get_chapter_by_outline_id(
        &self,
        outline_chapter_id: &str,
    ) -> Result<Option<ChapterRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters WHERE outline_chapter_id=?1",
        )?;
        let mut rows = stmt.query([outline_chapter_id])?;
        Ok(rows.next()?.map(|row| map_chapter(&row)).transpose()?)
    }

    pub fn list_chapters_before(
        &self,
        project_id: &str,
        doc_id: &str,
        before_chapter_no: i64,
        limit: usize,
    ) -> Result<Vec<ChapterRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters
             WHERE project_id=?1 AND doc_id=?2 AND chapter_no < ?3 AND status IN ('accepted','draft','reviewing')
             ORDER BY chapter_no DESC
             LIMIT ?4",
        )?;
        let rows = stmt.query_map(
            rusqlite::params![project_id, doc_id, before_chapter_no, limit as i64],
            |row| Ok(map_chapter(row)?),
        )?;
        let mut out: Vec<_> = rows.filter_map(|r| r.ok()).collect();
        out.reverse(); // 升序便于阅读
        Ok(out)
    }

    pub fn count_chapters(&self, project_id: &str) -> Result<usize, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM chapters WHERE project_id=?1",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// 阅读视图：按章号升序列出正文章节（含 body，列表端可自行截断）。
    pub fn list_chapters_for_reader(&self, project_id: &str) -> Result<Vec<ChapterRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters
             WHERE project_id=?1
             ORDER BY chapter_no ASC",
        )?;
        let rows = stmt.query_map([project_id], |row| Ok(map_chapter(row)?))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn get_chapter_by_id(
        &self,
        project_id: &str,
        id: &str,
    ) -> Result<Option<ChapterRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters WHERE project_id=?1 AND id=?2",
        )?;
        let mut rows = stmt.query(rusqlite::params![project_id, id])?;
        Ok(rows.next()?.map(|row| map_chapter(&row)).transpose()?)
    }

    /// 按当前 `chapters` 行追加修订。正文与最新修订完全相同则跳过。
    pub fn append_chapter_revision(
        &self,
        chapter_id: &str,
        source: &str,
        note: &str,
    ) -> Result<Option<String>, DbError> {
        let (project_id, title, body, word_count): (String, String, String, i64) =
            self.conn.query_row(
                "SELECT project_id, title, body, word_count FROM chapters WHERE id=?1",
                [chapter_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
        let latest_body: Option<String> = self
            .conn
            .query_row(
                "SELECT body FROM chapter_body_revisions
                 WHERE chapter_id=?1 ORDER BY rev_no DESC LIMIT 1",
                [chapter_id],
                |row| row.get(0),
            )
            .ok();
        if latest_body.as_deref() == Some(body.as_str()) {
            return Ok(None);
        }
        let max_rev: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(rev_no), 0) FROM chapter_body_revisions WHERE chapter_id=?1",
                [chapter_id],
                |row| row.get(0),
            )?;
        let rev_no = max_rev + 1;
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO chapter_body_revisions
             (id, chapter_id, project_id, rev_no, title, body, word_count, source, note)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            rusqlite::params![
                id,
                chapter_id,
                project_id,
                rev_no,
                title,
                body,
                word_count,
                source,
                note,
            ],
        )?;
        Ok(Some(id))
    }

    pub fn list_chapter_revisions(
        &self,
        chapter_id: &str,
    ) -> Result<Vec<ChapterRevisionMeta>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.chapter_id, r.project_id, r.rev_no, r.title, r.word_count,
                    r.source, r.note, r.created_at,
                    CASE WHEN r.body = c.body THEN 1 ELSE 0 END AS is_current
             FROM chapter_body_revisions r
             JOIN chapters c ON c.id = r.chapter_id
             WHERE r.chapter_id=?1
             ORDER BY r.rev_no DESC",
        )?;
        let rows = stmt.query_map([chapter_id], |row| {
            Ok(ChapterRevisionMeta {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                project_id: row.get(2)?,
                rev_no: row.get(3)?,
                title: row.get(4)?,
                word_count: row.get(5)?,
                source: row.get(6)?,
                note: row.get(7)?,
                created_at: row.get(8)?,
                is_current: {
                    let v: i64 = row.get(9)?;
                    v != 0
                },
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn get_chapter_revision(
        &self,
        revision_id: &str,
    ) -> Result<Option<ChapterRevision>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chapter_id, project_id, rev_no, title, body, word_count,
                    source, note, created_at
             FROM chapter_body_revisions WHERE id=?1",
        )?;
        let mut rows = stmt.query([revision_id])?;
        match rows.next()? {
            Some(row) => Ok(Some(ChapterRevision {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                project_id: row.get(2)?,
                rev_no: row.get(3)?,
                title: row.get(4)?,
                body: row.get(5)?,
                word_count: row.get(6)?,
                source: row.get(7)?,
                note: row.get(8)?,
                created_at: row.get(9)?,
            })),
            None => Ok(None),
        }
    }

    /// 将历史修订写回 `chapters` 当前正文，并追加一条 `source=restore` 修订。
    pub fn restore_chapter_revision(
        &self,
        revision_id: &str,
    ) -> Result<(ChapterRow, Option<String>), DbError> {
        let rev = self
            .get_chapter_revision(revision_id)?
            .ok_or_else(|| DbError::NotFound(format!("revision {revision_id}")))?;
        let existing = match self.conn.query_row(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters WHERE id=?1",
            [&rev.chapter_id],
            |row| map_chapter(&row),
        ) {
            Ok(c) => c,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                return Err(DbError::NotFound(format!("chapter {}", rev.chapter_id)));
            }
            Err(e) => return Err(e.into()),
        };
        if existing.body == rev.body && existing.title == rev.title {
            return Ok((existing, None));
        }
        let new_ver = existing.version + 1;
        let word_count = if rev.word_count > 0 {
            rev.word_count
        } else {
            rev.body.chars().count() as i64
        };
        self.conn.execute(
            "UPDATE chapters SET title=?1, body=?2, word_count=?3, version=?4,
               updated_at=datetime('now') WHERE id=?5",
            rusqlite::params![rev.title, rev.body, word_count, new_ver, rev.chapter_id],
        )?;
        let note = format!("restore_from_rev_{}", rev.rev_no);
        let new_rev_id = self.append_chapter_revision(&rev.chapter_id, "restore", &note)?;
        let chapter = self.conn.query_row(
            "SELECT id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                    word_count, status, audit_json, writing_card_json, version
             FROM chapters WHERE id=?1",
            [&rev.chapter_id],
            |row| map_chapter(&row),
        )?;
        Ok((chapter, new_rev_id))
    }

    /// 按章号顺序拼接整本 txt（第N章 短名 + 正文）。
    pub fn export_chapters_txt(&self, project_id: &str) -> Result<String, DbError> {
        let chapters = self.list_chapters_for_reader(project_id)?;
        if chapters.is_empty() {
            return Ok(String::new());
        }
        let mut out = String::new();
        for (i, c) in chapters.iter().enumerate() {
            if i > 0 {
                out.push_str("\n\n");
            }
            out.push_str(&display_chapter_heading(c.chapter_no, &c.title));
            out.push_str("\n\n");
            out.push_str(c.body.trim());
        }
        out.push('\n');
        Ok(out)
    }

    /// 解析 chapter_body 的 outline_chapter_id：payload 有则用；否则按章号从写作指针/已写章/大纲补全。
    pub(super) fn resolve_outline_chapter_id_for_upsert(
        &self,
        project_id: &str,
        payload: &serde_json::Value,
        chapter_no: i64,
    ) -> Result<Option<String>, DbError> {
        if let Some(id) = payload_str(payload, &["outline_chapter_id"]) {
            let id = id.trim();
            if !id.is_empty() {
                return Ok(Some(id.to_string()));
            }
        }

        let st = self.ensure_writing_state(project_id)?;
        if let Some(ref oid) = st.current_outline_chapter_id {
            if !oid.is_empty() && st.current_chapter_no == chapter_no {
                return Ok(Some(oid.clone()));
            }
        }

        let doc_id = payload_str(payload, &["doc_id"])
            .map(|s| s.to_string())
            .or(st.active_doc_id.clone())
            .or_else(|| {
                self.get_outline_state(project_id)
                    .ok()
                    .flatten()
                    .and_then(|o| o.active_doc_id)
            });

        if let Some(ref did) = doc_id {
            if let Some(ch) = self.get_chapter_by_no(project_id, did, chapter_no)? {
                if !ch.outline_chapter_id.is_empty() {
                    return Ok(Some(ch.outline_chapter_id));
                }
            }
            if let Some(oc) = self.find_outline_chapter_by_no(did, chapter_no)? {
                return Ok(Some(oc.id));
            }
        }

        Ok(None)
    }

    pub fn upsert_chapter(&self, project_id: &str, payload: &serde_json::Value) -> Result<String, DbError> {
        let chapter_no = payload_i64(payload, &["chapter_no"]).unwrap_or(0);
        if chapter_no <= 0 {
            return Err(DbError::Message("chapter_body 缺少有效 chapter_no".into()));
        }
        let outline_chapter_id = self
            .resolve_outline_chapter_id_for_upsert(project_id, payload, chapter_no)?
            .ok_or_else(|| {
                DbError::Message(
                    "chapter_body 缺少 outline_chapter_id（且无法按章号从写作指针/大纲补全）"
                        .into(),
                )
            })?;
        let body = payload_str(payload, &["body"]).unwrap_or("").to_string();
        if body.chars().count() < 80 {
            return Err(DbError::Message("chapter_body 正文过短".into()));
        }
        let title = {
            let raw = payload_str(payload, &["title"]).unwrap_or("").to_string();
            let mut t = normalize_chapter_title(&raw);
            if t.is_empty() {
                t = self
                    .get_outline_chapter(&outline_chapter_id)?
                    .map(|c| normalize_chapter_title(&c.title))
                    .unwrap_or_default();
            }
            if t.is_empty() {
                return Err(DbError::Message(
                    "chapter_body 缺少章节标题 title（短名非空）".into(),
                ));
            }
            t
        };
        let status = payload_str(payload, &["status"]).unwrap_or("accepted").to_string();
        let audit_json = payload
            .get("audit_json")
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("{}").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "{}".into());
        let writing_card_json = payload
            .get("writing_card_json")
            .map(|v| {
                if v.is_string() {
                    v.as_str().unwrap_or("{}").to_string()
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|| "{}".into());
        let word_count = payload_i64(payload, &["word_count"])
            .unwrap_or_else(|| body.chars().count() as i64);

        let mut doc_id = payload_str(payload, &["doc_id"]).map(|s| s.to_string());
        if doc_id.is_none() {
            if let Some(ch) = self.get_outline_chapter(&outline_chapter_id)? {
                doc_id = Some(ch.doc_id);
            }
        }
        if doc_id.is_none() {
            if let Some(ol) = self.get_outline_state(project_id)? {
                doc_id = ol.active_doc_id;
            }
        }
        let doc_id =
            doc_id.ok_or_else(|| DbError::Message("chapter_body 无法解析 doc_id".into()))?;

        if let Some(existing) = self.get_chapter_by_outline_id(&outline_chapter_id)? {
            let new_ver = existing.version + 1;
            self.conn.execute(
                "UPDATE chapters SET doc_id=?1, chapter_no=?2, title=?3, body=?4, word_count=?5,
                   status=?6, audit_json=?7, writing_card_json=?8, version=?9, updated_at=datetime('now')
                 WHERE id=?10",
                rusqlite::params![
                    doc_id,
                    chapter_no,
                    title,
                    body,
                    word_count,
                    status,
                    audit_json,
                    writing_card_json,
                    new_ver,
                    existing.id,
                ],
            )?;
            // 同步章纲状态
            let _ = self.conn.execute(
                "UPDATE outline_chapters SET status='written', updated_at=datetime('now') WHERE id=?1",
                [&outline_chapter_id],
            );
            let _ = self.append_chapter_revision(&existing.id, "agent", "")?;
            return Ok(existing.id);
        }

        let id = payload_str(payload, &["id"])
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.conn.execute(
            "INSERT INTO chapters (
                id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
                word_count, status, audit_json, writing_card_json, version
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,1)",
            rusqlite::params![
                id,
                project_id,
                doc_id,
                outline_chapter_id,
                chapter_no,
                title,
                body,
                word_count,
                status,
                audit_json,
                writing_card_json,
            ],
        )?;
        let _ = self.conn.execute(
            "UPDATE outline_chapters SET status='written', updated_at=datetime('now') WHERE id=?1",
            [&outline_chapter_id],
        );
        let _ = self.append_chapter_revision(&id, "agent", "")?;
        Ok(id)
    }
}
