//! outputs 与 usage_logs。
use super::*;

impl<'a> ProjectRepo<'a> {

    pub fn insert_output(
        &self,
        project_id: &str,
        scene_id: Option<&str>,
        narrative: &str,
    ) -> Result<String, DbError> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO outputs (id, project_id, scene_id, narrative) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, project_id, scene_id, narrative],
        )?;
        Ok(id)
    }


    pub fn count_outputs(&self, project_id: &str) -> Result<usize, DbError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outputs WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }


    pub fn list_outputs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<OutputRow>, DbError> {
        self.list_outputs_filtered(project_id, limit, None, None)
    }


    pub fn list_outputs_filtered(
        &self,
        project_id: &str,
        limit: usize,
        q: Option<&str>,
        scene_id: Option<&str>,
    ) -> Result<Vec<OutputRow>, DbError> {
        let mut sql = String::from(
            "SELECT id, project_id, scene_id, narrative, created_at FROM outputs
             WHERE project_id = ?1",
        );
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(project_id.to_string())];
        if let Some(scene) = scene_id.filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" AND scene_id = ?{}", params.len() + 1));
            params.push(Box::new(scene.to_string()));
        }
        if let Some(query) = q.filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" AND narrative LIKE ?{}", params.len() + 1));
            params.push(Box::new(format!("%{query}%")));
        }
        sql.push_str(&format!(
            " ORDER BY created_at DESC LIMIT ?{}",
            params.len() + 1
        ));
        params.push(Box::new(limit as i64));

        let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(param_refs.as_slice(), |row| {
            Ok(OutputRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                scene_id: row.get(2)?,
                narrative: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    pub fn get_output(&self, id: &str) -> Result<OutputRow, DbError> {
        self.conn
            .query_row(
                "SELECT id, project_id, scene_id, narrative, created_at FROM outputs WHERE id = ?1",
                [id],
                |row| {
                    Ok(OutputRow {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        scene_id: row.get(2)?,
                        narrative: row.get(3)?,
                        created_at: row.get(4)?,
                    })
                },
            )
            .map_err(|_| DbError::NotFound(format!("output {id}")))
    }


    pub fn insert_usage(
        &self,
        project_id: &str,
        model: &str,
        prompt_tokens: i64,
        completion_tokens: i64,
    ) -> Result<String, DbError> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO usage_logs (id, project_id, model, prompt_tokens, completion_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, project_id, model, prompt_tokens, completion_tokens],
        )?;
        Ok(id)
    }


    pub fn sum_usage(&self, project_id: &str) -> Result<UsageSummary, DbError> {
        let (count, prompt, completion): (i64, i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0)
             FROM usage_logs WHERE project_id = ?1",
            [project_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok(UsageSummary {
            call_count: count as usize,
            prompt_tokens: prompt,
            completion_tokens: completion,
        })
    }


    pub fn list_recent_usage(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<UsageRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, model, prompt_tokens, completion_tokens, created_at FROM usage_logs
             WHERE project_id = ?1 ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![project_id, limit as i64], |row| {
            Ok(UsageRow {
                id: row.get(0)?,
                model: row.get(1)?,
                prompt_tokens: row.get(2)?,
                completion_tokens: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

}
