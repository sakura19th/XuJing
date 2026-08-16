//! query
use super::*;

/// 转义用户输入中的 SQL LIKE 通配符（`%`、`_`、`\`），防止用户搜索内容被误认为通配符。
fn escape_like(input: &str) -> String {
    input.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

/// 按 label 精确匹配（trim）过滤 variants；None/空列表=不过滤。
fn filter_variants_by_labels(full: &mut GcEffectWithVariants, labels: Option<&[String]>) {
    let Some(labels) = labels else {
        return;
    };
    let wanted: Vec<String> = labels
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return;
    }
    full.variants
        .retain(|v| wanted.iter().any(|w| w == v.label.trim()));
}

impl<'a> GlobalCraftsRepo<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn effects_catalog_summary(&self, domain: &str, limit: usize) -> Result<String, DbError> {
        let lim = limit.clamp(1, GLOBAL_CATALOG_FULL_LIMIT) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT name, slug, when_to_use FROM gc_effects
             WHERE domain = ?1
             ORDER BY updated_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![domain, lim], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut lines = Vec::new();
        for row in rows {
            let (name, slug, when) = row?;
            let w = if when.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", when.trim().chars().take(40).collect::<String>())
            };
            lines.push(format!("- {name} ({slug}){w}"));
        }
        if lines.is_empty() {
            Ok("（全局效果库为空）".into())
        } else {
            Ok(lines.join("\n"))
        }
    }

    pub fn list_effects(
        &self,
        domain: Option<&str>,
        q: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<GcEffectRow>, DbError> {
        let lim = limit.clamp(1, 500) as i64;
        let off = offset as i64;
        let domain = domain.unwrap_or(DOMAIN_PARAGRAPH_EFFECT);
        let q = q.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        if let Some(ref query) = q {
            let like = format!("%{}%", escape_like(query));
            let mut stmt = self.conn.prepare(
                "SELECT id, domain, slug, name, when_to_use, prompt_block, profile_json, version
                 FROM gc_effects
                 WHERE domain = ?1
                   AND (lower(name) LIKE ?2 ESCAPE '\\' OR lower(slug) LIKE ?2 ESCAPE '\\'
                        OR lower(when_to_use) LIKE ?2 ESCAPE '\\' OR lower(prompt_block) LIKE ?2 ESCAPE '\\')
                 ORDER BY updated_at DESC LIMIT ?3 OFFSET ?4",
            )?;
            let rows = stmt.query_map(params![domain, like, lim, off], map_effect_row)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(DbError::from)
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, domain, slug, name, when_to_use, prompt_block, profile_json, version
                 FROM gc_effects WHERE domain = ?1
                 ORDER BY updated_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![domain, lim, off], map_effect_row)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(DbError::from)
        }
    }

    pub fn count_effects(&self, domain: Option<&str>, q: Option<&str>) -> Result<i64, DbError> {
        let domain = domain.unwrap_or(DOMAIN_PARAGRAPH_EFFECT);
        let q = q.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        if let Some(ref query) = q {
            let like = format!("%{}%", escape_like(query));
            self.conn
                .query_row(
                    "SELECT COUNT(*) FROM gc_effects
                     WHERE domain = ?1
                       AND (lower(name) LIKE ?2 ESCAPE '\\' OR lower(slug) LIKE ?2 ESCAPE '\\'
                            OR lower(when_to_use) LIKE ?2 ESCAPE '\\' OR lower(prompt_block) LIKE ?2 ESCAPE '\\')",
                    params![domain, like],
                    |r| r.get(0),
                )
                .map_err(DbError::from)
        } else {
            self.conn
                .query_row(
                    "SELECT COUNT(*) FROM gc_effects WHERE domain = ?1",
                    params![domain],
                    |r| r.get(0),
                )
                .map_err(DbError::from)
        }
    }

    pub fn get_effect(&self, id: &str) -> Result<Option<GcEffectWithVariants>, DbError> {
        let effect = self
            .conn
            .query_row(
                "SELECT id, domain, slug, name, when_to_use, prompt_block, profile_json, version
                 FROM gc_effects WHERE id = ?1",
                params![id],
                map_effect_row,
            )
            .optional()?;
        let Some(effect) = effect else {
            return Ok(None);
        };
        let variants = self.list_variants(&effect.id)?;
        Ok(Some(GcEffectWithVariants { effect, variants }))
    }

    pub fn list_variants(&self, effect_id: &str) -> Result<Vec<GcVariantRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, effect_id, label, factors_json, structure, example_anon, fit, avoid,
                    source_refs, sort_order
             FROM gc_variants WHERE effect_id = ?1 ORDER BY sort_order, created_at",
        )?;
        let rows = stmt.query_map(params![effect_id], map_variant_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(DbError::from)
    }

    /// 轻量目录（供 `global_crafts_list`）。批量查 variant 计数避免 N+1。
    /// `tone` 为 comedy/drama 时按基调匹配度排序（match→weak→mismatch），mismatch 沉底。
    pub fn list_effects_catalog(
        &self,
        domain: &str,
        q: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<GcEffectListItem>, DbError> {
        self.list_effects_catalog_toned(domain, q, limit, offset, None)
    }

    /// 同 [`list_effects_catalog`]，可注入本书基调（comedy/drama）做 tone_fit 排序。
    pub fn list_effects_catalog_toned(
        &self,
        domain: &str,
        q: Option<&str>,
        limit: usize,
        offset: usize,
        tone: Option<&str>,
    ) -> Result<Vec<GcEffectListItem>, DbError> {
        let tone_n = crate::normalize_craft_tone(tone);
        // 有基调时多取一批再排序切片，避免「最近更新的压抑卡」永远占满前 N 条。
        let fetch_lim = if tone_n.is_some() {
            (limit.saturating_add(offset))
                .max(200)
                .min(500)
        } else {
            limit.saturating_add(offset).max(limit)
        };
        let rows = self.list_effects(Some(domain), q, fetch_lim, 0)?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        // 单查询批量取 variant 计数
        let ids: Vec<&str> = rows.iter().map(|e| e.id.as_str()).collect();
        let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT effect_id, COUNT(*) FROM gc_variants WHERE effect_id IN ({placeholders}) GROUP BY effect_id"
        );
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut stmt = self.conn.prepare(&sql)?;
        let params: Vec<&dyn rusqlite::ToSql> = ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let rows_iter = stmt.query_map(params.as_slice(), |r| {
            let id: String = r.get(0)?;
            let n: i64 = r.get(1)?;
            Ok((id, n.max(0) as usize))
        })?;
        for row in rows_iter {
            let (id, n) = row?;
            counts.insert(id, n);
        }
        let mut out = Vec::with_capacity(rows.len());
        for e in rows {
            let variant_count = counts.get(&e.id).copied().unwrap_or(0);
            let fit = crate::score_craft_tone_fit(tone_n, &e.name, &e.when_to_use);
            out.push(GcEffectListItem {
                id: e.id,
                domain: e.domain,
                slug: e.slug,
                name: e.name,
                when_to_use: e.when_to_use,
                variant_count,
                tone_fit: fit.as_str().to_string(),
            });
        }
        if tone_n.is_some() {
            out.sort_by(|a, b| {
                let fa = crate::CraftToneFit::from_str_loose(&a.tone_fit)
                    .unwrap_or(crate::CraftToneFit::Weak);
                let fb = crate::CraftToneFit::from_str_loose(&b.tone_fit)
                    .unwrap_or(crate::CraftToneFit::Weak);
                fa.cmp(&fb)
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.slug.cmp(&b.slug))
            });
        }
        let end = offset.saturating_add(limit).min(out.len());
        let start = offset.min(out.len());
        Ok(out[start..end].to_vec())
    }

    /// 按 id 批量取完整卡（同 domain；保持请求顺序，跳过缺失）。
    /// `variant_labels` 为 Some 时只返回 label 命中的 variants（精确匹配，trim）；None/空=全部。
    pub fn get_effects_by_ids(
        &self,
        domain: &str,
        ids: &[String],
    ) -> Result<Vec<GcEffectWithVariants>, DbError> {
        self.get_effects_by_ids_filtered(domain, ids, None)
    }

    /// 同 [`get_effects_by_ids`]，可按 variant label 局部过滤。
    pub fn get_effects_by_ids_filtered(
        &self,
        domain: &str,
        ids: &[String],
        variant_labels: Option<&[String]>,
    ) -> Result<Vec<GcEffectWithVariants>, DbError> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            let id = id.trim();
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            if let Some(mut full) = self.get_effect(id)? {
                if full.effect.domain == domain {
                    filter_variants_by_labels(&mut full, variant_labels);
                    out.push(full);
                }
            }
        }
        Ok(out)
    }

    /// 按 name 批量取完整卡（同 domain；trim 后大小写不敏感；保持请求顺序）。
    pub fn get_effects_by_names(
        &self,
        domain: &str,
        names: &[String],
    ) -> Result<Vec<GcEffectWithVariants>, DbError> {
        self.get_effects_by_names_filtered(domain, names, None)
    }

    /// 同 [`get_effects_by_names`]，可按 variant label 局部过滤。
    pub fn get_effects_by_names_filtered(
        &self,
        domain: &str,
        names: &[String],
        variant_labels: Option<&[String]>,
    ) -> Result<Vec<GcEffectWithVariants>, DbError> {
        let mut out = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        for name in names {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let effect = self
                .conn
                .query_row(
                    "SELECT id, domain, slug, name, when_to_use, prompt_block, profile_json, version
                     FROM gc_effects
                     WHERE domain = ?1 AND lower(name) = lower(?2)
                     LIMIT 1",
                    params![domain, name],
                    map_effect_row,
                )
                .optional()?;
            let Some(effect) = effect else {
                continue;
            };
            if !seen_ids.insert(effect.id.clone()) {
                continue;
            }
            let variants = self.list_variants(&effect.id)?;
            let mut full = GcEffectWithVariants { effect, variants };
            filter_variants_by_labels(&mut full, variant_labels);
            out.push(full);
        }
        Ok(out)
    }

    pub fn upsert_source(&self, path_key: &str, title: &str, source_path: &str) -> Result<String, DbError> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM gc_sources WHERE path_key = ?1",
                params![path_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            self.conn.execute(
                "UPDATE gc_sources SET title = ?2, source_path = ?3, updated_at = datetime('now')
                 WHERE id = ?1",
                params![id, title, source_path],
            )?;
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO gc_sources (id, path_key, title, source_path)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, path_key, title, source_path],
        )?;
        Ok(id)
    }
}
