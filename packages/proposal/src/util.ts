import type Database from 'better-sqlite3';
import { v4 as uuidv4 } from 'uuid';
import type { ProposedChange } from './types.js';

export function asString(v: unknown, fallback = ''): string {
  if (typeof v === 'string') return v;
  if (v == null) return fallback;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  return fallback;
}

export function asInt(v: unknown, fallback = 0): number {
  if (typeof v === 'number' && Number.isFinite(v)) return Math.trunc(v);
  if (typeof v === 'string' && v.trim() !== '') {
    const n = Number(v);
    if (Number.isFinite(n)) return Math.trunc(n);
  }
  return fallback;
}

export function asJsonString(v: unknown, fallback = '{}'): string {
  if (typeof v === 'string') return v || fallback;
  if (v == null) return fallback;
  try {
    return JSON.stringify(v);
  } catch {
    return fallback;
  }
}

export function requireProjectId(
  payload: Record<string, unknown>,
  ctxProjectId: string,
): string {
  const fromPayload = asString(payload.project_id || payload.projectId).trim();
  return fromPayload || ctxProjectId;
}

export function newId(payload?: Record<string, unknown>, key = 'id'): string {
  const existing = payload ? asString(payload[key]).trim() : '';
  return existing || uuidv4();
}

export function deleteById(
  db: Database.Database,
  table: string,
  id: string,
): void {
  db.prepare(`DELETE FROM ${table} WHERE id = ?`).run(id);
}

export function findIdBy(
  db: Database.Database,
  sql: string,
  ...params: unknown[]
): string | undefined {
  const row = db.prepare(sql).get(...params) as { id?: string } | undefined;
  return row?.id;
}

export function wordCount(text: string): number {
  return [...text].length;
}

/** Shared helpers used by chapter_body apply. */
export function upsertChapterBody(
  db: Database.Database,
  change: ProposedChange,
  projectId: string,
  narrative: string,
): string {
  const p = change.payload;
  const chapterNo = asInt(p.chapter_no ?? p.chapterNo, 0);
  if (chapterNo <= 0) {
    throw new Error('chapter_body requires chapter_no');
  }

  let body = asString(p.body);
  if (!body.trim() && narrative.trim()) {
    body = narrative;
  }
  const title = asString(p.title).trim() || `第${chapterNo}章`;
  const docId =
    asString(p.doc_id ?? p.docId).trim() || `doc-${projectId}`;
  const outlineChapterId =
    asString(p.outline_chapter_id ?? p.outlineChapterId).trim() ||
    `outline-${projectId}-${chapterNo}`;
  const status = asString(p.status, 'draft') || 'draft';
  const auditJson = asJsonString(p.audit_json ?? p.auditJson);
  const writingCardJson = asJsonString(
    p.writing_card_json ?? p.writingCardJson,
  );
  const wc = asInt(p.word_count ?? p.wordCount, wordCount(body));

  const existingByOutline = db
    .prepare('SELECT id, version FROM chapters WHERE outline_chapter_id = ?')
    .get(outlineChapterId) as { id: string; version: number } | undefined;

  const existingByNo = !existingByOutline
    ? (db
        .prepare(
          'SELECT id, version FROM chapters WHERE project_id = ? AND doc_id = ? AND chapter_no = ?',
        )
        .get(projectId, docId, chapterNo) as
        | { id: string; version: number }
        | undefined)
    : undefined;

  const existing = existingByOutline ?? existingByNo;

  if (existing) {
    const newVer = existing.version + 1;
    db.prepare(
      `UPDATE chapters SET doc_id=?, chapter_no=?, title=?, body=?, word_count=?,
         status=?, audit_json=?, writing_card_json=?, version=?, updated_at=datetime('now')
       WHERE id=?`,
    ).run(
      docId,
      chapterNo,
      title,
      body,
      wc,
      status,
      auditJson,
      writingCardJson,
      newVer,
      existing.id,
    );
    appendChapterRevision(db, existing.id, projectId, title, body, wc);
    return existing.id;
  }

  const id = newId(p);
  db.prepare(
    `INSERT INTO chapters (
      id, project_id, doc_id, outline_chapter_id, chapter_no, title, body,
      word_count, status, audit_json, writing_card_json, version
    ) VALUES (?,?,?,?,?,?,?,?,?,?,?,1)`,
  ).run(
    id,
    projectId,
    docId,
    outlineChapterId,
    chapterNo,
    title,
    body,
    wc,
    status,
    auditJson,
    writingCardJson,
  );
  appendChapterRevision(db, id, projectId, title, body, wc);
  return id;
}

function appendChapterRevision(
  db: Database.Database,
  chapterId: string,
  projectId: string,
  title: string,
  body: string,
  wc: number,
): void {
  const revNo =
    (
      db
        .prepare(
          'SELECT COALESCE(MAX(rev_no), 0) AS m FROM chapter_body_revisions WHERE chapter_id = ?',
        )
        .get(chapterId) as { m: number }
    ).m + 1;
  db.prepare(
    `INSERT INTO chapter_body_revisions
      (id, chapter_id, project_id, rev_no, title, body, word_count, source, note)
     VALUES (?,?,?,?,?,?,?,'agent','')`,
  ).run(uuidv4(), chapterId, projectId, revNo, title, body, wc);
}
