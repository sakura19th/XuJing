//! 本机全局技法库（`~/.xujing/global_crafts.db`）：段落效果卡跨项目共用。

use crate::DbError;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use xujing_core::global_dir;

pub const GLOBAL_CRAFTS_DB_NAME: &str = "global_crafts.db";
pub const EXPORT_FORMAT: &str = "xujing.global_crafts.v1";
pub const DOMAIN_PARAGRAPH_EFFECT: &str = "paragraph_effect";
pub const DOMAIN_CHAPTER_OUTLINE: &str = "chapter_outline";
pub const DOMAIN_WORLDVIEW: &str = "worldview";
pub const DOMAIN_CHARACTER_CASE: &str = "character_case";
pub const DOMAIN_SHUANGDIAN: &str = "shuangdian";
pub const DOMAIN_VOLUME_OUTLINE: &str = "volume_outline";
pub const DOMAIN_WRITING_STYLE: &str = "writing_style";
pub const DOMAIN_FORESHADOWING: &str = "foreshadowing";
pub const DOMAIN_PLOT_LOOP: &str = "plot_loop";

/// 提取合并阶段注入的「已有目录」全量上限；覆盖整库而非仅最近一批。
pub const GLOBAL_CATALOG_FULL_LIMIT: usize = 5000;

/// Agent/`global_crafts_*` tool 已注册的 domain；扩展新品类时须同步更新此表与 agent.md。
pub const KNOWN_GLOBAL_CRAFT_DOMAINS: &[&str] = &[
    DOMAIN_PARAGRAPH_EFFECT,
    DOMAIN_CHAPTER_OUTLINE,
    DOMAIN_WORLDVIEW,
    DOMAIN_CHARACTER_CASE,
    DOMAIN_SHUANGDIAN,
    DOMAIN_VOLUME_OUTLINE,
    DOMAIN_WRITING_STYLE,
    DOMAIN_FORESHADOWING,
    DOMAIN_PLOT_LOOP,
];

pub fn is_known_global_craft_domain(domain: &str) -> bool {
    let d = domain.trim();
    KNOWN_GLOBAL_CRAFT_DOMAINS.iter().any(|k| *k == d)
}

pub fn known_global_craft_domains_csv() -> String {
    KNOWN_GLOBAL_CRAFT_DOMAINS.join(", ")
}

pub fn global_crafts_db_path() -> PathBuf {
    global_dir().join(GLOBAL_CRAFTS_DB_NAME)
}

pub fn open_global_crafts_db() -> Result<Connection, DbError> {
    open_global_crafts_db_at(&global_crafts_db_path())
}

/// 只读打开全局技法库（不写 WAL/journal，供沙箱/无头场景下的 list/get 使用）。
/// 文件尚未建立时返回 `Ok(None)`，调用方据此降级为「空目录」而非报错。
pub fn open_global_crafts_db_readonly() -> Result<Option<Connection>, DbError> {
    let path = global_crafts_db_path();
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| DbError::Message(e.to_string()))?;
    Ok(Some(conn))
}

pub fn open_global_crafts_db_at(path: &Path) -> Result<Connection, DbError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| DbError::Message(e.to_string()))?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 10000;",
    )?;
    migrate_global_crafts(&conn)?;
    Ok(conn)
}

pub(super) fn migrate_global_crafts(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        r#"
CREATE TABLE IF NOT EXISTS gc_schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL
);
"#,
    )
    .map_err(|e| DbError::Migrate(e.to_string()))?;

    let current: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM gc_schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if current < 1 {
        conn.execute_batch(
            r#"
CREATE TABLE IF NOT EXISTS gc_sources (
    id TEXT PRIMARY KEY NOT NULL,
    path_key TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    source_path TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS gc_runs (
    id TEXT PRIMARY KEY NOT NULL,
    source_id TEXT REFERENCES gc_sources(id),
    source_path TEXT NOT NULL DEFAULT '',
    chapters INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending',
    checkpoint_path TEXT NOT NULL DEFAULT '',
    summary_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS gc_paragraphs (
    id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT,
    source_id TEXT,
    chapter_no INTEGER NOT NULL DEFAULT 0,
    seq INTEGER NOT NULL DEFAULT 0,
    text_anon TEXT NOT NULL DEFAULT '',
    factors_json TEXT NOT NULL DEFAULT '[]',
    purpose TEXT NOT NULL DEFAULT '',
    effect TEXT NOT NULL DEFAULT '',
    technique TEXT NOT NULL DEFAULT '',
    usage_tip TEXT NOT NULL DEFAULT '',
    analysis_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_gc_paragraphs_source
    ON gc_paragraphs(source_id, chapter_no, seq);

CREATE TABLE IF NOT EXISTS gc_effects (
    id TEXT PRIMARY KEY NOT NULL,
    domain TEXT NOT NULL DEFAULT 'paragraph_effect',
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    when_to_use TEXT NOT NULL DEFAULT '',
    prompt_block TEXT NOT NULL DEFAULT '',
    profile_json TEXT NOT NULL DEFAULT '{}',
    version INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(domain, slug)
);
CREATE INDEX IF NOT EXISTS idx_gc_effects_domain ON gc_effects(domain, updated_at);

CREATE TABLE IF NOT EXISTS gc_variants (
    id TEXT PRIMARY KEY NOT NULL,
    effect_id TEXT NOT NULL REFERENCES gc_effects(id) ON DELETE CASCADE,
    label TEXT NOT NULL DEFAULT '',
    factors_json TEXT NOT NULL DEFAULT '[]',
    structure TEXT NOT NULL DEFAULT '',
    example_anon TEXT NOT NULL DEFAULT '',
    fit TEXT NOT NULL DEFAULT '',
    avoid TEXT NOT NULL DEFAULT '',
    source_refs TEXT NOT NULL DEFAULT '',
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_gc_variants_effect ON gc_variants(effect_id, sort_order);
"#,
        )
        .map_err(|e| DbError::Migrate(e.to_string()))?;
        conn.execute(
            "INSERT OR IGNORE INTO gc_schema_migrations (version) VALUES (1)",
            [],
        )?;
    }
    Ok(())
}

/// 规范化效果 slug（合并键）。
pub fn normalize_effect_slug(name: &str) -> String {
    let s = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() || "，。、；：！？「」『』【】（）()[]{}/\\|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect::<String>();
    let collapsed: String = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if collapsed.is_empty() {
        format!("effect-{}", &Uuid::new_v4().to_string()[..8])
    } else {
        collapsed.chars().take(80).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcEffectRow {
    pub id: String,
    pub domain: String,
    pub slug: String,
    pub name: String,
    pub when_to_use: String,
    pub prompt_block: String,
    pub profile_json: String,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcVariantRow {
    pub id: String,
    pub effect_id: String,
    pub label: String,
    pub factors_json: String,
    pub structure: String,
    pub example_anon: String,
    pub fit: String,
    pub avoid: String,
    pub source_refs: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcEffectWithVariants {
    #[serde(flatten)]
    pub effect: GcEffectRow,
    pub variants: Vec<GcVariantRow>,
}

/// list tool 轻量目录项（不含 structure / example）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcEffectListItem {
    pub id: String,
    pub domain: String,
    pub slug: String,
    pub name: String,
    pub when_to_use: String,
    pub variant_count: usize,
    /// 相对本书基调：match / weak / mismatch；无基调时为 weak。
    #[serde(default = "default_tone_fit_weak")]
    pub tone_fit: String,
}

fn default_tone_fit_weak() -> String {
    "weak".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GcParagraphInput {
    pub chapter_no: i64,
    pub seq: i64,
    #[serde(default)]
    pub text_anon: String,
    #[serde(default)]
    pub factors: Vec<String>,
    #[serde(default)]
    pub driven: String,
    #[serde(default)]
    pub enrich_subtype: String,
    #[serde(default)]
    pub anchor: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub effect: String,
    #[serde(default)]
    pub technique: String,
    #[serde(default)]
    pub usage_tip: String,
    #[serde(default)]
    pub analysis: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GcVariantInput {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub factors: Vec<String>,
    #[serde(default)]
    pub structure: String,
    #[serde(default)]
    pub example_anon: String,
    #[serde(default)]
    pub fit: String,
    #[serde(default)]
    pub avoid: String,
    #[serde(default)]
    pub source_refs: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GcEffectInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub when_to_use: String,
    #[serde(default)]
    pub prompt_block: String,
    #[serde(default)]
    pub domain: String,
    /// 结构化扩展（如 worldview 的 tags / 设定树）；空则不改库内原值。
    #[serde(default)]
    pub profile_json: String,
    #[serde(default)]
    pub variants: Vec<GcVariantInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PendingGlobalEffectsUpdate {
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub source_title: String,
    #[serde(default)]
    pub effects: Vec<GcEffectInput>,
    #[serde(default)]
    pub paragraphs: Vec<GcParagraphInput>,
    #[serde(default)]
    pub run_checkpoint_path: String,
    #[serde(default)]
    pub committed: bool,
}

/// `commit_pending` 返回计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GlobalCommitStats {
    pub effects_upserted: usize,
    pub variants_inserted: usize,
    pub variants_updated: usize,
}


/// 合并效果卡时可选覆盖 keep 卡字段（空/None=不改）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GcMergePatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub when_to_use: Option<String>,
    #[serde(default)]
    pub prompt_block: Option<String>,
}

/// `merge_effects` 返回计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GcMergeStats {
    pub variants_moved: usize,
    pub variants_skipped_dup: usize,
    pub losers_deleted: usize,
}

/// 手动新建/更新效果卡的局部字段（None=不改）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GcEffectPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub when_to_use: Option<String>,
    #[serde(default)]
    pub prompt_block: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
}

/// 手动新建/更新 variant 的字段。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GcVariantPatch {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub factors: Option<Vec<String>>,
    #[serde(default)]
    pub structure: Option<String>,
    #[serde(default)]
    pub example_anon: Option<String>,
    #[serde(default)]
    pub fit: Option<String>,
    #[serde(default)]
    pub avoid: Option<String>,
    #[serde(default)]
    pub source_refs: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalCraftsExport {
    pub format: String,
    pub effects: Vec<GcEffectWithVariants>,
}

pub struct GlobalCraftsRepo<'a> {
    conn: &'a Connection,
}

mod query;
mod commit;
mod crud;
mod merge;
mod export;
mod tone;
pub use tone::{
    craft_tone_from_text, normalize_craft_tone, score_craft_tone_fit, CraftToneFit,
};

/// character_case 类型共享卡：把两段 profile_json 的 notes 做按行去重并集。
///
/// 以 `new_profile` 为基础，仅替换其 `notes` 字段：合并结果 = existing 的 notes 行 +
/// new 中未出现过的行（空行忽略、行序稳定）。某侧无 notes 时取另一侧；两侧都无时
/// 原样返回 `new_profile`（notes 以外的字段一律保留，来自 new）。
pub(super) fn merge_cc_notes(existing_profile: &str, new_profile: &str) -> String {
    let Ok(mut new_value) = serde_json::from_str::<Value>(new_profile) else {
        return new_profile.to_string();
    };
    let Ok(existing_value) = serde_json::from_str::<Value>(existing_profile) else {
        return new_profile.to_string();
    };
    let split_notes = |v: &Value| -> Vec<String> {
        match v.get("notes") {
            Some(Value::String(s)) => s
                .lines()
                .map(|line| line.trim())
                .filter(|line| !line.is_empty())
                .map(|line| line.to_string())
                .collect(),
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str())
                .map(|line| line.trim())
                .filter(|line| !line.is_empty())
                .map(|line| line.to_string())
                .collect(),
            _ => Vec::new(),
        }
    };
    let existing_lines = split_notes(&existing_value);
    let new_lines = split_notes(&new_value);
    if existing_lines.is_empty() && new_lines.is_empty() {
        return new_profile.to_string();
    }
    let mut merged = existing_lines;
    for line in new_lines {
        if !merged.contains(&line) {
            merged.push(line);
        }
    }
    new_value["notes"] = Value::String(merged.join("\n"));
    new_value.to_string()
}

pub(super) fn find_matching_variant<'a>(
    existing: &'a [GcVariantRow],
    v: &GcVariantInput,
) -> Option<&'a GcVariantRow> {
    let label = v.label.trim();
    let structure = v.structure.trim();
    let example = v.example_anon.trim();
    existing
        .iter()
        .find(|e| {
            (!structure.is_empty() && e.label == label && e.structure == structure)
                || (!example.is_empty() && e.example_anon.trim() == example)
        })
}

pub(super) fn map_effect_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GcEffectRow> {
    Ok(GcEffectRow {
        id: r.get(0)?,
        domain: r.get(1)?,
        slug: r.get(2)?,
        name: r.get(3)?,
        when_to_use: r.get(4)?,
        prompt_block: r.get(5)?,
        profile_json: r.get(6)?,
        version: r.get(7)?,
    })
}

pub(super) fn map_variant_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GcVariantRow> {
    Ok(GcVariantRow {
        id: r.get(0)?,
        effect_id: r.get(1)?,
        label: r.get(2)?,
        factors_json: r.get(3)?,
        structure: r.get(4)?,
        example_anon: r.get(5)?,
        fit: r.get(6)?,
        avoid: r.get(7)?,
        source_refs: r.get(8)?,
        sort_order: r.get(9)?,
    })
}

pub fn normalize_source_key(path: &str) -> String {
    let p = path.replace('\\', "/");
    let name = p.rsplit('/').next().unwrap_or(&p);
    name.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn migrate_and_upsert_effects() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("g.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let pending = PendingGlobalEffectsUpdate {
            source_path: "extractor/demo.txt".into(),
            source_title: "demo".into(),
            effects: vec![GcEffectInput {
                name: "零叙述开篇".into(),
                slug: String::new(),
                when_to_use: "章首把读者丢进对话".into(),
                prompt_block: "前几句全对话".into(),
                domain: DOMAIN_PARAGRAPH_EFFECT.into(),
                profile_json: String::new(),
                variants: vec![GcVariantInput {
                    label: "五句对话后切反应".into(),
                    factors: vec!["话".into(), "反".into()],
                    structure: "[话]x5 → [反]".into(),
                    example_anon: "甲：……".into(),
                    fit: "悬疑开场".into(),
                    avoid: "信息倾泻开场".into(),
                    source_refs: "ch1".into(),
                }],
            }],
            paragraphs: vec![GcParagraphInput {
                chapter_no: 1,
                seq: 1,
                text_anon: "甲说了什么。".into(),
                factors: vec!["话".into()],
                purpose: "开场".into(),
                effect: "代入".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let stats = repo.commit_pending(&pending).unwrap();
        assert_eq!(stats.effects_upserted, 1);
        assert_eq!(stats.variants_inserted, 1);
        assert_eq!(stats.variants_updated, 0);
        let cat = repo
            .effects_catalog_summary(DOMAIN_PARAGRAPH_EFFECT, 10)
            .unwrap();
        assert!(cat.contains("零叙述开篇"));
        let listed = repo
            .list_effects_catalog(DOMAIN_PARAGRAPH_EFFECT, Some("开篇"), 10, 0)
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].variant_count, 1);
        let hit = repo
            .get_effects_by_names(DOMAIN_PARAGRAPH_EFFECT, &["零叙述开篇".into()])
            .unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].variants.len(), 1);

        // 再次 commit 同 slug：效果更新，同 variant 原地更新（不追加）
        let mut pending2 = pending.clone();
        pending2.effects[0].variants[0].fit = "悬疑/都市开场".into();
        let stats2 = repo.commit_pending(&pending2).unwrap();
        assert_eq!(stats2.effects_upserted, 1);
        assert_eq!(stats2.variants_inserted, 0);
        assert_eq!(stats2.variants_updated, 1);
        let again = repo
            .get_effect(&hit[0].effect.id)
            .unwrap()
            .unwrap();
        assert_eq!(again.variants.len(), 1);
        assert!(again.variants[0].fit.contains("都市"));
        assert!(again.effect.version >= 2);
    }

    #[test]
    fn crud_effect_and_variant() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("g.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let eid = repo
            .insert_effect("测试效果", None, "何时", "怎么写", None)
            .unwrap();
        repo.update_effect(
            &eid,
            &GcEffectPatch {
                when_to_use: Some("新时机".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let vid = repo
            .add_variant(
                &eid,
                &GcVariantInput {
                    label: "组合A".into(),
                    structure: "[话]".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        repo.update_variant(
            &vid,
            &GcVariantPatch {
                fit: Some("适合快节奏".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let detail = repo.get_effect(&eid).unwrap().unwrap();
        assert_eq!(detail.effect.when_to_use, "新时机");
        assert_eq!(detail.variants.len(), 1);
        assert_eq!(detail.variants[0].fit, "适合快节奏");
        repo.delete_variant(&vid).unwrap();
        assert!(repo.get_effect(&eid).unwrap().unwrap().variants.is_empty());
        repo.delete_effect(&eid).unwrap();
        assert!(repo.get_effect(&eid).unwrap().is_none());
        assert!(repo.delete_effect("missing").is_err());
    }

    #[test]
    fn slug_normalize() {
        assert_eq!(normalize_effect_slug("零叙述 开篇"), "零叙述-开篇");
        assert!(!normalize_effect_slug("  ").is_empty());
    }

    #[test]
    fn worldview_commit_replaces_all_variants() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("wv.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let pending1 = PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "蒸汽世界观".into(),
                slug: "book-a".into(),
                when_to_use: "异能长篇".into(),
                prompt_block: "遵守序列规则".into(),
                domain: DOMAIN_WORLDVIEW.into(),
                profile_json: "{}".into(),
                variants: vec![
                    GcVariantInput {
                        label: "骨架摘要".into(),
                        structure: "旧摘要甲".into(),
                        ..Default::default()
                    },
                    GcVariantInput {
                        label: "骨架摘要".into(),
                        structure: "旧摘要乙".into(),
                        ..Default::default()
                    },
                ],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };
        let s1 = repo.commit_pending(&pending1).unwrap();
        assert_eq!(s1.variants_inserted, 2);
        let hit = repo
            .get_effects_by_names(DOMAIN_WORLDVIEW, &["蒸汽世界观".into()])
            .unwrap();
        assert_eq!(hit.len(), 1);
        let eid = hit[0].effect.id.clone();
        assert_eq!(repo.list_variants(&eid).unwrap().len(), 2);

        let pending2 = PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "蒸汽世界观".into(),
                slug: "book-a".into(),
                when_to_use: "异能长篇".into(),
                prompt_block: "遵守序列规则".into(),
                domain: DOMAIN_WORLDVIEW.into(),
                profile_json: "{}".into(),
                variants: vec![GcVariantInput {
                    label: "骨架摘要".into(),
                    structure: "合并后一条".into(),
                    factors: vec!["扮演法".into()],
                    ..Default::default()
                }],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };
        let s2 = repo.commit_pending(&pending2).unwrap();
        assert_eq!(s2.variants_inserted, 1);
        let vars = repo.list_variants(&eid).unwrap();
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].structure, "合并后一条");
    }

    #[test]
    fn known_domains_and_get_by_ids() {
        assert!(is_known_global_craft_domain(DOMAIN_PARAGRAPH_EFFECT));
        assert!(is_known_global_craft_domain(DOMAIN_CHAPTER_OUTLINE));
        assert!(is_known_global_craft_domain(DOMAIN_WORLDVIEW));
        assert!(is_known_global_craft_domain(DOMAIN_CHARACTER_CASE));
        assert!(is_known_global_craft_domain(DOMAIN_SHUANGDIAN));
        assert!(is_known_global_craft_domain(DOMAIN_VOLUME_OUTLINE));
        assert!(is_known_global_craft_domain(DOMAIN_WRITING_STYLE));
        assert!(is_known_global_craft_domain(DOMAIN_FORESHADOWING));
        assert!(is_known_global_craft_domain(DOMAIN_PLOT_LOOP));
        assert!(!is_known_global_craft_domain("nope"));
        let dir = tempdir().unwrap();
        let path = dir.path().join("g.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let eid = repo
            .insert_effect("甲效果", Some("jia"), "何时", "指令", None)
            .unwrap();
        repo.add_variant(
            &eid,
            &GcVariantInput {
                label: "v1".into(),
                structure: "[话]".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let got = repo
            .get_effects_by_ids(DOMAIN_PARAGRAPH_EFFECT, &[eid.clone(), eid.clone()])
            .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].variants.len(), 1);
        let wrong = repo
            .get_effects_by_ids("other_domain", &[eid])
            .unwrap();
        assert!(wrong.is_empty());
    }

    #[test]
    fn merge_effects_moves_variants_and_deletes_losers() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("g.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let keep = repo
            .insert_effect("保留卡", Some("keep"), "何时A", "写法A", None)
            .unwrap();
        repo.add_variant(
            &keep,
            &GcVariantInput {
                label: "共有".into(),
                structure: "[话]".into(),
                example_anon: "甲：……".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let loser = repo
            .insert_effect("并入卡", Some("lose"), "何时B", "写法B", None)
            .unwrap();
        repo.add_variant(
            &loser,
            &GcVariantInput {
                label: "共有".into(),
                structure: "[话]".into(),
                example_anon: "甲：……".into(),
                ..Default::default()
            },
        )
        .unwrap();
        repo.add_variant(
            &loser,
            &GcVariantInput {
                label: "独有".into(),
                structure: "[环]".into(),
                example_anon: "乙环顾四周。".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let stats = repo
            .merge_effects(
                &keep,
                &[loser.clone()],
                Some(&GcMergePatch {
                    name: Some("合并后名称".into()),
                    when_to_use: Some("合并时机".into()),
                    prompt_block: None,
                }),
            )
            .unwrap();
        assert_eq!(stats.losers_deleted, 1);
        assert_eq!(stats.variants_moved, 1);
        assert_eq!(stats.variants_skipped_dup, 1);
        assert!(repo.get_effect(&loser).unwrap().is_none());
        let detail = repo.get_effect(&keep).unwrap().unwrap();
        assert_eq!(detail.effect.name, "合并后名称");
        assert_eq!(detail.effect.when_to_use, "合并时机");
        assert_eq!(detail.effect.prompt_block, "写法A");
        assert_eq!(detail.variants.len(), 2);
    }

    #[test]
    fn merge_cc_notes_union_by_line() {
        // 两侧 notes 按行去重并集：existing 行在前，new 中未出现过的行追加在后
        let existing = json!({
            "notes": "来源：《A》\n公共行",
            "other": "e",
        })
        .to_string();
        let new = json!({
            "notes": "公共行\n来源：《B》",
            "other": "n",
            "extra": true,
        })
        .to_string();
        let merged: Value = serde_json::from_str(&merge_cc_notes(&existing, &new)).unwrap();
        assert_eq!(merged["notes"].as_str().unwrap(), "来源：《A》\n公共行\n来源：《B》");
        // notes 以外的字段保留 new 的
        assert_eq!(merged["other"].as_str().unwrap(), "n");
        assert_eq!(merged["extra"].as_bool().unwrap(), true);

        // 空行忽略、首尾空白清理
        let existing_blank = json!({ "notes": "  来源：《A》  \n\n  \n来源：《C》" }).to_string();
        let new_blank = json!({ "notes": "来源：《C》\n来源：《D》" }).to_string();
        let merged2: Value =
            serde_json::from_str(&merge_cc_notes(&existing_blank, &new_blank)).unwrap();
        assert_eq!(
            merged2["notes"].as_str().unwrap(),
            "来源：《A》\n来源：《C》\n来源：《D》"
        );

        // 数组 notes（merge 模板偶发）按元素去重并集后收成字符串
        let existing_arr = json!({ "notes": ["来源：《A》", "公共行"] }).to_string();
        let new_arr = json!({ "notes": ["公共行", "来源：《B》"], "other": "n" }).to_string();
        let merged3: Value =
            serde_json::from_str(&merge_cc_notes(&existing_arr, &new_arr)).unwrap();
        assert_eq!(
            merged3["notes"].as_str().unwrap(),
            "来源：《A》\n公共行\n来源：《B》"
        );
        assert_eq!(merged3["other"].as_str().unwrap(), "n");
    }

    #[test]
    fn merge_cc_notes_one_side_missing() {
        // existing 无 notes：取 new 的 notes
        let existing_no_notes = json!({ "archetype": "a" }).to_string();
        let new_with_notes = json!({ "notes": "来源：《B》", "archetype": "a" }).to_string();
        let merged: Value =
            serde_json::from_str(&merge_cc_notes(&existing_no_notes, &new_with_notes)).unwrap();
        assert_eq!(merged["notes"].as_str().unwrap(), "来源：《B》");

        // new 无 notes：取 existing 的 notes，其余字段仍以 new 为准
        let existing_with_notes = json!({ "notes": "来源：《A》", "archetype": "a" }).to_string();
        let new_no_notes = json!({ "archetype": "a", "tier": "t1" }).to_string();
        let merged2: Value =
            serde_json::from_str(&merge_cc_notes(&existing_with_notes, &new_no_notes)).unwrap();
        assert_eq!(merged2["notes"].as_str().unwrap(), "来源：《A》");
        assert_eq!(merged2["tier"].as_str().unwrap(), "t1");
    }

    #[test]
    fn merge_cc_notes_both_missing_returns_new() {
        let existing = json!({ "archetype": "a" }).to_string();
        let new = json!({ "archetype": "b", "tier": "t1" }).to_string();
        // 两侧都无 notes：原样返回 new_profile
        assert_eq!(merge_cc_notes(&existing, &new), new);
        // 非法 JSON 输入也原样返回 new_profile
        assert_eq!(merge_cc_notes("not-json", &new), new);
        assert_eq!(merge_cc_notes(&existing, "not-json"), "not-json");
    }

    #[test]
    fn character_case_commit_accumulates_notes_across_books() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("cc.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let make_pending = |notes: &str| PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "全知旁观者·人物案例".into(),
                slug: "omniscient-witness".into(),
                when_to_use: "悬疑长篇".into(),
                prompt_block: "按人物案例提示写作".into(),
                domain: DOMAIN_CHARACTER_CASE.into(),
                profile_json: json!({
                    "archetype": "全知旁观者",
                    "tier": "t1",
                    "functional_type": "observer",
                    "traits": {"labels": [], "contrast": "", "memory": ""},
                    "notes": notes,
                })
                .to_string(),
                variants: vec![],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };

        // 第一次提交：notes 含 来源：《A》 与一行公共行
        repo.commit_pending(&make_pending("来源：《A》\n公共：命运多舛"))
            .unwrap();
        // 第二次提交同 slug：notes 含 来源：《B》 与同一行公共行
        repo.commit_pending(&make_pending("公共：命运多舛\n来源：《B》"))
            .unwrap();

        let hit = repo
            .get_effects_by_names(DOMAIN_CHARACTER_CASE, &["全知旁观者·人物案例".into()])
            .unwrap();
        assert_eq!(hit.len(), 1);
        let profile: Value =
            serde_json::from_str(&hit[0].effect.profile_json).unwrap();
        let notes = profile["notes"].as_str().unwrap();
        // 两个来源行都保留
        assert!(notes.contains("来源：《A》"));
        assert!(notes.contains("来源：《B》"));
        // 公共行不重复
        assert_eq!(notes.matches("公共：命运多舛").count(), 1);
        // notes 之外的字段保持（来自第二次提交）
        assert_eq!(profile["archetype"].as_str().unwrap(), "全知旁观者");
    }

    #[test]
    fn shuangdian_commit_accumulates_notes_across_books() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sd.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let make_pending = |notes: &str| PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "先抑后扬·打脸反杀".into(),
                slug: "yin-yang-face-slap".into(),
                when_to_use: "装逼打脸流".into(),
                prompt_block: "按爽点卡提示写作".into(),
                domain: DOMAIN_SHUANGDIAN.into(),
                profile_json: json!({
                    "type": "打脸",
                    "contrast_level": "中强",
                    "notes": notes,
                })
                .to_string(),
                variants: vec![],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };

        repo.commit_pending(&make_pending("来源：《A》\n公共：先抑后扬"))
            .unwrap();
        repo.commit_pending(&make_pending("公共：先抑后扬\n来源：《B》"))
            .unwrap();

        let hit = repo
            .get_effects_by_names(DOMAIN_SHUANGDIAN, &["先抑后扬·打脸反杀".into()])
            .unwrap();
        assert_eq!(hit.len(), 1);
        let profile: Value = serde_json::from_str(&hit[0].effect.profile_json).unwrap();
        let notes = profile["notes"].as_str().unwrap();
        assert!(notes.contains("来源：《A》"));
        assert!(notes.contains("来源：《B》"));
        assert_eq!(notes.matches("公共：先抑后扬").count(), 1);
        assert_eq!(profile["type"].as_str().unwrap(), "打脸");
    }

    #[test]
    fn plot_loop_commit_accumulates_notes_across_books() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("pl.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let make_pending = |notes: &str| PendingGlobalEffectsUpdate {
            source_path: "extractor/a.txt".into(),
            source_title: "a".into(),
            effects: vec![GcEffectInput {
                name: "螺旋升级·境界抬升循环".into(),
                slug: "spiral-realm-loop".into(),
                when_to_use: "长篇升级流".into(),
                prompt_block: "按剧情循环卡提示写作".into(),
                domain: DOMAIN_PLOT_LOOP.into(),
                profile_json: json!({
                    "family": "螺旋上升",
                    "loop_cell": "抛噱头→受挫→寻路→突破",
                    "notes": notes,
                })
                .to_string(),
                variants: vec![],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };

        repo.commit_pending(&make_pending("来源：《遮天》\n公共：每轮兑现换档"))
            .unwrap();
        repo.commit_pending(&make_pending("公共：每轮兑现换档\n来源：《凡人修仙传》"))
            .unwrap();

        let hit = repo
            .get_effects_by_names(
                DOMAIN_PLOT_LOOP,
                &["螺旋升级·境界抬升循环".into()],
            )
            .unwrap();
        assert_eq!(hit.len(), 1);
        let profile: Value = serde_json::from_str(&hit[0].effect.profile_json).unwrap();
        let notes = profile["notes"].as_str().unwrap();
        assert!(notes.contains("来源：《遮天》"));
        assert!(notes.contains("来源：《凡人修仙传》"));
        assert_eq!(notes.matches("公共：每轮兑现换档").count(), 1);
        assert_eq!(profile["family"].as_str().unwrap(), "螺旋上升");
    }

    #[test]
    fn comedy_tone_sinks_mismatch_in_catalog() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("tone.db");
        let conn = open_global_crafts_db_at(&path).unwrap();
        let repo = GlobalCraftsRepo::new(&conn);
        let mk = |name: &str, slug: &str| PendingGlobalEffectsUpdate {
            source_path: "extractor/t.txt".into(),
            source_title: "t".into(),
            effects: vec![GcEffectInput {
                name: name.into(),
                slug: slug.into(),
                when_to_use: name.into(),
                prompt_block: "p".into(),
                domain: DOMAIN_CHAPTER_OUTLINE.into(),
                profile_json: "{}".into(),
                variants: vec![],
            }],
            paragraphs: vec![],
            run_checkpoint_path: String::new(),
            committed: false,
        };
        repo.commit_pending(&mk("绝境求生与限时行动", "juejing")).unwrap();
        repo.commit_pending(&mk("预期落差与认知反转", "luocha")).unwrap();
        repo.commit_pending(&mk("布局蓄力与揭示章", "buju")).unwrap();

        let listed = repo
            .list_effects_catalog_toned(DOMAIN_CHAPTER_OUTLINE, None, 10, 0, Some("comedy"))
            .unwrap();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].name, "预期落差与认知反转");
        assert_eq!(listed[0].tone_fit, "match");
        // mismatch 须沉底，不得出现在头 8 的压迫位
        assert_eq!(listed.last().unwrap().name, "绝境求生与限时行动");
        assert_eq!(listed.last().unwrap().tone_fit, "mismatch");
        assert!(!listed.iter().take(1).any(|i| i.name.contains("绝境")));
    }
}
