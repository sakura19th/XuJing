//! 一次性工具：从 `worldview_pool.json` 确定性构造一书一卡并写入全局技法库。
//! 用于 LLM 全书合并失败后的空壳修复（不重跑分析）。
//!
//! 用法：
//! ```text
//! cargo run -p xujing-cli --example gc_wv_pool_commit -- \
//!   <worldview_pool.json> [source_path] [title] [run_dir]
//! ```

use std::path::{Path, PathBuf};
use xujing_craft::worldview_effect_from_pool;
use xujing_db::{
    normalize_effect_slug, normalize_source_key, open_global_crafts_db, GlobalCraftsRepo,
    PendingGlobalEffectsUpdate, DOMAIN_WORLDVIEW,
};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: gc_wv_pool_commit <worldview_pool.json> [source_path] [title] [run_dir]"
        );
        std::process::exit(2);
    }
    let pool_path = PathBuf::from(&args[1]);
    let pool_text = std::fs::read_to_string(&pool_path)
        .map_err(|e| anyhow::anyhow!("读 pool 失败 {}: {e}", pool_path.display()))?;
    let pool: serde_json::Value = serde_json::from_str(&pool_text)
        .map_err(|e| anyhow::anyhow!("解析 pool JSON 失败: {e}"))?;
    if !pool.is_object() || pool.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        anyhow::bail!("pool 须为非空 JSON 对象");
    }

    let source_raw = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| guess_source_path(&pool_path));
    let source_path = normalize_extract_source(&source_raw);
    let source_title = args.get(3).cloned().unwrap_or_else(|| {
        Path::new(&source_raw)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("novel")
            .to_string()
    });
    let run_dir = args.get(4).cloned().unwrap_or_else(|| {
        pool_path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    });

    let forced_slug = normalize_effect_slug(&normalize_source_key(&source_path));
    let mut effect = worldview_effect_from_pool(&source_title, &forced_slug, &pool);
    effect.domain = DOMAIN_WORLDVIEW.into();
    effect.slug = forced_slug.clone();

    eprintln!("title={}", effect.name);
    eprintln!("slug={}", effect.slug);
    eprintln!("profile_bytes={}", effect.profile_json.len());
    eprintln!(
        "variant_structure_chars={}",
        effect
            .variants
            .first()
            .map(|v| v.structure.chars().count())
            .unwrap_or(0)
    );

    let pending = PendingGlobalEffectsUpdate {
        source_path: source_path.clone(),
        source_title,
        effects: vec![effect],
        paragraphs: vec![],
        run_checkpoint_path: run_dir,
        committed: false,
    };

    let conn = open_global_crafts_db()?;
    let repo = GlobalCraftsRepo::new(&conn);
    let stats = repo.commit_pending(&pending)?;
    eprintln!(
        "committed effects_upserted={} variants_inserted={} variants_updated={}",
        stats.effects_upserted, stats.variants_inserted, stats.variants_updated
    );

    let hits = repo.list_effects(Some(DOMAIN_WORLDVIEW), Some(&forced_slug), 20, 0)?;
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
