//! writing_state
use super::*;

impl ProjectRepo<'_> {
    pub fn get_writing_state(&self, project_id: &str) -> Result<Option<WritingState>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT project_id, status, active_doc_id, current_chapter_no,
                    current_outline_chapter_id, progress_json
             FROM writing_state WHERE project_id = ?1",
        )?;
        let mut rows = stmt.query([project_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(WritingState {
                project_id: row.get(0)?,
                status: row.get(1)?,
                active_doc_id: row.get(2)?,
                current_chapter_no: row.get(3)?,
                current_outline_chapter_id: row.get(4)?,
                progress_json: row.get(5)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_writing_state(&self, st: &WritingState) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO writing_state (
                project_id, status, active_doc_id, current_chapter_no,
                current_outline_chapter_id, progress_json, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))
             ON CONFLICT(project_id) DO UPDATE SET
               status=excluded.status,
               active_doc_id=excluded.active_doc_id,
               current_chapter_no=excluded.current_chapter_no,
               current_outline_chapter_id=excluded.current_outline_chapter_id,
               progress_json=excluded.progress_json,
               updated_at=datetime('now')",
            rusqlite::params![
                st.project_id,
                st.status,
                st.active_doc_id,
                st.current_chapter_no,
                st.current_outline_chapter_id,
                st.progress_json,
            ],
        )?;
        Ok(())
    }

    pub fn ensure_writing_state(&self, project_id: &str) -> Result<WritingState, DbError> {
        if let Some(st) = self.get_writing_state(project_id)? {
            return Ok(st);
        }
        let ol = self.get_outline_state(project_id)?;
        let st = WritingState {
            project_id: project_id.to_string(),
            status: "idle".into(),
            active_doc_id: ol.as_ref().and_then(|o| o.active_doc_id.clone()),
            current_chapter_no: 1,
            current_outline_chapter_id: None,
            progress_json: "{}".into(),
        };
        self.upsert_writing_state(&st)?;
        Ok(st)
    }

    pub fn set_writing_chapter(
        &self,
        project_id: &str,
        chapter_no: i64,
        outline_chapter_id: Option<&str>,
        doc_id: Option<&str>,
    ) -> Result<WritingState, DbError> {
        let mut st = self.ensure_writing_state(project_id)?;
        st.current_chapter_no = chapter_no;
        if let Some(id) = outline_chapter_id {
            st.current_outline_chapter_id = Some(id.to_string());
        }
        if let Some(id) = doc_id {
            st.active_doc_id = Some(id.to_string());
        }
        st.status = "in_progress".into();
        self.upsert_writing_state(&st)?;
        Ok(st)
    }
}
