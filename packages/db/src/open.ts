import Database from "better-sqlite3";
import fs from "node:fs";
import path from "node:path";
import { migrate } from "./migrate.js";

/** Open a world DB at `path`, creating parent dirs and applying migrations. */
export function openWorldDb(dbPath: string): Database.Database {
  const parent = path.dirname(dbPath);
  if (parent && parent !== ".") {
    fs.mkdirSync(parent, { recursive: true });
  }
  const db = new Database(dbPath);
  db.exec(`
    PRAGMA foreign_keys = ON;
    PRAGMA journal_mode = WAL;
  `);
  migrate(db);
  return db;
}
