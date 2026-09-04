import Database from "better-sqlite3";
import fs from "node:fs";
import path from "node:path";

export const GLOBAL_CRAFTS_DB_NAME = "global_crafts.db";

export const DOMAIN_PARAGRAPH_EFFECT = "paragraph_effect";
export const DOMAIN_CHAPTER_OUTLINE = "chapter_outline";
export const DOMAIN_WORLDVIEW = "worldview";
export const DOMAIN_CHARACTER_CASE = "character_case";
export const DOMAIN_SHUANGDIAN = "shuangdian";
export const DOMAIN_VOLUME_OUTLINE = "volume_outline";
export const DOMAIN_WRITING_STYLE = "writing_style";
export const DOMAIN_FORESHADOWING = "foreshadowing";
export const DOMAIN_PLOT_LOOP = "plot_loop";

/** Agent / tool-registered domains (9). */
export const KNOWN_GLOBAL_CRAFT_DOMAINS: readonly string[] = [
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

export function isKnownGlobalCraftDomain(domain: string): boolean {
  const d = domain.trim();
  return KNOWN_GLOBAL_CRAFT_DOMAINS.some((k) => k === d);
}

/** Migrate global crafts schema (gc_* tables used by all 9 domains). */
export function migrateGlobalCrafts(db: Database.Database): void {
  db.exec(`
CREATE TABLE IF NOT EXISTS gc_schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL
);
`);

  const row = db
    .prepare("SELECT COALESCE(MAX(version), 0) AS v FROM gc_schema_migrations")
    .get() as { v: number } | undefined;
  const current = row?.v ?? 0;

  if (current < 1) {
    db.exec(`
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
`);
    db.prepare(
      "INSERT OR IGNORE INTO gc_schema_migrations (version) VALUES (1)",
    ).run();
  }
}

/** Open global crafts DB at `dbPath`, creating parent dirs and migrating. */
export function openGlobalCraftsDb(dbPath: string): Database.Database {
  const parent = path.dirname(dbPath);
  if (parent && parent !== ".") {
    fs.mkdirSync(parent, { recursive: true });
  }
  const db = new Database(dbPath);
  db.exec(`
    PRAGMA foreign_keys = ON;
    PRAGMA journal_mode = WAL;
    PRAGMA busy_timeout = 10000;
  `);
  migrateGlobalCrafts(db);
  return db;
}
