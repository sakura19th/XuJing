//! commit
use super::*;
use std::sync::Mutex;

/// `/gc run all` 并行时串行化对 global_crafts.db 的写入，避免 SQLITE_BUSY。
static GLOBAL_CRAFTS_COMMIT_LOCK: Mutex<()> = Mutex::new(());

impl<'a> GlobalCraftsRepo<'a> {

    pub fn commit_pending(
        &self,
        pending: &PendingGlobalEffectsUpdate,
    ) -> Result<GlobalCommitStats, DbError> {
        let _guard = GLOBAL_CRAFTS_COMMIT_LOCK
            .lock()
            .map_err(|e| DbError::Message(format!("全局技法写锁失败：{e}")))?;
        self.commit_pending_unlocked(pending)
    }

    fn commit_pending_unlocked(
        &self,
        pending: &PendingGlobalEffectsUpdate,
    ) -> Result<GlobalCommitStats, DbError> {
        let path_key = normalize_source_key(&pending.source_path);
        let source_id = self.upsert_source(
            &path_key,
            &pending.source_title,
            &pending.source_path,
        )?;
        let run_id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO gc_runs (id, source_id, source_path, chapters, status, checkpoint_path, summary_json)
             VALUES (?1, ?2, ?3, ?4, 'committed', ?5, ?6)",
            params![
                run_id,
                source_id,
                pending.source_path,
                pending
                    .paragraphs
                    .iter()
                    .map(|p| p.chapter_no)
                    .max()
                    .unwrap_or(0),
                pending.run_checkpoint_path,
                serde_json::json!({
                    "effects": pending.effects.len(),
                    "paragraphs": pending.paragraphs.len(),
                })
                .to_string(),
            ],
        )?;

        for p in &pending.paragraphs {
            let id = Uuid::new_v4().to_string();
            let factors = serde_json::to_string(&p.factors).unwrap_or_else(|_| "[]".into());
            let analysis = if p.analysis.is_null() {
                "{}".into()
            } else {
                p.analysis.to_string()
            };
            self.conn.execute(
                "INSERT INTO gc_paragraphs
                 (id, run_id, source_id, chapter_no, seq, text_anon, factors_json, purpose, effect,
                  technique, usage_tip, analysis_json)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![
                    id,
                    run_id,
                    source_id,
                    p.chapter_no,
                    p.seq,
                    p.text_anon,
                    factors,
                    p.purpose,
                    p.effect,
                    p.technique,
                    p.usage_tip,
                    analysis,
                ],
            )?;
        }

        let mut stats = GlobalCommitStats::default();
        for eff in &pending.effects {
            let name = eff.name.trim();
            if name.is_empty() {
                continue;
            }
            let domain = if eff.domain.trim().is_empty() {
                DOMAIN_PARAGRAPH_EFFECT
            } else {
                eff.domain.trim()
            };
            let slug = if eff.slug.trim().is_empty() {
                normalize_effect_slug(name)
            } else {
                normalize_effect_slug(&eff.slug)
            };
            // character_case / shuangdian / foreshadowing / plot_loop 类型共享卡：同一 (domain, slug)
            // 再次提交时，把库内既有卡的 profile_json.notes 与本次 notes 做按行去重并集（上游在
            // notes 里写入稳定的 `来源：《书名》` 行），跨书提交只累积来源、不整卡覆盖；其它
            // domain 保持原覆盖语义。
            let mut profile_json = eff.profile_json.trim().to_string();
            if domain == DOMAIN_CHARACTER_CASE
                || domain == DOMAIN_SHUANGDIAN
                || domain == DOMAIN_FORESHADOWING
                || domain == DOMAIN_PLOT_LOOP
            {
                if let Some(existing_profile) = self.get_effect_profile_by_slug(domain, &slug)? {
                    profile_json = merge_cc_notes(&existing_profile, &profile_json);
                }
            }
            let effect_id = self.upsert_effect(
                domain,
                &slug,
                name,
                &eff.when_to_use,
                &eff.prompt_block,
                &profile_json,
            )?;
            stats.effects_upserted += 1;
            if domain == DOMAIN_WORLDVIEW || domain == DOMAIN_WRITING_STYLE {
                // 一书一卡一摘要：整卡替换 variants，避免多 delta / 重跑残留多条骨架摘要
                self.conn.execute(
                    "DELETE FROM gc_variants WHERE effect_id = ?1",
                    params![effect_id],
                )?;
                for (i, v) in eff.variants.iter().enumerate() {
                    self.insert_variant(&effect_id, v, i as i64)?;
                    stats.variants_inserted += 1;
                }
                continue;
            }
            let existing = self.list_variants(&effect_id)?;
            let mut sort = existing
                .iter()
                .map(|v| v.sort_order)
                .max()
                .unwrap_or(-1);
            for v in &eff.variants {
                if let Some(hit) = find_matching_variant(&existing, v) {
                    self.update_variant_from_input(&hit.id, v)?;
                    stats.variants_updated += 1;
                } else {
                    sort += 1;
                    self.insert_variant(&effect_id, v, sort)?;
                    stats.variants_inserted += 1;
                }
            }
        }
        Ok(stats)
    }
}
