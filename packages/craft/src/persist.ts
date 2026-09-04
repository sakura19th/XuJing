import type Database from 'better-sqlite3';
import { randomUUID } from 'node:crypto';
import { openGlobalCraftsDb } from '@xujing/db';
import os from 'node:os';
import path from 'node:path';
import { projectCraftTable } from './domains.js';

export interface CraftCard {
  title: string;
  one_liner: string;
  prompt_block: string;
  profile: Record<string, unknown>;
  source_path?: string;
}

export function defaultGlobalCraftsPath(): string {
  return path.join(os.homedir(), '.xujing', 'global_crafts.db');
}

/** Persist extracted cards into project crafts_* tables. */
export function persistProjectCards(
  db: Database.Database,
  projectId: string,
  domain: string,
  cards: CraftCard[],
): string[] {
  const table = projectCraftTable(domain);
  const ids: string[] = [];

  if (table === 'crafts_custom') {
    const stmt = db.prepare(
      `INSERT INTO crafts_custom
         (id, project_id, title, source_path, brief, scope_json, profile_json, prompt_block)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT(project_id, source_path, title) DO UPDATE SET
         brief = excluded.brief,
         profile_json = excluded.profile_json,
         prompt_block = excluded.prompt_block,
         updated_at = datetime('now')`,
    );
    for (const card of cards) {
      const id = randomUUID();
      const source = card.source_path ?? `extract:${domain}:${card.title}`;
      stmt.run(
        id,
        projectId,
        card.title || domain,
        source,
        card.one_liner,
        JSON.stringify({ domain }),
        JSON.stringify(card.profile ?? {}),
        card.prompt_block,
      );
      ids.push(id);
    }
    return ids;
  }

  const stmt = db.prepare(
    `INSERT INTO ${table}
       (id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json)
     VALUES (?, ?, ?, ?, ?, '', ?, ?)
     ON CONFLICT(project_id, source_path) DO UPDATE SET
       title = excluded.title,
       one_liner = excluded.one_liner,
       prompt_block = excluded.prompt_block,
       profile_json = excluded.profile_json,
       updated_at = datetime('now')`,
  );
  for (const card of cards) {
    const id = randomUUID();
    const source = card.source_path ?? `extract:${domain}:${card.title}`;
    stmt.run(
      id,
      projectId,
      card.title || domain,
      source,
      card.one_liner,
      card.prompt_block,
      JSON.stringify(card.profile ?? {}),
    );
    ids.push(id);
  }
  return ids;
}

/** Persist cards into ~/.xujing/global_crafts.db gc_effects. */
export function persistGlobalCards(
  domain: string,
  cards: CraftCard[],
  dbPath: string = defaultGlobalCraftsPath(),
): string[] {
  const db = openGlobalCraftsDb(dbPath);
  const ids: string[] = [];
  try {
    const stmt = db.prepare(
      `INSERT INTO gc_effects
         (id, domain, slug, name, when_to_use, prompt_block, profile_json)
       VALUES (?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT(domain, slug) DO UPDATE SET
         name = excluded.name,
         when_to_use = excluded.when_to_use,
         prompt_block = excluded.prompt_block,
         profile_json = excluded.profile_json,
         updated_at = datetime('now')`,
    );
    for (const card of cards) {
      const id = randomUUID();
      const slug = slugify(card.title || domain);
      stmt.run(
        id,
        domain,
        slug,
        card.title || domain,
        card.one_liner,
        card.prompt_block,
        JSON.stringify(card.profile ?? {}),
      );
      ids.push(id);
    }
  } finally {
    db.close();
  }
  return ids;
}

function slugify(s: string): string {
  const base = s
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 80);
  return base || randomUUID().slice(0, 8);
}
