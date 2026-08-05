//! world_entities
use super::*;

impl ProjectRepo<'_> {

    pub fn list_items_with_state(&self, project_id: &str) -> Result<Vec<ItemWithState>, DbError> {
        self.list_items_with_state_before(project_id, None)
    }

    /// `before_chapter_no=Some(N)`：物品状态只取 `source_chapter_no < N`（NULL/0 保留）。
    pub fn list_items_with_state_before(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
    ) -> Result<Vec<ItemWithState>, DbError> {
        let state_filter = if before_chapter_no.is_some() {
            "AND (s.source_chapter_no IS NULL OR s.source_chapter_no = 0 OR s.source_chapter_no < ?2)"
        } else {
            ""
        };
        let sql = format!(
            "SELECT i.id, i.project_id, i.name, i.item_type, i.description, i.owner_character_id,
                    i.meta_json,
                    COALESCE((SELECT current_state FROM item_states s WHERE s.item_id=i.id
                              {state_filter}
                              ORDER BY seq_no DESC, updated_at DESC LIMIT 1), ''),
                    COALESCE((SELECT location_note FROM item_states s WHERE s.item_id=i.id
                              {state_filter}
                              ORDER BY seq_no DESC, updated_at DESC LIMIT 1), ''),
                    COALESCE((SELECT label FROM item_states s WHERE s.item_id=i.id
                              {state_filter}
                              ORDER BY seq_no DESC, updated_at DESC LIMIT 1), ''),
                    (SELECT source_chapter_no FROM item_states s WHERE s.item_id=i.id
                              {state_filter}
                              ORDER BY seq_no DESC, updated_at DESC LIMIT 1)
             FROM items i WHERE i.project_id=?1 ORDER BY i.name"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ItemWithState> {
            Ok(ItemWithState {
                item: ItemRow {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    name: row.get(2)?,
                    item_type: row.get(3)?,
                    description: row.get(4)?,
                    owner_character_id: row.get(5)?,
                    meta_json: row.get(6)?,
                },
                current_state: row.get(7)?,
                location_note: row.get(8)?,
                label: row.get(9)?,
                source_chapter_no: row.get(10)?,
            })
        };
        let rows = if let Some(before) = before_chapter_no {
            stmt.query_map(rusqlite::params![project_id, before], map_row)?
        } else {
            stmt.query_map([project_id], map_row)?
        };
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn list_faction_states(&self, project_id: &str) -> Result<Vec<FactionStateRow>, DbError> {
        self.list_faction_states_before(project_id, None)
    }

    /// `before_chapter_no=Some(N)`：势力快照只取 `source_chapter_no < N`。
    pub fn list_faction_states_before(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
    ) -> Result<Vec<FactionStateRow>, DbError> {
        let (sql, use_before) = if before_chapter_no.is_some() {
            (
                "SELECT f.id, f.project_id, f.lore_entry_id, f.faction_name, f.current_state, f.stance,
                        COALESCE(f.label,''), f.source_chapter_no
                 FROM faction_states f
                 INNER JOIN (
                   SELECT COALESCE(lore_entry_id, faction_name) AS k, MAX(seq_no) AS mx
                   FROM faction_states WHERE project_id=?1
                     AND (source_chapter_no IS NULL OR source_chapter_no = 0 OR source_chapter_no < ?2)
                   GROUP BY COALESCE(lore_entry_id, faction_name)
                 ) t ON COALESCE(f.lore_entry_id, f.faction_name)=t.k AND f.seq_no=t.mx
                 WHERE f.project_id=?1
                 ORDER BY f.faction_name",
                true,
            )
        } else {
            (
                "SELECT f.id, f.project_id, f.lore_entry_id, f.faction_name, f.current_state, f.stance,
                        COALESCE(f.label,''), f.source_chapter_no
                 FROM faction_states f
                 INNER JOIN (
                   SELECT COALESCE(lore_entry_id, faction_name) AS k, MAX(seq_no) AS mx
                   FROM faction_states WHERE project_id=?1
                   GROUP BY COALESCE(lore_entry_id, faction_name)
                 ) t ON COALESCE(f.lore_entry_id, f.faction_name)=t.k AND f.seq_no=t.mx
                 WHERE f.project_id=?1
                 ORDER BY f.faction_name",
                false,
            )
        };
        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<FactionStateRow> {
            Ok(FactionStateRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                lore_entry_id: row.get(2)?,
                faction_name: row.get(3)?,
                current_state: row.get(4)?,
                stance: row.get(5)?,
                label: row.get(6)?,
                source_chapter_no: row.get(7)?,
            })
        };
        let rows = if use_before {
            stmt.query_map(
                rusqlite::params![project_id, before_chapter_no.unwrap()],
                map_row,
            )?
        } else {
            stmt.query_map([project_id], map_row)?
        };
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn list_relationships(&self, project_id: &str) -> Result<Vec<RelationshipRow>, DbError> {
        self.list_relationships_before(project_id, None)
    }

    /// `before_chapter_no=Some(N)`：关系快照只取 `source_chapter_no < N`。
    pub fn list_relationships_before(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
    ) -> Result<Vec<RelationshipRow>, DbError> {
        let (sql, use_before) = if before_chapter_no.is_some() {
            (
                "SELECT r.id, r.project_id, r.from_character_id, r.to_character_id, r.relation_type,
                        r.description, r.status, COALESCE(r.label,''), r.source_chapter_no
                 FROM relationships r
                 INNER JOIN (
                   SELECT from_character_id, to_character_id, relation_type, MAX(seq_no) AS mx
                   FROM relationships WHERE project_id=?1
                     AND (source_chapter_no IS NULL OR source_chapter_no = 0 OR source_chapter_no < ?2)
                   GROUP BY from_character_id, to_character_id, relation_type
                 ) t ON r.from_character_id=t.from_character_id
                    AND r.to_character_id=t.to_character_id
                    AND r.relation_type=t.relation_type
                    AND r.seq_no=t.mx
                 WHERE r.project_id=?1
                 ORDER BY r.updated_at DESC",
                true,
            )
        } else {
            (
                "SELECT r.id, r.project_id, r.from_character_id, r.to_character_id, r.relation_type,
                        r.description, r.status, COALESCE(r.label,''), r.source_chapter_no
                 FROM relationships r
                 INNER JOIN (
                   SELECT from_character_id, to_character_id, relation_type, MAX(seq_no) AS mx
                   FROM relationships WHERE project_id=?1
                   GROUP BY from_character_id, to_character_id, relation_type
                 ) t ON r.from_character_id=t.from_character_id
                    AND r.to_character_id=t.to_character_id
                    AND r.relation_type=t.relation_type
                    AND r.seq_no=t.mx
                 WHERE r.project_id=?1
                 ORDER BY r.updated_at DESC",
                false,
            )
        };
        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<RelationshipRow> {
            Ok(RelationshipRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                from_character_id: row.get(2)?,
                to_character_id: row.get(3)?,
                relation_type: row.get(4)?,
                description: row.get(5)?,
                status: row.get(6)?,
                label: row.get(7)?,
                source_chapter_no: row.get(8)?,
            })
        };
        let rows = if use_before {
            stmt.query_map(
                rusqlite::params![project_id, before_chapter_no.unwrap()],
                map_row,
            )?
        } else {
            stmt.query_map([project_id], map_row)?
        };
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn find_item_by_name(
        &self,
        project_id: &str,
        name: &str,
    ) -> Result<Option<ItemRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, name, item_type, description, owner_character_id, meta_json
             FROM items WHERE project_id=?1 AND name=?2 LIMIT 1",
        )?;
        let mut rows = stmt.query(rusqlite::params![project_id, name])?;
        if let Some(row) = rows.next()? {
            Ok(Some(ItemRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                item_type: row.get(3)?,
                description: row.get(4)?,
                owner_character_id: row.get(5)?,
                meta_json: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }
}
