//! crud
use super::*;

impl<'a> GlobalCraftsRepo<'a> {

    /// 查库内同 (domain, slug) 效果卡的 profile_json；不存在或字段为空串时返回 None。
    pub(super) fn get_effect_profile_by_slug(
        &self,
        domain: &str,
        slug: &str,
    ) -> Result<Option<String>, DbError> {
        let profile: Option<String> = self
            .conn
            .query_row(
                "SELECT profile_json FROM gc_effects WHERE domain = ?1 AND slug = ?2",
                params![domain, slug],
                |r| r.get(0),
            )
            .optional()?;
        Ok(profile.filter(|p| !p.trim().is_empty()))
    }

    pub fn insert_effect(
        &self,
        name: &str,
        slug: Option<&str>,
        when_to_use: &str,
        prompt_block: &str,
        domain: Option<&str>,
    ) -> Result<String, DbError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DbError::Message("效果卡名称不能为空".into()));
        }
        let domain = domain
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DOMAIN_PARAGRAPH_EFFECT);
        let slug = match slug.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => normalize_effect_slug(s),
            None => normalize_effect_slug(name),
        };
        // 冲突则换唯一 slug
        let mut final_slug = slug.clone();
        let mut n = 2u32;
        while self
            .conn
            .query_row(
                "SELECT 1 FROM gc_effects WHERE domain = ?1 AND slug = ?2",
                params![domain, final_slug],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            final_slug = format!("{slug}-{n}");
            n += 1;
            if n > 100 {
                return Err(DbError::Message("无法生成唯一 slug".into()));
            }
        }
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO gc_effects (id, domain, slug, name, when_to_use, prompt_block)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, domain, final_slug, name, when_to_use, prompt_block],
        )?;
        Ok(id)
    }

    pub fn update_effect(&self, id: &str, patch: &GcEffectPatch) -> Result<(), DbError> {
        let existing = self
            .get_effect(id)?
            .ok_or_else(|| DbError::Message("效果卡不存在".into()))?;
        let name = patch
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(existing.effect.name.as_str());
        let when_to_use = patch
            .when_to_use
            .as_deref()
            .unwrap_or(existing.effect.when_to_use.as_str());
        let prompt_block = patch
            .prompt_block
            .as_deref()
            .unwrap_or(existing.effect.prompt_block.as_str());
        let domain = patch
            .domain
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(existing.effect.domain.as_str());
        let slug = if let Some(s) = patch.slug.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            normalize_effect_slug(s)
        } else if patch.name.is_some() && patch.slug.is_none() {
            // 改名但不改 slug：保留原 slug
            existing.effect.slug.clone()
        } else {
            existing.effect.slug.clone()
        };
        let n = self.conn.execute(
            "UPDATE gc_effects SET domain = ?2, slug = ?3, name = ?4, when_to_use = ?5,
              prompt_block = ?6, version = version + 1, updated_at = datetime('now')
             WHERE id = ?1",
            params![id, domain, slug, name, when_to_use, prompt_block],
        )?;
        if n == 0 {
            return Err(DbError::Message("效果卡不存在".into()));
        }
        Ok(())
    }

    pub fn delete_effect(&self, id: &str) -> Result<(), DbError> {
        let n = self
            .conn
            .execute("DELETE FROM gc_effects WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(DbError::Message("效果卡不存在".into()));
        }
        Ok(())
    }
}
