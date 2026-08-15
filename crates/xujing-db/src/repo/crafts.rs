//! 项目技法表 CRUD / 导入导出 / lookup。
use super::*;

impl<'a> ProjectRepo<'a> {

    /// 清除 init 曾预置的示例技法标题。
    pub fn purge_example_crafts(&self, project_id: &str) -> Result<usize, DbError> {
        const TITLES: &[&str] = &[
            "示例·开场定调",
            "示例·小动作见性格",
            "示例·问答交错",
        ];
        let mut total = 0usize;
        for (_, table) in CRAFT_TABLES {
            for title in TITLES {
                total += self.conn.execute(
                    &format!("DELETE FROM {table} WHERE project_id = ?1 AND title = ?2"),
                    rusqlite::params![project_id, title],
                )?;
            }
        }
        Ok(total)
    }


    /// 导出整库技法（全 project），供世界快照 restore / Web 导出。
    pub fn export_all_crafts(&self) -> Result<CraftsBundle, DbError> {
        Ok(CraftsBundle {
            format: crafts_format_v1(),
            exported_at: chrono_like_now(),
            writing_styles: self.list_craft_table_all("crafts_writing_styles")?,
            shuangdian: self.list_craft_table_all("crafts_shuangdian")?,
            character: self.list_craft_table_all("crafts_character")?,
            foreshadowing: self.list_craft_table_all("crafts_foreshadowing")?,
            outline_master: self.list_craft_table_all("crafts_outline_master")?,
            outline_volume_chapter: self.list_craft_table_all("crafts_outline_volume_chapter")?,
            outline_beats: self.list_craft_table_all("crafts_outline_beats")?,
        })
    }


    /// 导出指定项目技法包（Web）。
    pub fn export_project_crafts(&self, project_id: &str) -> Result<CraftsBundle, DbError> {
        Ok(CraftsBundle {
            format: crafts_format_v1(),
            exported_at: chrono_like_now(),
            writing_styles: self.list_craft_table_for_project("crafts_writing_styles", project_id)?,
            shuangdian: self.list_craft_table_for_project("crafts_shuangdian", project_id)?,
            character: self.list_craft_table_for_project("crafts_character", project_id)?,
            foreshadowing: self.list_craft_table_for_project("crafts_foreshadowing", project_id)?,
            outline_master: self
                .list_craft_table_for_project("crafts_outline_master", project_id)?,
            outline_volume_chapter: self
                .list_craft_table_for_project("crafts_outline_volume_chapter", project_id)?,
            outline_beats: self.list_craft_table_for_project("crafts_outline_beats", project_id)?,
        })
    }


    pub(crate) fn list_craft_table_for_project(
        &self,
        table: &str,
        project_id: &str,
    ) -> Result<Vec<CraftBundleRow>, DbError> {
        let sql = format!(
            "SELECT id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, sample, sample_anchor, version
             FROM {table} WHERE project_id = ?1 ORDER BY created_at, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([project_id], |row| {
            Ok(CraftBundleRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                source_path: row.get(3)?,
                one_liner: row.get(4)?,
                style_path: row.get(5)?,
                prompt_block: row.get(6)?,
                profile_json: row.get(7)?,
                sample: row.get(8)?,
                sample_anchor: row.get(9)?,
                version: row.get(10)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    pub(crate) fn list_craft_table_all(&self, table: &str) -> Result<Vec<CraftBundleRow>, DbError> {
        let sql = format!(
            "SELECT id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, sample, sample_anchor, version
             FROM {table} ORDER BY created_at, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(CraftBundleRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                source_path: row.get(3)?,
                one_liner: row.get(4)?,
                style_path: row.get(5)?,
                prompt_block: row.get(6)?,
                profile_json: row.get(7)?,
                sample: row.get(8)?,
                sample_anchor: row.get(9)?,
                version: row.get(10)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }


    /// 用导出的技法整表替换当前库中的全部 crafts_*。
    pub fn replace_all_crafts(&self, bundle: &CraftsBundle) -> Result<(), DbError> {
        for (_, table) in CRAFT_TABLES {
            self.conn.execute(&format!("DELETE FROM {table}"), [])?;
        }
        self.insert_craft_table_rows("crafts_writing_styles", &bundle.writing_styles)?;
        self.insert_craft_table_rows("crafts_shuangdian", &bundle.shuangdian)?;
        self.insert_craft_table_rows("crafts_character", &bundle.character)?;
        self.insert_craft_table_rows("crafts_foreshadowing", &bundle.foreshadowing)?;
        self.insert_craft_table_rows("crafts_outline_master", &bundle.outline_master)?;
        self.insert_craft_table_rows(
            "crafts_outline_volume_chapter",
            &bundle.outline_volume_chapter,
        )?;
        self.insert_craft_table_rows("crafts_outline_beats", &bundle.outline_beats)?;
        Ok(())
    }


    pub(crate) fn insert_craft_table_rows(
        &self,
        table: &str,
        rows: &[CraftBundleRow],
    ) -> Result<(), DbError> {
        for r in rows {
            let id = if r.id.trim().is_empty() {
                Uuid::new_v4().to_string()
            } else {
                r.id.clone()
            };
            self.conn.execute(
                &format!(
                    "INSERT INTO {table}
                      (id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, version)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                rusqlite::params![
                    id,
                    r.project_id,
                    r.title,
                    r.source_path,
                    r.one_liner,
                    r.style_path,
                    r.prompt_block,
                    r.profile_json,
                    r.version.max(1),
                ],
            )?;
        }
        Ok(())
    }


    /// 按 source_path UPSERT 导入技法包（不删其它行）。
    pub fn import_crafts_bundle(
        &self,
        project_id: &str,
        bundle: &CraftsBundle,
    ) -> Result<usize, DbError> {
        let mut n = 0usize;
        n += self.upsert_craft_table_rows(project_id, "crafts_writing_styles", &bundle.writing_styles)?;
        n += self.upsert_craft_table_rows(project_id, "crafts_shuangdian", &bundle.shuangdian)?;
        n += self.upsert_craft_table_rows(project_id, "crafts_character", &bundle.character)?;
        n += self.upsert_craft_table_rows(project_id, "crafts_foreshadowing", &bundle.foreshadowing)?;
        n += self.upsert_craft_table_rows(project_id, "crafts_outline_master", &bundle.outline_master)?;
        n += self.upsert_craft_table_rows(
            project_id,
            "crafts_outline_volume_chapter",
            &bundle.outline_volume_chapter,
        )?;
        n += self.upsert_craft_table_rows(project_id, "crafts_outline_beats", &bundle.outline_beats)?;
        Ok(n)
    }


    pub(crate) fn upsert_craft_table_rows(
        &self,
        project_id: &str,
        table: &str,
        rows: &[CraftBundleRow],
    ) -> Result<usize, DbError> {
        let mut applied = 0usize;
        for r in rows {
            let mut source = r.source_path.trim().to_string();
            if source.is_empty() {
                source = format!("import:{}", r.title.trim());
            }
            if source.is_empty() || source == "import:" {
                continue;
            }
            let title = if r.title.trim().is_empty() {
                source.clone()
            } else {
                r.title.clone()
            };
            let existing: Option<(String, i64)> = self
                .conn
                .query_row(
                    &format!(
                        "SELECT id, version FROM {table} WHERE project_id = ?1 AND source_path = ?2 LIMIT 1"
                    ),
                    rusqlite::params![project_id, source],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((id, ver)) = existing {
                self.conn.execute(
                    &format!(
                        "UPDATE {table} SET title=?1, one_liner=?2, style_path=?3, prompt_block=?4,
                         profile_json=?5, sample=?6, sample_anchor=?7, version=?8, updated_at=datetime('now')
                         WHERE id=?9"
                    ),
                    rusqlite::params![
                        title,
                        r.one_liner,
                        r.style_path,
                        r.prompt_block,
                        r.profile_json,
                        r.sample,
                        r.sample_anchor,
                        ver + 1,
                        id
                    ],
                )?;
            } else {
                let id = Uuid::new_v4().to_string();
                self.conn.execute(
                    &format!(
                        "INSERT INTO {table}
                          (id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json,
                           sample, sample_anchor, version)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1)"
                    ),
                    rusqlite::params![
                        id,
                        project_id,
                        title,
                        source,
                        r.one_liner,
                        r.style_path,
                        r.prompt_block,
                        r.profile_json,
                        r.sample,
                        r.sample_anchor,
                    ],
                )?;
            }
            applied += 1;
        }
        Ok(applied)
    }


    /// 每表取最新若干条；按 agent 过滤种类，最多 `limit` 条。
    pub fn list_craft_snippets(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<CraftSnippet>, DbError> {
        self.list_craft_snippets_for_agent(project_id, "", limit)
    }


    /// outline：总纲+卷章+人物技法；body：文风+细纲简述（爽点走专用槽简述；完整 Profile 在 body_audit）；
    /// polish：仅文风+细纲完整 Profile；character/shuangdian：专属技法；其它：默认文风等。
    pub fn list_craft_snippets_for_agent(
        &self,
        project_id: &str,
        agent_id: &str,
        limit: usize,
    ) -> Result<Vec<CraftSnippet>, DbError> {
        let all = self.list_crafts(project_id)?;
        let allow = |t: &str| -> bool {
            match agent_id {
                "outline" => {
                    t == "outline_master"
                        || t == "outline_volume_chapter"
                        || t == "character"
                }
                // 爽点完整 Profile 走专用槽 {{shuangdian}}，不进 crafts_block 以免双份
                "body" | "drive" => {
                    matches!(
                        t,
                        "writing_styles" | "character" | "foreshadowing" | "outline_beats"
                    )
                }
                "polish" => matches!(t, "writing_styles" | "outline_beats"),
                "character" => t == "character",
                "shuangdian" => t == "shuangdian",
                _ => {
                    matches!(
                        t,
                        "writing_styles" | "shuangdian" | "character" | "foreshadowing"
                    )
                }
            }
        };
        Ok(all
            .into_iter()
            .filter(|row| allow(&row.craft_type))
            .take(limit)
            .map(|row| {
                let content = append_craft_sample(
                    &craft_body_for_agent(
                        agent_id,
                        &row.craft_type,
                        &row.prompt_block,
                        &row.profile_json,
                        &row.one_liner,
                    ),
                    &row.sample,
                    &row.sample_anchor,
                );
                CraftSnippet {
                    craft_id: row.id,
                    craft_type: row.craft_type,
                    title: row.title,
                    content,
                    version: row.version,
                    source_path: row.source_path,
                }
            })
            .collect())
    }


    /// 列出项目全部技法（多表合并），按更新时间倒序。
    pub fn list_crafts(&self, project_id: &str) -> Result<Vec<CraftRow>, DbError> {
        let mut out = Vec::new();
        for (kind, table) in CRAFT_TABLES {
            let sql = format!(
                "SELECT id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, sample, sample_anchor, version
                 FROM {table} WHERE project_id = ?1 ORDER BY updated_at DESC, created_at DESC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map([project_id], |row| {
                Ok(CraftRow {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    craft_type: (*kind).into(),
                    title: row.get(2)?,
                    source_path: row.get(3)?,
                    one_liner: row.get(4)?,
                    style_path: row.get(5)?,
                    prompt_block: row.get(6)?,
                    profile_json: row.get(7)?,
                    sample: row.get(8)?,
                    sample_anchor: row.get(9)?,
                    version: row.get(10)?,
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        out.sort_by(|a, b| b.version.cmp(&a.version));
        Ok(out)
    }


    /// 最新一条技法档案（有 prompt 或实质 profile 即可）。
    pub fn latest_craft_row(
        &self,
        kind: CraftExtractKind,
        project_id: &str,
    ) -> Result<Option<CraftRow>, DbError> {
        if kind == CraftExtractKind::Custom {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, title, source_path, brief, scope_json, prompt_block, profile_json
                 FROM crafts_custom
                 WHERE project_id = ?1
                   AND (TRIM(prompt_block) != '' OR (TRIM(profile_json) != '' AND TRIM(profile_json) != '{}'))
                 ORDER BY updated_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query_map([project_id], |row| {
                Ok(CraftRow {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    craft_type: "custom".into(),
                    title: row.get(2)?,
                    source_path: row.get(3)?,
                    one_liner: row.get(5)?,
                    style_path: row.get(4)?,
                    prompt_block: row.get(6)?,
                    profile_json: row.get(7)?,
                    // crafts_custom 无 sample 列
                    sample: String::new(),
                    sample_anchor: String::new(),
                    version: 1,
                })
            })?;
            return Ok(rows.next().transpose()?);
        }
        let table = kind.table();
        let sql = format!(
            "SELECT id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, sample, sample_anchor, version
             FROM {table}
             WHERE project_id = ?1
               AND (TRIM(prompt_block) != '' OR (TRIM(profile_json) != '' AND TRIM(profile_json) != '{{}}'))
             ORDER BY updated_at DESC, version DESC LIMIT 1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map([project_id], |row| {
            Ok(CraftRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                craft_type: kind.as_str().into(),
                title: row.get(2)?,
                source_path: row.get(3)?,
                one_liner: row.get(4)?,
                style_path: row.get(5)?,
                prompt_block: row.get(6)?,
                profile_json: row.get(7)?,
                sample: row.get(8)?,
                sample_anchor: row.get(9)?,
                version: row.get(10)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    /// 最新人物塑造技法简述（兼容旧调用；专用槽请用 latest_craft_row + craft_body_for_agent）。
    pub fn latest_character_craft_prompt(
        &self,
        project_id: &str,
    ) -> Result<Option<(String, String)>, DbError> {
        Ok(self
            .latest_craft_row(CraftExtractKind::Character, project_id)?
            .map(|r| {
                (
                    r.title,
                    craft_brief(&r.prompt_block, &r.one_liner),
                )
            })
            .filter(|(_, body)| !body.trim().is_empty()))
    }


    /// 最新爽点技法简述（兼容旧调用）。
    pub fn latest_shuangdian_craft_prompt(
        &self,
        project_id: &str,
    ) -> Result<Option<(String, String)>, DbError> {
        Ok(self
            .latest_craft_row(CraftExtractKind::Shuangdian, project_id)?
            .map(|r| {
                (
                    r.title,
                    craft_brief(&r.prompt_block, &r.one_liner),
                )
            })
            .filter(|(_, body)| !body.trim().is_empty()))
    }


    /// body_audit 用：文风 / 细纲 / 爽点完整 Profile（无实质 profile 则回退简述）。
    pub fn render_body_audit_crafts_full(&self, project_id: &str) -> Result<String, DbError> {
        let kinds = [
            (CraftExtractKind::WritingStyle, "文风"),
            (CraftExtractKind::OutlineBeats, "细纲"),
            (CraftExtractKind::Shuangdian, "爽点"),
        ];
        let mut parts = Vec::new();
        for (kind, label) in kinds {
            match self.latest_craft_row(kind, project_id)? {
                Some(r) => {
                    let body = append_craft_sample(
                        &craft_full_for_audit(&r.prompt_block, &r.profile_json, &r.one_liner),
                        &r.sample,
                        &r.sample_anchor,
                    );
                    if body.trim().is_empty() {
                        parts.push(format!("〔{label}〕未注入"));
                    } else {
                        parts.push(format!("〔{label} · {}〕\n{body}", r.title));
                    }
                }
                None => parts.push(format!("〔{label}〕未注入")),
            }
        }
        Ok(parts.join("\n\n"))
    }


    pub fn find_writing_style_by_source(
        &self,
        project_id: &str,
        source_path: &str,
    ) -> Result<Option<CraftRow>, DbError> {
        self.find_craft_by_source(CraftExtractKind::WritingStyle, project_id, source_path)
    }


    /// 按种类 + source_path 查找已有技法行。
    pub fn find_craft_by_source(
        &self,
        kind: CraftExtractKind,
        project_id: &str,
        source_path: &str,
    ) -> Result<Option<CraftRow>, DbError> {
        if !kind.writes_project_craft() {
            return Ok(None);
        }
        if kind == CraftExtractKind::Custom {
            return self.find_crafts_custom_row(project_id, source_path, None);
        }
        let table = kind.table();
        let sql = format!(
            "SELECT id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, sample, sample_anchor, version
             FROM {table}
             WHERE project_id = ?1 AND source_path = ?2
             LIMIT 1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map(rusqlite::params![project_id, source_path], |row| {
            Ok(CraftRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                craft_type: kind.as_str().into(),
                title: row.get(2)?,
                source_path: row.get(3)?,
                one_liner: row.get(4)?,
                style_path: row.get(5)?,
                prompt_block: row.get(6)?,
                profile_json: row.get(7)?,
                sample: row.get(8)?,
                sample_anchor: row.get(9)?,
                version: row.get(10)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    /// 自定义技法：按 source（可选 title）取最新一行，映射为 CraftRow。
    pub fn find_crafts_custom_row(
        &self,
        project_id: &str,
        source_path: &str,
        title: Option<&str>,
    ) -> Result<Option<CraftRow>, DbError> {
        let source_path = source_path.trim();
        if let Some(t) = title.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_id, title, source_path, brief, scope_json, prompt_block, profile_json
                 FROM crafts_custom
                 WHERE project_id=?1 AND source_path=?2 AND title=?3 LIMIT 1",
            )?;
            let mut rows = stmt.query_map(
                rusqlite::params![project_id, source_path, t],
                |row| {
                    Ok(CraftRow {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        craft_type: "custom".into(),
                        title: row.get(2)?,
                        source_path: row.get(3)?,
                        one_liner: row.get(5)?, // scope_json
                        style_path: row.get(4)?, // brief
                        prompt_block: row.get(6)?,
                        profile_json: row.get(7)?,
                        sample: String::new(),
                        sample_anchor: String::new(),
                        version: 1,
                    })
                },
            )?;
            return Ok(rows.next().transpose()?);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, source_path, brief, scope_json, prompt_block, profile_json
             FROM crafts_custom
             WHERE project_id=?1 AND source_path=?2
             ORDER BY updated_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query_map(rusqlite::params![project_id, source_path], |row| {
            Ok(CraftRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                craft_type: "custom".into(),
                title: row.get(2)?,
                source_path: row.get(3)?,
                one_liner: row.get(5)?,
                style_path: row.get(4)?,
                prompt_block: row.get(6)?,
                profile_json: row.get(7)?,
                sample: String::new(),
                sample_anchor: String::new(),
                version: 1,
            })
        })?;
        Ok(rows.next().transpose()?)
    }


    /// 规范化 extractor 源路径（相对项目：`extractor/foo.txt`）。
    pub fn normalize_craft_source_path(project_root: &str, file_path: &str) -> String {
        let root = std::path::Path::new(project_root);
        let path = std::path::Path::new(file_path);
        if let Ok(rel) = path.strip_prefix(root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
        // 已是相对或仅文件名
        let s = file_path.replace('\\', "/");
        if s.contains('/') {
            s
        } else {
            format!("extractor/{s}")
        }
    }


    /// UPSERT 文风一行（同 project_id + source_path 覆盖，version++）。
    pub fn upsert_writing_style(
        &self,
        project_id: &str,
        craft: &WritingStyleCraft,
    ) -> Result<String, DbError> {
        self.upsert_craft_profile(CraftExtractKind::WritingStyle, project_id, craft)
    }


    /// UPSERT 任意种类技法档案（同 project_id + source_path 覆盖，version++）。
    pub fn upsert_craft_profile(
        &self,
        kind: CraftExtractKind,
        project_id: &str,
        craft: &CraftProfileRow,
    ) -> Result<String, DbError> {
        if kind == CraftExtractKind::Custom {
            return self.upsert_crafts_custom(
                project_id,
                &craft.title,
                &craft.source_path,
                &craft.style_path,
                if craft.one_liner.trim().is_empty() {
                    "{}"
                } else {
                    craft.one_liner.as_str()
                },
                &craft.profile_json,
                &craft.prompt_block,
            );
        }
        let source = craft.source_path.trim();
        if source.is_empty() {
            return Err(DbError::Message("source_path 不能为空".into()));
        }
        let title = if craft.title.trim().is_empty() {
            source.to_string()
        } else {
            craft.title.clone()
        };
        let table = kind.table();
        let existing = self.find_craft_by_source(kind, project_id, source)?;
        if let Some(row) = existing {
            self.conn.execute(
                &format!(
                    "UPDATE {table}
                     SET title=?1, one_liner=?2, style_path=?3, prompt_block=?4, profile_json=?5,
                         sample=?6, sample_anchor=?7, version=?8, updated_at=datetime('now')
                     WHERE id=?9"
                ),
                rusqlite::params![
                    title,
                    craft.one_liner,
                    craft.style_path,
                    craft.prompt_block,
                    craft.profile_json,
                    craft.sample,
                    craft.sample_anchor,
                    row.version + 1,
                    row.id
                ],
            )?;
            Ok(row.id)
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                &format!(
                    "INSERT INTO {table}
                      (id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json,
                       sample, sample_anchor, version)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1)"
                ),
                rusqlite::params![
                    id,
                    project_id,
                    title,
                    source,
                    craft.one_liner,
                    craft.style_path,
                    craft.prompt_block,
                    craft.profile_json,
                    craft.sample,
                    craft.sample_anchor,
                ],
            )?;
            Ok(id)
        }
    }


    /// 子串匹配 type / title / prompt / source；含 crafts_custom（type=custom）。
    pub fn lookup_crafts(
        &self,
        project_id: &str,
        query: &str,
    ) -> Result<Vec<CraftSnippet>, DbError> {
        let q = query.trim().to_lowercase();
        let mut all = self.list_crafts(project_id)?;
        // 自定义技法按需进入检索（不被动注入 system）
        for v in self.list_crafts_custom(project_id, 50)? {
            all.push(CraftRow {
                id: v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                project_id: project_id.to_string(),
                craft_type: "custom".into(),
                title: v
                    .get("title")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                source_path: v
                    .get("source_path")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                one_liner: v
                    .get("brief")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                style_path: String::new(),
                prompt_block: v
                    .get("prompt_block")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                profile_json: v
                    .get("profile_json")
                    .and_then(|x| x.as_str())
                    .unwrap_or("{}")
                    .to_string(),
                sample: String::new(),
                sample_anchor: String::new(),
                version: 1,
            });
        }
        Ok(all
            .into_iter()
            .filter(|r| {
                if q.is_empty() {
                    return true;
                }
                // type=custom / custom 关键词
                let type_hit = r.craft_type.to_lowercase().contains(&q)
                    || (q == "custom" || q == "自定义" || q == "adhoc") && r.craft_type == "custom";
                type_hit
                    || r.title.to_lowercase().contains(&q)
                    || r.source_path.to_lowercase().contains(&q)
                    || r.prompt_block.to_lowercase().contains(&q)
                    || r.one_liner.to_lowercase().contains(&q)
            })
            .map(|r| CraftSnippet {
                craft_id: r.id,
                craft_type: r.craft_type,
                title: r.title,
                content: if r.prompt_block.is_empty() {
                    r.one_liner
                } else {
                    r.prompt_block
                },
                version: r.version,
                source_path: r.source_path,
            })
            .collect())
    }


    /// 确认入库：按 kind 写入对应表（同 source_path 覆盖）。
    pub fn commit_craft_updates(
        &self,
        project_id: &str,
        craft: &WritingStyleCraft,
    ) -> Result<usize, DbError> {
        self.commit_craft_kind(CraftExtractKind::WritingStyle, project_id, craft)
    }


    pub fn commit_craft_kind(
        &self,
        kind: CraftExtractKind,
        project_id: &str,
        craft: &CraftProfileRow,
    ) -> Result<usize, DbError> {
        if !kind.writes_project_craft() {
            return Err(DbError::Message(
                "段落效果技法写入全局库，请用 GlobalCraftsRepo::commit_pending".into(),
            ));
        }
        if craft.prompt_block.trim().is_empty() && craft.profile_json.trim().is_empty() {
            return Ok(0);
        }
        if kind == CraftExtractKind::Custom {
            // style_path 槽位借放 brief；one_liner 可空
            self.upsert_crafts_custom(
                project_id,
                &craft.title,
                &craft.source_path,
                &craft.style_path,
                if craft.one_liner.trim().is_empty() {
                    "{}"
                } else {
                    craft.one_liner.as_str()
                },
                &craft.profile_json,
                &craft.prompt_block,
            )?;
            return Ok(1);
        }
        self.upsert_craft_profile(kind, project_id, craft)?;
        Ok(1)
    }


    /// 自定义技法笔记 UPSERT（UNIQUE project_id+source_path+title）。
    pub fn upsert_crafts_custom(
        &self,
        project_id: &str,
        title: &str,
        source_path: &str,
        brief: &str,
        scope_json: &str,
        profile_json: &str,
        prompt_block: &str,
    ) -> Result<String, DbError> {
        self.upsert_custom_note_table(
            "crafts_custom",
            project_id,
            title,
            source_path,
            brief,
            scope_json,
            profile_json,
            prompt_block,
        )
    }


    /// 自定义逆向笔记 UPSERT。
    pub fn upsert_reverse_custom(
        &self,
        project_id: &str,
        title: &str,
        source_path: &str,
        brief: &str,
        scope_json: &str,
        profile_json: &str,
        prompt_block: &str,
    ) -> Result<String, DbError> {
        self.upsert_custom_note_table(
            "reverse_custom",
            project_id,
            title,
            source_path,
            brief,
            scope_json,
            profile_json,
            prompt_block,
        )
    }


    pub(crate) fn upsert_custom_note_table(
        &self,
        table: &str,
        project_id: &str,
        title: &str,
        source_path: &str,
        brief: &str,
        scope_json: &str,
        profile_json: &str,
        prompt_block: &str,
    ) -> Result<String, DbError> {
        let title = if title.trim().is_empty() {
            if brief.trim().is_empty() {
                source_path.to_string()
            } else {
                brief.chars().take(40).collect()
            }
        } else {
            title.trim().to_string()
        };
        let source = source_path.trim();
        if source.is_empty() {
            return Err(DbError::Message("source_path 不能为空".into()));
        }
        let existing: Option<String> = self
            .conn
            .query_row(
                &format!(
                    "SELECT id FROM {table} WHERE project_id=?1 AND source_path=?2 AND title=?3"
                ),
                rusqlite::params![project_id, source, title],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            self.conn.execute(
                &format!(
                    "UPDATE {table}
                     SET brief=?1, scope_json=?2, profile_json=?3, prompt_block=?4,
                         updated_at=datetime('now')
                     WHERE id=?5"
                ),
                rusqlite::params![brief, scope_json, profile_json, prompt_block, id],
            )?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                &format!(
                    "INSERT INTO {table}
                     (id, project_id, title, source_path, brief, scope_json, profile_json, prompt_block)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8)"
                ),
                rusqlite::params![
                    id,
                    project_id,
                    title,
                    source,
                    brief,
                    scope_json,
                    profile_json,
                    prompt_block
                ],
            )?;
            Ok(id)
        }
    }


    pub fn find_crafts_custom_by_source_title(
        &self,
        project_id: &str,
        source_path: &str,
        title: &str,
    ) -> Result<Option<(String, String)>, DbError> {
        self.conn
            .query_row(
                "SELECT id, title FROM crafts_custom
                 WHERE project_id=?1 AND source_path=?2 AND title=?3",
                rusqlite::params![project_id, source_path, title],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(Into::into)
    }


    pub fn list_crafts_custom(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, DbError> {
        self.list_custom_notes("crafts_custom", project_id, limit)
    }


    pub fn list_reverse_custom(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, DbError> {
        self.list_custom_notes("reverse_custom", project_id, limit)
    }


    pub(crate) fn list_custom_notes(
        &self,
        table: &str,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, title, source_path, brief, scope_json, profile_json, prompt_block, updated_at
             FROM {table} WHERE project_id=?1
             ORDER BY updated_at DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(rusqlite::params![project_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "title": row.get::<_, String>(1)?,
                "source_path": row.get::<_, String>(2)?,
                "brief": row.get::<_, String>(3)?,
                "scope_json": row.get::<_, String>(4)?,
                "profile_json": row.get::<_, String>(5)?,
                "prompt_block": row.get::<_, String>(6)?,
                "updated_at": row.get::<_, String>(7)?,
            }))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

}
