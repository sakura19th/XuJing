//! outline_bridge
use super::*;

impl ProjectRepo<'_> {

    pub fn get_outline_chapter(
        &self,
        chapter_id: &str,
    ) -> Result<Option<crate::OutlineChapter>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, volume_id, chapter_no, title, core_event, emotion_arc,
                    ending_hook, conflict_type, shuangdian, plot_enrichment, cast_ids_json,
                    lore_ref_ids_json, causal_from_prev, status
             FROM outline_chapters WHERE id=?1",
        )?;
        let mut rows = stmt.query([chapter_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(crate::OutlineChapter {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                volume_id: row.get(2)?,
                chapter_no: row.get(3)?,
                title: row.get(4)?,
                core_event: row.get(5)?,
                emotion_arc: row.get(6)?,
                ending_hook: row.get(7)?,
                conflict_type: row.get(8)?,
                shuangdian: row.get(9)?,
                plot_enrichment: row.get(10)?,
                cast_ids_json: row.get(11)?,
                lore_ref_ids_json: row.get(12)?,
                causal_from_prev: row.get(13)?,
                status: row.get(14)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn find_outline_chapter_by_no(
        &self,
        doc_id: &str,
        chapter_no: i64,
    ) -> Result<Option<crate::OutlineChapter>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, doc_id, volume_id, chapter_no, title, core_event, emotion_arc,
                    ending_hook, conflict_type, shuangdian, plot_enrichment, cast_ids_json,
                    lore_ref_ids_json, causal_from_prev, status
             FROM outline_chapters WHERE doc_id=?1 AND chapter_no=?2",
        )?;
        let mut rows = stmt.query(rusqlite::params![doc_id, chapter_no])?;
        if let Some(row) = rows.next()? {
            Ok(Some(crate::OutlineChapter {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                volume_id: row.get(2)?,
                chapter_no: row.get(3)?,
                title: row.get(4)?,
                core_event: row.get(5)?,
                emotion_arc: row.get(6)?,
                ending_hook: row.get(7)?,
                conflict_type: row.get(8)?,
                shuangdian: row.get(9)?,
                plot_enrichment: row.get(10)?,
                cast_ids_json: row.get(11)?,
                lore_ref_ids_json: row.get(12)?,
                causal_from_prev: row.get(13)?,
                status: row.get(14)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list_beats_for_chapter(
        &self,
        chapter_id: &str,
    ) -> Result<Vec<crate::OutlineBeat>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chapter_id, beat_no, function, summary, dialogue, description_focus,
                    pace, word_estimate, emotion_beat, foreshadow_action
             FROM outline_beats WHERE chapter_id=?1 ORDER BY beat_no",
        )?;
        let rows = stmt.query_map([chapter_id], |row| {
            Ok(crate::OutlineBeat {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                beat_no: row.get(2)?,
                function: row.get(3)?,
                summary: row.get(4)?,
                dialogue: row.get(5)?,
                description_focus: row.get(6)?,
                pace: row.get(7)?,
                word_estimate: row.get(8)?,
                emotion_beat: row.get(9)?,
                foreshadow_action: row.get(10)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
}
