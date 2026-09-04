import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { listTables, openGlobalCraftsDb, openWorldDb } from "./index.js";

describe("migrate", () => {
  it("applies through v21 and creates core tables", () => {
    const dir = mkdtempSync(join(tmpdir(), "xujing-db-"));
    const db = openWorldDb(join(dir, "world.db"));

    const maxVersion = (
      db
        .prepare("SELECT COALESCE(MAX(version), 0) AS v FROM schema_migrations")
        .get() as { v: number }
    ).v;
    expect(maxVersion).toBe(21);

    const tables = listTables(db);
    expect(tables).toContain("proposals");
    expect(tables).toContain("session_runtime");
    expect(tables).toContain("chapters");
    expect(tables).toContain("crafts_writing_styles");
    expect(tables).toContain("schema_migrations");

    db.close();
  });

  it("works on :memory:", () => {
    const db = openWorldDb(":memory:");
    const maxVersion = (
      db
        .prepare("SELECT COALESCE(MAX(version), 0) AS v FROM schema_migrations")
        .get() as { v: number }
    ).v;
    expect(maxVersion).toBe(21);
    expect(listTables(db)).toContain("proposals");
    expect(listTables(db)).toContain("chapters");
    expect(listTables(db)).toContain("crafts_writing_styles");
    db.close();
  });

  it("opens and migrates global crafts db", () => {
    const dir = mkdtempSync(join(tmpdir(), "xujing-gc-"));
    const db = openGlobalCraftsDb(join(dir, "global_crafts.db"));
    const tables = listTables(db);
    expect(tables).toContain("gc_effects");
    expect(tables).toContain("gc_variants");
    expect(tables).toContain("gc_sources");
    const maxVersion = (
      db
        .prepare(
          "SELECT COALESCE(MAX(version), 0) AS v FROM gc_schema_migrations",
        )
        .get() as { v: number }
    ).v;
    expect(maxVersion).toBe(1);
    db.close();
  });
});
