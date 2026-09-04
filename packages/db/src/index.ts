import type Database from "better-sqlite3";
export { migrate } from "./migrate.js";
export { openWorldDb } from "./open.js";
export {
  openGlobalCraftsDb,
  migrateGlobalCrafts,
  KNOWN_GLOBAL_CRAFT_DOMAINS,
  DOMAIN_PARAGRAPH_EFFECT,
  DOMAIN_CHAPTER_OUTLINE,
  DOMAIN_WORLDVIEW,
  DOMAIN_CHARACTER_CASE,
  DOMAIN_SHUANGDIAN,
  DOMAIN_VOLUME_OUTLINE,
  DOMAIN_WRITING_STYLE,
  DOMAIN_FORESHADOWING,
  DOMAIN_PLOT_LOOP,
  isKnownGlobalCraftDomain,
  GLOBAL_CRAFTS_DB_NAME,
} from "./global_crafts.js";

/** List user tables in the database (excludes sqlite internals). */
export function listTables(db: Database.Database): string[] {
  const rows = db
    .prepare(
      "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .all() as Array<{ name: string }>;
  return rows.map((r) => r.name);
}
