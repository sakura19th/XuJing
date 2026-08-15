//! 项目 / 场景 / 事件。
use super::*;

impl<'a> ProjectRepo<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }


    pub fn connection(&self) -> &Connection {
        self.conn
    }


    pub fn create_project(&self, name: &str, root_path: &str) -> Result<Project, DbError> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO projects (id, name, root_path) VALUES (?1, ?2, ?3)",
            rusqlite::params![id, name, root_path],
        )?;
        Ok(Project {
            id,
            name: name.to_string(),
            root_path: root_path.to_string(),
        })
    }


    pub fn get_project(&self, id: &str) -> Result<Project, DbError> {
        self.conn
            .query_row(
                "SELECT id, name, root_path FROM projects WHERE id = ?1",
                [id],
                |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        root_path: row.get(2)?,
                    })
                },
            )
            .map_err(|_| DbError::NotFound(format!("project {id}")))
    }


    pub fn get_first_project(&self) -> Result<Project, DbError> {
        self.conn
            .query_row(
                "SELECT id, name, root_path FROM projects ORDER BY created_at LIMIT 1",
                [],
                |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        root_path: row.get(2)?,
                    })
                },
            )
            .map_err(|_| DbError::NotFound("no project".into()))
    }


    pub fn insert_scene(
        &self,
        project_id: &str,
        name: &str,
        description: &str,
    ) -> Result<Scene, DbError> {
        self.insert_scene_ex(project_id, name, description, false)
    }


    pub fn insert_scene_ex(
        &self,
        project_id: &str,
        name: &str,
        description: &str,
        is_placeholder: bool,
    ) -> Result<Scene, DbError> {
        let id = Uuid::new_v4().to_string();
        let ph = if is_placeholder { 1 } else { 0 };
        self.conn.execute(
            "INSERT INTO scenes (id, project_id, name, description, is_placeholder) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, project_id, name, description, ph],
        )?;
        Ok(Scene {
            id,
            project_id: project_id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            atmosphere: String::new(),
            time: String::new(),
            is_placeholder,
        })
    }


    pub fn list_scenes(&self, project_id: &str) -> Result<Vec<Scene>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, name, description, COALESCE(is_placeholder, 0), COALESCE(atmosphere,''), COALESCE(time,'') FROM scenes WHERE project_id = ?1 ORDER BY sort_order, created_at",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok(Scene {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                description: row.get(3)?,
                is_placeholder: row.get::<_, i64>(4)? != 0,
                atmosphere: row.get(5)?,
                time: row.get(6)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    pub fn find_scene_by_name(&self, project_id: &str, name: &str) -> Result<Option<Scene>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, name, description, COALESCE(is_placeholder, 0), COALESCE(atmosphere,''), COALESCE(time,'') FROM scenes WHERE project_id = ?1 AND name = ?2 LIMIT 1",
        )?;
        let mut rows = stmt.query_map(rusqlite::params![project_id, name], |row| {
            Ok(Scene {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                description: row.get(3)?,
                is_placeholder: row.get::<_, i64>(4)? != 0,
                atmosphere: row.get(5)?,
                time: row.get(6)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    pub fn update_scene_description(&self, scene_id: &str, description: &str) -> Result<(), DbError> {
        let n = self.conn.execute(
            "UPDATE scenes SET description = ?1 WHERE id = ?2",
            rusqlite::params![description, scene_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("scene {scene_id}")));
        }
        Ok(())
    }


    /// 按名更新或插入场景；更新时清 placeholder。
    pub fn upsert_scene(
        &self,
        project_id: &str,
        name: &str,
        description: &str,
        id: Option<&str>,
    ) -> Result<Scene, DbError> {
        if let Some(id) = id {
            let n = self.conn.execute(
                "UPDATE scenes SET name = ?1, description = ?2, is_placeholder = 0 WHERE id = ?3 AND project_id = ?4",
                rusqlite::params![name, description, id, project_id],
            )?;
            if n == 0 {
                return Err(DbError::NotFound(format!("scene {id}")));
            }
            return Ok(Scene {
                id: id.to_string(),
                project_id: project_id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                atmosphere: String::new(),
                time: String::new(),
                is_placeholder: false,
            });
        }
        if let Some(existing) = self.find_scene_by_name(project_id, name)? {
            self.conn.execute(
                "UPDATE scenes SET description = ?1, is_placeholder = 0 WHERE id = ?2",
                rusqlite::params![description, existing.id],
            )?;
            Ok(Scene {
                id: existing.id,
                project_id: project_id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                atmosphere: existing.atmosphere,
                time: existing.time,
                is_placeholder: false,
            })
        } else if let Some(ph) = self
            .list_scenes(project_id)?
            .into_iter()
            .find(|s| s.is_placeholder)
        {
            self.conn.execute(
                "UPDATE scenes SET name = ?1, description = ?2, is_placeholder = 0 WHERE id = ?3",
                rusqlite::params![name, description, ph.id],
            )?;
            Ok(Scene {
                id: ph.id,
                project_id: project_id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                atmosphere: ph.atmosphere,
                time: ph.time,
                is_placeholder: false,
            })
        } else {
            self.insert_scene(project_id, name, description)
        }
    }

    /// 带氛围/时间锚的全字段版本；更新时同时写 atmosphere/time（空串即清空）。
    pub fn upsert_scene_full(
        &self,
        project_id: &str,
        name: &str,
        description: &str,
        atmosphere: &str,
        time: &str,
        id: Option<&str>,
    ) -> Result<Scene, DbError> {
        if let Some(id) = id {
            let n = self.conn.execute(
                "UPDATE scenes SET name = ?1, description = ?2, atmosphere = ?3, time = ?4, is_placeholder = 0 WHERE id = ?5 AND project_id = ?6",
                rusqlite::params![name, description, atmosphere, time, id, project_id],
            )?;
            if n == 0 {
                return Err(DbError::NotFound(format!("scene {id}")));
            }
            return Ok(Scene {
                id: id.to_string(),
                project_id: project_id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                atmosphere: atmosphere.to_string(),
                time: time.to_string(),
                is_placeholder: false,
            });
        }
        if let Some(existing) = self.find_scene_by_name(project_id, name)? {
            self.conn.execute(
                "UPDATE scenes SET description = ?1, atmosphere = ?2, time = ?3, is_placeholder = 0 WHERE id = ?4",
                rusqlite::params![description, atmosphere, time, existing.id],
            )?;
            Ok(Scene {
                id: existing.id,
                project_id: project_id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                atmosphere: atmosphere.to_string(),
                time: time.to_string(),
                is_placeholder: false,
            })
        } else {
            let s = self.insert_scene(project_id, name, description)?;
            self.conn.execute(
                "UPDATE scenes SET atmosphere = ?1, time = ?2 WHERE id = ?3",
                rusqlite::params![atmosphere, time, s.id],
            )?;
            Ok(Scene {
                atmosphere: atmosphere.to_string(),
                time: time.to_string(),
                ..s
            })
        }
    }


    /// 清除 init 时代遗留的占位场景/角色（`is_placeholder=1`）。
    /// 建设定确认写入的正式条目不受影响。
    pub fn purge_placeholders(&self, project_id: &str) -> Result<(usize, usize), DbError> {
        let scenes = self.conn.execute(
            "DELETE FROM scenes WHERE project_id = ?1 AND COALESCE(is_placeholder, 0) = 1",
            rusqlite::params![project_id],
        )?;
        let chars = self.conn.execute(
            "DELETE FROM characters WHERE project_id = ?1 AND COALESCE(is_placeholder, 0) = 1",
            rusqlite::params![project_id],
        )?;
        Ok((scenes, chars))
    }


    pub fn insert_event(
        &self,
        project_id: &str,
        scene_id: Option<&str>,
        timestamp: &str,
        description: &str,
    ) -> Result<EventRow, DbError> {
        self.insert_event_ex(
            project_id,
            scene_id,
            timestamp,
            description,
            "",
            None,
            None,
            None,
        )
    }


    pub fn insert_event_ex(
        &self,
        project_id: &str,
        scene_id: Option<&str>,
        timestamp: &str,
        description: &str,
        title: &str,
        event_no: Option<i64>,
        source_chapter_no: Option<i64>,
        source_chapter_id: Option<&str>,
    ) -> Result<EventRow, DbError> {
        let id = Uuid::new_v4().to_string();
        let no = if let Some(n) = event_no.filter(|n| *n > 0) {
            n
        } else {
            self.conn
                .query_row(
                    "SELECT COALESCE(MAX(event_no), 0) + 1 FROM events WHERE project_id=?1",
                    [project_id],
                    |row| row.get(0),
                )
                .unwrap_or(1)
        };
        let title = if title.trim().is_empty() {
            description.chars().take(24).collect::<String>()
        } else {
            title.to_string()
        };
        self.conn.execute(
            "INSERT INTO events (
                id, project_id, scene_id, timestamp, description,
                title, event_no, source_chapter_no, source_chapter_id
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            rusqlite::params![
                id,
                project_id,
                scene_id,
                timestamp,
                description,
                title,
                no,
                source_chapter_no,
                source_chapter_id,
            ],
        )?;
        Ok(EventRow {
            id,
            project_id: project_id.to_string(),
            scene_id: scene_id.map(|s| s.to_string()),
            timestamp: timestamp.to_string(),
            description: description.to_string(),
        })
    }


    pub fn list_recent_events(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<EventRow>, DbError> {
        self.list_recent_events_before(project_id, None, limit)
    }


    /// `before_chapter_no=Some(N)` 时排除 `source_chapter_no >= N` 的事件（开书前 NULL/0 保留）。
    pub fn list_recent_events_before(
        &self,
        project_id: &str,
        before_chapter_no: Option<i64>,
        limit: usize,
    ) -> Result<Vec<EventRow>, DbError> {
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<EventRow> {
            Ok(EventRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                scene_id: row.get(2)?,
                timestamp: row.get(3)?,
                description: row.get(4)?,
            })
        };
        if let Some(before) = before_chapter_no {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, scene_id, timestamp, description FROM events
                 WHERE project_id = ?1
                   AND (source_chapter_no IS NULL OR source_chapter_no = 0 OR source_chapter_no < ?2)
                 ORDER BY created_at DESC LIMIT ?3",
            )?;
            let rows = stmt.query_map(
                rusqlite::params![project_id, before, limit as i64],
                map_row,
            )?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, scene_id, timestamp, description FROM events
                 WHERE project_id = ?1 ORDER BY created_at DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(rusqlite::params![project_id, limit as i64], map_row)?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        }
    }


    /// 项目内已入库正文的最大章号（供写回缺省 source_chapter_no）。
    pub fn latest_chapter_no(&self, project_id: &str) -> Result<Option<i64>, DbError> {
        let n: Option<i64> = self.conn.query_row(
            "SELECT MAX(chapter_no) FROM chapters WHERE project_id=?1",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(n.filter(|v| *v > 0))
    }

}
