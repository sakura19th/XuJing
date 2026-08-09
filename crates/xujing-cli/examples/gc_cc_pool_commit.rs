//! 一次性工具：从 `character_case_pool.json` 确定性构造人物案例卡并写入全局技法库。
//! 用于 LLM 全书合并失败后的空壳卡修复（不重跑分析）。
//!
//! 用法：
//! ```text
//! cargo run -p xujing-cli --example gc_cc_pool_commit -- \
//!   <character_case_pool.json> [source_path] [title] [run_dir] [--purge]
//! ```
//! `--purge`：提交前按 slug 删除库内既有卡（用于覆盖旧空壳卡，避免 notes 按行并集残留）。

use std::path::{Path, PathBuf};
use xujing_craft::character_case_effect_from_pool;
use xujing_db::{
    normalize_effect_slug, normalize_source_key, open_global_crafts_db, GlobalCraftsRepo,
    PendingGlobalEffectsUpdate, DOMAIN_CHARACTER_CASE,
};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut purge = false;
    let mut positional: Vec<String> = Vec::new();
    for a in args.iter().skip(1) {
        if a == "--purge" {
            purge = true;
        } else {
            positional.push(a.clone());
        }
    }
    if positional.is_empty() {
        eprintln!(
            "usage: gc_cc_pool_commit <character_case_pool.json> [source_path] [title] [run_dir] [--purge]"
        );
        std::process::exit(2);
    }
    let pool_path = PathBuf::from(&positional[0]);
    let pool_text = std::fs::read_to_string(&pool_path)
        .map_err(|e| anyhow::anyhow!("读 pool 失败 {}: {e}", pool_path.display()))?;
    let pool: serde_json::Value = serde_json::from_str(&pool_text)
        .map_err(|e| anyhow::anyhow!("解析 pool JSON 失败: {e}"))?;
    let char_count = pool
        .get("characters")
        .and_then(|c| c.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if char_count == 0 {
        anyhow::bail!("pool 须含非空 characters 数组（当前 {} 个角色）", char_count);
    }

    let source_raw = positional
        .get(1)
        .cloned()
        .unwrap_or_else(|| guess_source_path(&pool_path));
    let source_path = normalize_extract_source(&source_raw);
    let source_title = positional.get(2).cloned().unwrap_or_else(|| {
        Path::new(&source_raw)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("novel")
            .to_string()
    });
    let run_dir = positional.get(3).cloned().unwrap_or_else(|| {
        pool_path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    });

    let forced_slug = normalize_effect_slug(&normalize_source_key(&source_path));
    let mut effect = character_case_effect_from_pool(&source_title, &forced_slug, &pool);
    effect.domain = DOMAIN_CHARACTER_CASE.into();
    effect.slug = forced_slug.clone();

    eprintln!("title={}", effect.name);
    eprintln!("slug={}", effect.slug);
    eprintln!("characters={}", char_count);
    eprintln!("profile_bytes={}", effect.profile_json.len());
    eprintln!("purge={purge}");

    let conn = open_global_crafts_db()?;
    let repo = GlobalCraftsRepo::new(&conn);

    if purge {
        let hits = repo.list_effects(Some(DOMAIN_CHARACTER_CASE), Some(&forced_slug), 500, 0)?;
        let stale: Vec<String> = hits
            .iter()
            .filter(|e| e.slug == forced_slug)
            .map(|e| e.id.clone())
            .collect();
        for id in &stale {
            repo.delete_effect(id)?;
            eprintln!("purged effect_id={id}");
        }
    }

    let pending = PendingGlobalEffectsUpdate {
        source_path: source_path.clone(),
        source_title,
        effects: vec![effect],
        paragraphs: vec![],
        run_checkpoint_path: run_dir,
        committed: false,
    };
    let stats = repo.commit_pending(&pending)?;
    eprintln!(
        "committed effects_upserted={} variants_inserted={} variants_updated={}",
        stats.effects_upserted, stats.variants_inserted, stats.variants_updated
    );

    let hits = repo.list_effects(Some(DOMAIN_CHARACTER_CASE), Some(&forced_slug), 20, 0)?;
    let hit = hits
        .into_iter()
        .find(|e| e.slug == forced_slug)
        .ok_or_else(|| anyhow::anyhow!("校验失败：写入后按 slug 查不到卡"))?;
    eprintln!(
        "verify name={} profile_len={}",
        hit.name,
        hit.profile_json.len()
    );
    if hit.profile_json.len() < 200 {
        anyhow::bail!(
            "校验失败：profile 仍过短（{} 字节），疑似仍是空壳",
            hit.profile_json.len()
        );
    }
    if hit.profile_json.contains("模型合并失败，保留原始 delta") {
        anyhow::bail!("校验失败：仍含旧空壳 notes");
    }
    if !hit.profile_json.contains("全书 LLM 合并失败") {
        anyhow::bail!("校验失败：应含降级标记 notes（全书 LLM 合并失败）");
    }
    println!("OK");
    Ok(())
}

/// 与 xujing-craft `chapter_outline::normalize_extract_source` 同语义（example 内联，避免扩 pub）。
fn normalize_extract_source(path: &str) -> String {
    let p = path.replace('\\', "/");
    if let Some(idx) = p.rfind("extractor/") {
        return p[idx..].to_string();
    }
    p.rsplit('/').next().unwrap_or(&p).to_string()
}

fn guess_source_path(pool_path: &Path) -> String {
    if let Some(dir) = pool_path.parent() {
        for name in ["run_meta.json", "checkpoint.json"] {
            let p = dir.join(name);
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(sp) = v.get("source_path").and_then(|x| x.as_str()) {
                        return sp.to_string();
                    }
                }
            }
        }
    }
    "extractor/unknown.txt".into()
}
