import type Database from "better-sqlite3";
import { v4 as uuidv4 } from "uuid";

/** M1 核心最小表。 */
const MIGRATION_V1 = `
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL,
    applied_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS scenes (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS characters (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS character_states (
    id TEXT PRIMARY KEY NOT NULL,
    character_id TEXT NOT NULL REFERENCES characters(id),
    scene_id TEXT REFERENCES scenes(id),
    current_state TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS events (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    scene_id TEXT REFERENCES scenes(id),
    timestamp TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS crafts (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    craft_type TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS craft_versions (
    id TEXT PRIMARY KEY NOT NULL,
    craft_id TEXT NOT NULL REFERENCES crafts(id),
    version INTEGER NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(craft_id, version)
);

CREATE TABLE IF NOT EXISTS outputs (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    scene_id TEXT REFERENCES scenes(id),
    narrative TEXT NOT NULL,
    raw_meta TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS usage_logs (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT REFERENCES projects(id),
    model TEXT NOT NULL DEFAULT '',
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    path TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
`;

function isDuplicateColumnError(e: unknown): boolean {
  return e instanceof Error && e.message.includes("duplicate column");
}

function alterIgnoreDuplicate(db: Database.Database, sql: string): void {
  try {
    db.exec(sql);
  } catch (e) {
    if (isDuplicateColumnError(e)) return;
    throw e;
  }
}

function craftTableSql(name: string): string {
  return `
CREATE TABLE IF NOT EXISTS ${name} (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    title TEXT NOT NULL DEFAULT '',
    source_path TEXT NOT NULL,
    one_liner TEXT NOT NULL DEFAULT '',
    style_path TEXT NOT NULL DEFAULT '',
    prompt_block TEXT NOT NULL DEFAULT '',
    profile_json TEXT NOT NULL DEFAULT '{}',
    version INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(project_id, source_path)
);
`;
}

function insertVersion(db: Database.Database, version: number): void {
  db.prepare(
    "INSERT OR IGNORE INTO schema_migrations (version) VALUES (?)",
  ).run(version);
}

/** Apply world DB migrations (v1–v21). */
export function migrate(db: Database.Database): void {
  db.exec(`CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );`);

  let current = 0;
  try {
    const row = db
      .prepare("SELECT COALESCE(MAX(version), 0) AS v FROM schema_migrations")
      .get() as { v: number } | undefined;
    current = row?.v ?? 0;
  } catch {
    current = 0;
  }

  if (current < 1) {
    db.exec(MIGRATION_V1);
    insertVersion(db, 1);
    current = 1;
  }

  if (current < 2) {
    // M3：会话元数据扩展（IF NOT EXISTS 风格：忽略重复列错误）
    for (const sql of [
      "ALTER TABLE sessions ADD COLUMN snapshot_id TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE sessions ADD COLUMN parent_session_id TEXT",
      "ALTER TABLE sessions ADD COLUMN title TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE sessions ADD COLUMN turn_count INTEGER NOT NULL DEFAULT 0",
    ]) {
      alterIgnoreDuplicate(db, sql);
    }
    insertVersion(db, 2);
    current = 2;
  }

  if (current < 3) {
    db.exec(`CREATE TABLE IF NOT EXISTS web_edit_logs (
                id TEXT PRIMARY KEY NOT NULL,
                table_name TEXT NOT NULL,
                row_id TEXT NOT NULL DEFAULT '',
                action TEXT NOT NULL,
                before_json TEXT NOT NULL DEFAULT '{}',
                after_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );`);
    insertVersion(db, 3);
    current = 3;
  }

  if (current < 4) {
    db.exec(`CREATE TABLE IF NOT EXISTS lore_entries (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                entry_type TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                content TEXT NOT NULL DEFAULT '',
                meta_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS worldbuild_state (
                project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
                status TEXT NOT NULL DEFAULT 'in_progress',
                progress_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );`);
    for (const sql of [
      "ALTER TABLE scenes ADD COLUMN is_placeholder INTEGER NOT NULL DEFAULT 0",
      "ALTER TABLE characters ADD COLUMN is_placeholder INTEGER NOT NULL DEFAULT 0",
    ]) {
      alterIgnoreDuplicate(db, sql);
    }
    insertVersion(db, 4);
    current = 4;
  }

  if (current < 5) {
    db.exec(`
            CREATE TABLE IF NOT EXISTS outline_docs (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                kind TEXT NOT NULL DEFAULT 'full',
                title TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'drafting',
                scope_json TEXT NOT NULL DEFAULT '{}',
                route TEXT NOT NULL DEFAULT '',
                platform TEXT NOT NULL DEFAULT '',
                word_target TEXT NOT NULL DEFAULT '',
                user_notes TEXT NOT NULL DEFAULT '',
                premise_snapshot TEXT NOT NULL DEFAULT '',
                summary TEXT NOT NULL DEFAULT '',
                version INTEGER NOT NULL DEFAULT 1,
                parent_doc_id TEXT,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS outline_master (
                id TEXT PRIMARY KEY NOT NULL,
                doc_id TEXT NOT NULL UNIQUE REFERENCES outline_docs(id),
                one_liner TEXT NOT NULL DEFAULT '',
                theme TEXT NOT NULL DEFAULT '',
                conflict_internal TEXT NOT NULL DEFAULT '',
                conflict_interpersonal TEXT NOT NULL DEFAULT '',
                conflict_external TEXT NOT NULL DEFAULT '',
                ending_type TEXT NOT NULL DEFAULT '',
                ending_detail TEXT NOT NULL DEFAULT '',
                act1 TEXT NOT NULL DEFAULT '',
                act2 TEXT NOT NULL DEFAULT '',
                act3 TEXT NOT NULL DEFAULT '',
                hard_rules_excerpt TEXT NOT NULL DEFAULT '',
                meta_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS outline_volumes (
                id TEXT PRIMARY KEY NOT NULL,
                doc_id TEXT NOT NULL REFERENCES outline_docs(id),
                volume_no INTEGER NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                word_target TEXT NOT NULL DEFAULT '',
                core_conflict TEXT NOT NULL DEFAULT '',
                stage_goal TEXT NOT NULL DEFAULT '',
                theme_note TEXT NOT NULL DEFAULT '',
                map_change TEXT NOT NULL DEFAULT '',
                shuangdian_json TEXT NOT NULL DEFAULT '[]',
                foreshadow_json TEXT NOT NULL DEFAULT '[]',
                faction_ref_ids_json TEXT NOT NULL DEFAULT '[]',
                geo_ref_ids_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'draft',
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(doc_id, volume_no)
            );
            CREATE TABLE IF NOT EXISTS outline_chapters (
                id TEXT PRIMARY KEY NOT NULL,
                doc_id TEXT NOT NULL REFERENCES outline_docs(id),
                volume_id TEXT REFERENCES outline_volumes(id),
                chapter_no INTEGER NOT NULL,
                core_event TEXT NOT NULL DEFAULT '',
                emotion_arc TEXT NOT NULL DEFAULT '',
                ending_hook TEXT NOT NULL DEFAULT '',
                conflict_type TEXT NOT NULL DEFAULT '',
                shuangdian TEXT NOT NULL DEFAULT '',
                cast_ids_json TEXT NOT NULL DEFAULT '[]',
                lore_ref_ids_json TEXT NOT NULL DEFAULT '[]',
                causal_from_prev TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'planned',
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(doc_id, chapter_no)
            );
            CREATE TABLE IF NOT EXISTS outline_beats (
                id TEXT PRIMARY KEY NOT NULL,
                chapter_id TEXT NOT NULL REFERENCES outline_chapters(id),
                beat_no INTEGER NOT NULL,
                function TEXT NOT NULL DEFAULT '',
                summary TEXT NOT NULL DEFAULT '',
                dialogue TEXT NOT NULL DEFAULT '',
                description_focus TEXT NOT NULL DEFAULT '',
                pace TEXT NOT NULL DEFAULT '',
                word_estimate TEXT NOT NULL DEFAULT '',
                emotion_beat TEXT NOT NULL DEFAULT '',
                foreshadow_action TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(chapter_id, beat_no)
            );
            CREATE TABLE IF NOT EXISTS outline_refs (
                id TEXT PRIMARY KEY NOT NULL,
                doc_id TEXT NOT NULL REFERENCES outline_docs(id),
                outline_entity TEXT NOT NULL DEFAULT '',
                outline_row_id TEXT NOT NULL DEFAULT '',
                source_table TEXT NOT NULL DEFAULT '',
                source_id TEXT NOT NULL DEFAULT '',
                ref_role TEXT NOT NULL DEFAULT 'depends_on',
                source_hash TEXT NOT NULL DEFAULT '',
                conflict_status TEXT NOT NULL DEFAULT 'ok',
                note TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS outline_state (
                project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
                status TEXT NOT NULL DEFAULT 'in_progress',
                active_doc_id TEXT,
                progress_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            `);
    insertVersion(db, 5);
    // Rust leaves `current` unchanged after v5; preserve that quirk.
  }

  // v6: 章纲可读标题（人眼「第N章 {title}」）
  if (current < 6) {
    alterIgnoreDuplicate(
      db,
      "ALTER TABLE outline_chapters ADD COLUMN title TEXT NOT NULL DEFAULT ''",
    );
    insertVersion(db, 6);
    current = 6;
  }

  // v7: 正文章节 + 写作进度 + 物品/势力状态/关系
  if (current < 7) {
    db.exec(`
            CREATE TABLE IF NOT EXISTS writing_state (
                project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
                status TEXT NOT NULL DEFAULT 'idle',
                active_doc_id TEXT,
                current_chapter_no INTEGER NOT NULL DEFAULT 1,
                current_outline_chapter_id TEXT,
                progress_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS chapters (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                doc_id TEXT NOT NULL,
                outline_chapter_id TEXT NOT NULL UNIQUE,
                chapter_no INTEGER NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL DEFAULT '',
                word_count INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'draft',
                audit_json TEXT NOT NULL DEFAULT '{}',
                writing_card_json TEXT NOT NULL DEFAULT '{}',
                version INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, doc_id, chapter_no)
            );
            CREATE TABLE IF NOT EXISTS items (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                name TEXT NOT NULL,
                item_type TEXT NOT NULL DEFAULT '',
                description TEXT NOT NULL DEFAULT '',
                owner_character_id TEXT,
                meta_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS item_states (
                id TEXT PRIMARY KEY NOT NULL,
                item_id TEXT NOT NULL REFERENCES items(id),
                current_state TEXT NOT NULL DEFAULT '',
                location_note TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS faction_states (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                lore_entry_id TEXT,
                faction_name TEXT NOT NULL DEFAULT '',
                current_state TEXT NOT NULL DEFAULT '',
                stance TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS relationships (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                from_character_id TEXT NOT NULL,
                to_character_id TEXT NOT NULL,
                relation_type TEXT NOT NULL DEFAULT '',
                description TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            `);
    insertVersion(db, 7);
    current = 7;
  }

  // v8: 状态/关系/事件 — 人眼 label、序号、章关联；追加历史
  if (current < 8) {
    const alters = [
      "ALTER TABLE character_states ADD COLUMN seq_no INTEGER NOT NULL DEFAULT 1",
      "ALTER TABLE character_states ADD COLUMN label TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE character_states ADD COLUMN source_chapter_no INTEGER",
      "ALTER TABLE character_states ADD COLUMN source_chapter_id TEXT",
      "ALTER TABLE character_states ADD COLUMN appeared_at TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE item_states ADD COLUMN seq_no INTEGER NOT NULL DEFAULT 1",
      "ALTER TABLE item_states ADD COLUMN label TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE item_states ADD COLUMN source_chapter_no INTEGER",
      "ALTER TABLE item_states ADD COLUMN source_chapter_id TEXT",
      "ALTER TABLE item_states ADD COLUMN appeared_at TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE faction_states ADD COLUMN seq_no INTEGER NOT NULL DEFAULT 1",
      "ALTER TABLE faction_states ADD COLUMN label TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE faction_states ADD COLUMN source_chapter_no INTEGER",
      "ALTER TABLE faction_states ADD COLUMN source_chapter_id TEXT",
      "ALTER TABLE faction_states ADD COLUMN appeared_at TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE relationships ADD COLUMN seq_no INTEGER NOT NULL DEFAULT 1",
      "ALTER TABLE relationships ADD COLUMN label TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE relationships ADD COLUMN source_chapter_no INTEGER",
      "ALTER TABLE relationships ADD COLUMN source_chapter_id TEXT",
      "ALTER TABLE relationships ADD COLUMN appeared_at TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE events ADD COLUMN title TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE events ADD COLUMN event_no INTEGER NOT NULL DEFAULT 0",
      "ALTER TABLE events ADD COLUMN source_chapter_no INTEGER",
      "ALTER TABLE events ADD COLUMN source_chapter_id TEXT",
      "ALTER TABLE characters ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0",
    ];
    for (const sql of alters) {
      alterIgnoreDuplicate(db, sql);
    }
    // 回填旧行 appeared_at
    try {
      db.exec(
        "UPDATE character_states SET appeared_at = updated_at WHERE appeared_at = '' OR appeared_at IS NULL",
      );
    } catch {
      /* best-effort */
    }
    try {
      db.exec(
        "UPDATE item_states SET appeared_at = updated_at WHERE appeared_at = '' OR appeared_at IS NULL",
      );
    } catch {
      /* best-effort */
    }
    insertVersion(db, 8);
    current = 8;
  }

  // v9: 技法分表（与 extract 一一对应）；废弃 crafts / craft_versions
  if (current < 9) {
    for (const name of [
      "crafts_writing_styles",
      "crafts_shuangdian",
      "crafts_character",
      "crafts_foreshadowing",
    ]) {
      db.exec(craftTableSql(name));
    }

    // 尽力迁入文风：优先「总览」标题，否则每个旧 craft 一行
    let hasOld = 0;
    try {
      const row = db
        .prepare(
          "SELECT COUNT(*) AS c FROM sqlite_master WHERE type='table' AND name='crafts'",
        )
        .get() as { c: number };
      hasOld = row.c;
    } catch {
      hasOld = 0;
    }

    if (hasOld > 0) {
      type CraftRow = {
        id: string;
        project_id: string;
        title: string;
        content: string;
      };
      const rows = db
        .prepare(
          `
SELECT c.id, c.project_id, c.title,
       COALESCE((
         SELECT v.content FROM craft_versions v
         WHERE v.craft_id = c.id
         ORDER BY v.version DESC LIMIT 1
       ), '') AS content
FROM crafts c
WHERE c.craft_type = '文风'
ORDER BY c.created_at, c.id
`,
        )
        .all() as CraftRow[];

      const overview = rows.filter((r) => r.title.includes("总览"));
      const toInsert = overview.length === 0 ? rows : overview;

      const insertStmt = db.prepare(`
INSERT OR IGNORE INTO crafts_writing_styles
  (id, project_id, title, source_path, one_liner, style_path, prompt_block, profile_json, version)
VALUES (?, ?, ?, ?, '', '', ?, ?, 1)
`);

      for (const { id: craftId, project_id, title, content } of toInsert) {
        const sourcePath = `legacy:${craftId}`;
        const id = uuidv4();
        const profile = JSON.stringify({
          legacy_content: content,
          migrated_from: "crafts/craft_versions",
        });
        try {
          insertStmt.run(id, project_id, title, sourcePath, content, profile);
        } catch {
          /* best-effort */
        }
      }

      try {
        db.exec("DROP TABLE IF EXISTS craft_versions");
      } catch {
        /* best-effort */
      }
      try {
        db.exec("DROP TABLE IF EXISTS crafts");
      } catch {
        /* best-effort */
      }
    }

    insertVersion(db, 9);
    current = 9;
  }

  // v10: 大纲三技法表（总纲 / 卷章 / 细纲）
  if (current < 10) {
    for (const name of [
      "crafts_outline_master",
      "crafts_outline_volume_chapter",
      "crafts_outline_beats",
    ]) {
      db.exec(craftTableSql(name));
    }
    insertVersion(db, 10);
    current = 10;
  }

  // v11: characters 完整人物卡加列
  if (current < 11) {
    const alters = [
      "ALTER TABLE characters ADD COLUMN role_type TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN age_span TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN surface_identity TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN hidden_identity TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN tag_identity TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN tag_personality TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN tag_ability TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN contrast_surface TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN contrast_truth TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN contrast_reveal TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN core_trauma TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN bottom_line TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN growth_arc TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN primary_drive TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN secondary_drive TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN function_type TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN antagonist_level TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN core_threat TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN appearance TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN voice_catchphrase TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN signature_gesture TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN signature_prop TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN image_notes TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN family_background TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN emotional_ties TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN bond_with_protagonist TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN debut_note TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN exit_note TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE characters ADD COLUMN reusable INTEGER NOT NULL DEFAULT 0",
      "ALTER TABLE characters ADD COLUMN card_json TEXT NOT NULL DEFAULT '{}'",
      "ALTER TABLE characters ADD COLUMN updated_at TEXT NOT NULL DEFAULT ''",
    ];
    for (const sql of alters) {
      alterIgnoreDuplicate(db, sql);
    }
    try {
      db.exec(
        "UPDATE characters SET updated_at = COALESCE(NULLIF(updated_at,''), created_at, datetime('now')) WHERE updated_at = '' OR updated_at IS NULL",
      );
    } catch {
      /* best-effort */
    }
    insertVersion(db, 11);
    current = 11;
  }

  // v12: 总纲/卷纲扩展（structure_json 取代固定三幕；卷纲按卷字段）
  if (current < 12) {
    const alters = [
      "ALTER TABLE outline_master ADD COLUMN conflict_primary TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE outline_master ADD COLUMN conflict_secondary_json TEXT NOT NULL DEFAULT '[]'",
      "ALTER TABLE outline_master ADD COLUMN development_arc TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE outline_master ADD COLUMN structure_json TEXT NOT NULL DEFAULT '[]'",
      "ALTER TABLE outline_volumes ADD COLUMN theme TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE outline_volumes ADD COLUMN role_in_book TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE outline_volumes ADD COLUMN cast_json TEXT NOT NULL DEFAULT '[]'",
      "ALTER TABLE outline_volumes ADD COLUMN development_arc TEXT NOT NULL DEFAULT ''",
      "ALTER TABLE outline_volumes ADD COLUMN structure_json TEXT NOT NULL DEFAULT '[]'",
      "ALTER TABLE outline_volumes ADD COLUMN meta_json TEXT NOT NULL DEFAULT '{}'",
    ];
    for (const sql of alters) {
      alterIgnoreDuplicate(db, sql);
    }
    // 一次性：旧 act1–3 → structure_json（仅当 structure 仍空）
    {
      type MasterRow = {
        id: string;
        act1: string;
        act2: string;
        act3: string;
        structure_json: string;
      };
      const rows = db
        .prepare(
          "SELECT id, act1, act2, act3, structure_json FROM outline_master",
        )
        .all() as MasterRow[];
      const updateStmt = db.prepare(
        "UPDATE outline_master SET structure_json = ? WHERE id = ?",
      );
      for (const { id, act1, act2, act3, structure_json: sj } of rows) {
        const trimmed = sj.trim();
        const emptySj =
          trimmed === "" || trimmed === "[]" || trimmed === "{}";
        if (!emptySj) continue;
        const stages: Array<{
          stage_no: number;
          title: string;
          summary: string;
        }> = [];
        for (const [no, title, summary] of [
          [1, "第一幕", act1.trim()] as const,
          [2, "第二幕", act2.trim()] as const,
          [3, "第三幕", act3.trim()] as const,
        ]) {
          if (!summary) continue;
          stages.push({ stage_no: no, title, summary });
        }
        if (stages.length === 0) continue;
        updateStmt.run(JSON.stringify(stages), id);
      }
    }
    insertVersion(db, 12);
    current = 12;
  }

  // v13: reverse 蓝本表（只读参考；不写世界 SSOT）
  if (current < 13) {
    db.exec(`
            CREATE TABLE IF NOT EXISTS reverse_runs (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                source_path TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'running',
                kinds_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE INDEX IF NOT EXISTS idx_reverse_runs_project
                ON reverse_runs(project_id, updated_at);
            CREATE TABLE IF NOT EXISTS reverse_payloads (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL DEFAULT '',
                project_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                source_path TEXT NOT NULL DEFAULT '',
                payload_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, kind, source_path)
            );
            CREATE INDEX IF NOT EXISTS idx_reverse_payloads_project_kind
                ON reverse_payloads(project_id, kind, updated_at);
            `);
    insertVersion(db, 13);
    current = 13;
  }

  // v14: 自定义技法 / 自定义逆向（无强制业务字段；按需调用）
  if (current < 14) {
    db.exec(`
            CREATE TABLE IF NOT EXISTS crafts_custom (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                source_path TEXT NOT NULL DEFAULT '',
                brief TEXT NOT NULL DEFAULT '',
                scope_json TEXT NOT NULL DEFAULT '{}',
                profile_json TEXT NOT NULL DEFAULT '{}',
                prompt_block TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, source_path, title)
            );
            CREATE INDEX IF NOT EXISTS idx_crafts_custom_project
                ON crafts_custom(project_id, updated_at);
            CREATE TABLE IF NOT EXISTS reverse_custom (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                source_path TEXT NOT NULL DEFAULT '',
                brief TEXT NOT NULL DEFAULT '',
                scope_json TEXT NOT NULL DEFAULT '{}',
                profile_json TEXT NOT NULL DEFAULT '{}',
                prompt_block TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, source_path, title)
            );
            CREATE INDEX IF NOT EXISTS idx_reverse_custom_project
                ON reverse_custom(project_id, updated_at);
            `);
    insertVersion(db, 14);
    current = 14;
  }

  // v15: 正文章节修改记录（append-only 全量快照）
  if (current < 15) {
    db.exec(`
            CREATE TABLE IF NOT EXISTS chapter_body_revisions (
                id TEXT PRIMARY KEY,
                chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
                project_id TEXT NOT NULL,
                rev_no INTEGER NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                word_count INTEGER NOT NULL DEFAULT 0,
                source TEXT NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(chapter_id, rev_no)
            );
            CREATE INDEX IF NOT EXISTS idx_chapter_revisions_chapter
                ON chapter_body_revisions(chapter_id, rev_no DESC);
            `);
    {
      type ChapterRow = {
        id: string;
        project_id: string;
        title: string;
        body: string;
        word_count: number;
      };
      const chapters = db
        .prepare(
          "SELECT id, project_id, title, body, word_count FROM chapters",
        )
        .all() as ChapterRow[];
      const countStmt = db.prepare(
        "SELECT COUNT(*) AS c FROM chapter_body_revisions WHERE chapter_id=?",
      );
      const insertStmt = db.prepare(
        `INSERT INTO chapter_body_revisions
                     (id, chapter_id, project_id, rev_no, title, body, word_count, source, note)
                     VALUES (?,?,?,1,?,?,?,'agent','migrate_backfill')`,
      );
      for (const {
        id: chapterId,
        project_id,
        title,
        body,
        word_count,
      } of chapters) {
        const exists = (countStmt.get(chapterId) as { c: number }).c;
        if (exists > 0) continue;
        insertStmt.run(
          uuidv4(),
          chapterId,
          project_id,
          title,
          body,
          word_count,
        );
      }
    }
    insertVersion(db, 15);
    current = 15;
  }

  // v16: 章纲剧情/丰富排布字段（仿 v6 title 列；空串=用全局兜底规则）
  if (current < 16) {
    alterIgnoreDuplicate(
      db,
      "ALTER TABLE outline_chapters ADD COLUMN plot_enrichment TEXT NOT NULL DEFAULT ''",
    );
    insertVersion(db, 16);
    current = 16;
  }

  // v17: 项目级 Goal 持久化（新开会话恢复整个 ThreadGoal 状态）
  if (current < 17) {
    db.exec(`CREATE TABLE IF NOT EXISTS project_goal (
                project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
                goal_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );`);
    insertVersion(db, 17);
    current = 17;
  }

  // v18: 从零创作质量——技法样本入库（sample/sample_anchor）+ 人物声音样本 + 场景氛围/时间
  if (current < 18) {
    const alters: string[] = [];
    for (const table of [
      "crafts_writing_styles",
      "crafts_shuangdian",
      "crafts_character",
      "crafts_foreshadowing",
      "crafts_outline_master",
      "crafts_outline_volume_chapter",
      "crafts_outline_beats",
    ]) {
      alters.push(
        `ALTER TABLE ${table} ADD COLUMN sample TEXT NOT NULL DEFAULT ''`,
      );
      alters.push(
        `ALTER TABLE ${table} ADD COLUMN sample_anchor TEXT NOT NULL DEFAULT ''`,
      );
    }
    alters.push(
      "ALTER TABLE characters ADD COLUMN voice_samples TEXT NOT NULL DEFAULT ''",
    );
    alters.push(
      "ALTER TABLE scenes ADD COLUMN atmosphere TEXT NOT NULL DEFAULT ''",
    );
    alters.push("ALTER TABLE scenes ADD COLUMN time TEXT NOT NULL DEFAULT ''");
    for (const sql of alters) {
      alterIgnoreDuplicate(db, sql);
    }
    insertVersion(db, 18);
    current = 18;
  }

  // v19: character_states 按角色查最新状态索引（assemble 热路径）
  if (current < 19) {
    db.exec(`CREATE INDEX IF NOT EXISTS idx_character_states_character_seq
             ON character_states(character_id, seq_no DESC);`);
    insertVersion(db, 19);
    current = 19;
  }

  // v20: 热表 project_id 索引 + 按名解析
  if (current < 20) {
    db.exec(`
            CREATE INDEX IF NOT EXISTS idx_scenes_project ON scenes(project_id);
            CREATE INDEX IF NOT EXISTS idx_scenes_project_name ON scenes(project_id, name);
            CREATE INDEX IF NOT EXISTS idx_characters_project ON characters(project_id);
            CREATE INDEX IF NOT EXISTS idx_characters_project_name ON characters(project_id, name);
            CREATE INDEX IF NOT EXISTS idx_events_project ON events(project_id);
            CREATE INDEX IF NOT EXISTS idx_lore_entries_project ON lore_entries(project_id);
            CREATE INDEX IF NOT EXISTS idx_items_project ON items(project_id);
            CREATE INDEX IF NOT EXISTS idx_items_project_name ON items(project_id, name);
            CREATE INDEX IF NOT EXISTS idx_chapters_project ON chapters(project_id);
            `);
    insertVersion(db, 20);
    current = 20;
  }

  // v21: proposals + session_runtime（TS rewrite）
  if (current < 21) {
    db.exec(`
CREATE TABLE IF NOT EXISTS proposals (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL,
  session_id TEXT NOT NULL DEFAULT '',
  agent_id TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'pending',
  narrative TEXT NOT NULL DEFAULT '',
  changes_json TEXT NOT NULL DEFAULT '[]',
  audit_json TEXT NOT NULL DEFAULT '{}',
  error TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS session_runtime (
  session_id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL,
  agent_thread TEXT NOT NULL DEFAULT 'director',
  drive_json TEXT NOT NULL DEFAULT '{}',
  goal_json TEXT NOT NULL DEFAULT '{}',
  collab_json TEXT NOT NULL DEFAULT '{}',
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
`);
    insertVersion(db, 21);
    current = 21;
  }

  void current;
}
