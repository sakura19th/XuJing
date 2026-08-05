//! merge
use super::*;

impl<'a> GlobalCraftsRepo<'a> {

    /// 将 `loser_ids` 并入 `keep_id`：迁 variants（去重）、可选更新 keep 字段、删除 losers。
    pub fn merge_effects(
        &self,
        keep_id: &str,
        loser_ids: &[String],
        patch: Option<&GcMergePatch>,
    ) -> Result<GcMergeStats, DbError> {
        let keep = self
            .get_effect(keep_id)?
            .ok_or_else(|| DbError::Message("保留效果卡不存在".into()))?;
        let mut losers: Vec<String> = Vec::new();
        let mut loser_variants: Vec<(String, Vec<GcVariantRow>)> = Vec::new();
        for id in loser_ids {
            let id = id.trim();
            if id.is_empty() || id == keep_id {
                continue;
            }
            if losers.iter().any(|x| x == id) {
                continue;
            }
            let row = self
                .get_effect(id)?
                .ok_or_else(|| DbError::Message(format!("并入效果卡不存在：{id}")))?;
            if row.effect.domain != keep.effect.domain {
                return Err(DbError::Message(format!(
                    "不能跨 domain 合并：{} vs {}",
                    keep.effect.domain, row.effect.domain
                )));
            }
            let vars = self.list_variants(id)?;
            losers.push(id.to_string());
            loser_variants.push((id.to_string(), vars));
        }
        if losers.is_empty() {
            return Err(DbError::Message("没有可并入的效果卡".into()));
        }

        let mut keep_variants = self.list_variants(keep_id)?;
        let mut max_sort: i64 = keep_variants.iter().map(|v| v.sort_order).max().unwrap_or(-1);
        let mut stats = GcMergeStats::default();

        let tx = self.conn.unchecked_transaction()?;
        for (loser_id, vars) in &loser_variants {
            for v in vars {
                let input = GcVariantInput {
                    label: v.label.clone(),
                    factors: serde_json::from_str(&v.factors_json).unwrap_or_default(),
                    structure: v.structure.clone(),
                    example_anon: v.example_anon.clone(),
                    fit: v.fit.clone(),
                    avoid: v.avoid.clone(),
                    source_refs: v.source_refs.clone(),
                };
                if find_matching_variant(&keep_variants, &input).is_some() {
                    tx.execute("DELETE FROM gc_variants WHERE id = ?1", params![v.id])?;
                    stats.variants_skipped_dup += 1;
                } else {
                    max_sort += 1;
                    tx.execute(
                        "UPDATE gc_variants SET effect_id = ?2, sort_order = ?3,
                           updated_at = datetime('now') WHERE id = ?1",
                        params![v.id, keep_id, max_sort],
                    )?;
                    keep_variants.push(GcVariantRow {
                        id: v.id.clone(),
                        effect_id: keep_id.to_string(),
                        label: v.label.clone(),
                        factors_json: v.factors_json.clone(),
                        structure: v.structure.clone(),
                        example_anon: v.example_anon.clone(),
                        fit: v.fit.clone(),
                        avoid: v.avoid.clone(),
                        source_refs: v.source_refs.clone(),
                        sort_order: max_sort,
                    });
                    stats.variants_moved += 1;
                }
            }
            let n = tx.execute("DELETE FROM gc_effects WHERE id = ?1", params![loser_id])?;
            if n > 0 {
                stats.losers_deleted += 1;
            }
        }

        if let Some(p) = patch {
            let name = p
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(keep.effect.name.as_str());
            let when_to_use = p
                .when_to_use
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(keep.effect.when_to_use.as_str());
            let prompt_block = p
                .prompt_block
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(keep.effect.prompt_block.as_str());
            tx.execute(
                "UPDATE gc_effects SET name = ?2, when_to_use = ?3, prompt_block = ?4,
                  version = version + 1, updated_at = datetime('now') WHERE id = ?1",
                params![keep_id, name, when_to_use, prompt_block],
            )?;
        } else {
            tx.execute(
                "UPDATE gc_effects SET version = version + 1, updated_at = datetime('now') WHERE id = ?1",
                params![keep_id],
            )?;
        }

        tx.commit()?;
        Ok(stats)
    }

    /// 供智能合并提示词：含 id / name / slug / when / variants / prompt 摘录。
    pub fn effects_merge_catalog_lines(
        &self,
        domain: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<String>, DbError> {
        let lim = limit.clamp(1, 500) as i64;
        let off = offset as i64;
        let mut stmt = self.conn.prepare(
            "SELECT e.id, e.name, e.slug, e.when_to_use, e.prompt_block,
                    (SELECT COUNT(*) FROM gc_variants v WHERE v.effect_id = e.id)
             FROM gc_effects e
             WHERE e.domain = ?1
             ORDER BY e.name ASC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(params![domain, lim, off], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut lines = Vec::new();
        for row in rows {
            let (id, name, slug, when, prompt, vc) = row?;
            let w = when.trim();
            let p = prompt.trim();
            lines.push(format!(
                "- id={id} | {name} ({slug}) | variants={vc} | when={w} | prompt={p}"
            ));
        }
        Ok(lines)
    }

    pub fn add_variant(
        &self,
        effect_id: &str,
        v: &GcVariantInput,
    ) -> Result<String, DbError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM gc_effects WHERE id = ?1",
                params![effect_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(DbError::Message("效果卡不存在".into()));
        }
        let max_sort: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) FROM gc_variants WHERE effect_id = ?1",
                params![effect_id],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        self.insert_variant(effect_id, v, max_sort + 1)
    }

    pub fn update_variant(&self, id: &str, patch: &GcVariantPatch) -> Result<(), DbError> {
        let row = self
            .get_variant(id)?
            .ok_or_else(|| DbError::Message("variant 不存在".into()))?;
        let label = patch.label.as_deref().unwrap_or(row.label.as_str());
        let structure = patch.structure.as_deref().unwrap_or(row.structure.as_str());
        let example_anon = patch
            .example_anon
            .as_deref()
            .unwrap_or(row.example_anon.as_str());
        let fit = patch.fit.as_deref().unwrap_or(row.fit.as_str());
        let avoid = patch.avoid.as_deref().unwrap_or(row.avoid.as_str());
        let source_refs = patch
            .source_refs
            .as_deref()
            .unwrap_or(row.source_refs.as_str());
        let sort_order = patch.sort_order.unwrap_or(row.sort_order);
        let factors = if let Some(ref f) = patch.factors {
            serde_json::to_string(f).unwrap_or_else(|_| "[]".into())
        } else {
            row.factors_json.clone()
        };
        let n = self.conn.execute(
            "UPDATE gc_variants SET label = ?2, factors_json = ?3, structure = ?4,
              example_anon = ?5, fit = ?6, avoid = ?7, source_refs = ?8, sort_order = ?9,
              updated_at = datetime('now')
             WHERE id = ?1",
            params![
                id,
                label,
                factors,
                structure,
                example_anon,
                fit,
                avoid,
                source_refs,
                sort_order
            ],
        )?;
        if n == 0 {
            return Err(DbError::Message("variant 不存在".into()));
        }
        Ok(())
    }

    pub fn delete_variant(&self, id: &str) -> Result<(), DbError> {
        let n = self
            .conn
            .execute("DELETE FROM gc_variants WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(DbError::Message("variant 不存在".into()));
        }
        Ok(())
    }

    pub fn get_variant(&self, id: &str) -> Result<Option<GcVariantRow>, DbError> {
        self.conn
            .query_row(
                "SELECT id, effect_id, label, factors_json, structure, example_anon, fit, avoid,
                        source_refs, sort_order
                 FROM gc_variants WHERE id = ?1",
                params![id],
                map_variant_row,
            )
            .optional()
            .map_err(DbError::from)
    }

    pub(super) fn upsert_effect(
        &self,
        domain: &str,
        slug: &str,
        name: &str,
        when_to_use: &str,
        prompt_block: &str,
        profile_json: &str,
    ) -> Result<String, DbError> {
        let profile = if profile_json.trim().is_empty() {
            "{}"
        } else {
            profile_json.trim()
        };
        let existing: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT id, version FROM gc_effects WHERE domain = ?1 AND slug = ?2",
                params![domain, slug],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, ver)) = existing {
            self.conn.execute(
                "UPDATE gc_effects SET name = ?2, when_to_use = CASE
                    WHEN length(trim(?3)) > 0 THEN ?3 ELSE when_to_use END,
                  prompt_block = CASE
                    WHEN length(trim(?4)) > 0 THEN ?4 ELSE prompt_block END,
                  profile_json = CASE
                    WHEN length(trim(?5)) > 2 THEN ?5 ELSE profile_json END,
                  version = ?6, updated_at = datetime('now')
                 WHERE id = ?1",
                params![id, name, when_to_use, prompt_block, profile, ver + 1],
            )?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                "INSERT INTO gc_effects (id, domain, slug, name, when_to_use, prompt_block, profile_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, domain, slug, name, when_to_use, prompt_block, profile],
            )?;
            Ok(id)
        }
    }

    pub(super) fn insert_variant(
        &self,
        effect_id: &str,
        v: &GcVariantInput,
        sort_order: i64,
    ) -> Result<String, DbError> {
        let id = Uuid::new_v4().to_string();
        let factors = serde_json::to_string(&v.factors).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "INSERT INTO gc_variants
             (id, effect_id, label, factors_json, structure, example_anon, fit, avoid, source_refs, sort_order)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                id,
                effect_id,
                v.label,
                factors,
                v.structure,
                v.example_anon,
                v.fit,
                v.avoid,
                v.source_refs,
                sort_order,
            ],
        )?;
        Ok(id)
    }

    pub(super) fn update_variant_from_input(&self, id: &str, v: &GcVariantInput) -> Result<(), DbError> {
        let factors = serde_json::to_string(&v.factors).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "UPDATE gc_variants SET label = CASE WHEN length(trim(?2)) > 0 THEN ?2 ELSE label END,
              factors_json = ?3,
              structure = CASE WHEN length(trim(?4)) > 0 THEN ?4 ELSE structure END,
              example_anon = CASE WHEN length(trim(?5)) > 0 THEN ?5 ELSE example_anon END,
              fit = CASE WHEN length(trim(?6)) > 0 THEN ?6 ELSE fit END,
              avoid = CASE WHEN length(trim(?7)) > 0 THEN ?7 ELSE avoid END,
              source_refs = CASE WHEN length(trim(?8)) > 0 THEN ?8 ELSE source_refs END,
              updated_at = datetime('now')
             WHERE id = ?1",
            params![
                id,
                v.label,
                factors,
                v.structure,
                v.example_anon,
                v.fit,
                v.avoid,
                v.source_refs,
            ],
        )?;
        Ok(())
    }
}
