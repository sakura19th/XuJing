import type Database from 'better-sqlite3';
import { z } from 'zod';
import type { ApplyContext, EntityHandler, ProposedChange } from './types.js';
import {
  asInt,
  asJsonString,
  asString,
  deleteById,
  findIdBy,
  newId,
  requireProjectId,
  upsertChapterBody,
} from './util.js';

const LooseObject = z.record(z.unknown());

function unsupportedDelete(entity: string): never {
  throw new Error(`${entity} delete requires payload.id`);
}

function applyLoreEntry(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);

  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('lore_entry');
    deleteById(db, 'lore_entries', id);
    return;
  }

  const entryType = asString(p.entry_type ?? p.type, 'background') || 'background';
  const title = asString(p.title).trim();
  if (!title) throw new Error('lore_entry requires title');
  const content = asString(p.content);
  const metaJson = asJsonString(p.meta_json ?? p.metaJson);

  const existingId =
    asString(p.id).trim() ||
    findIdBy(
      db,
      'SELECT id FROM lore_entries WHERE project_id=? AND entry_type=? AND title=? LIMIT 1',
      projectId,
      entryType,
      title,
    );

  if (existingId && change.action !== 'create') {
    db.prepare(
      `UPDATE lore_entries SET entry_type=?, title=?, content=?, meta_json=?,
         updated_at=datetime('now') WHERE id=?`,
    ).run(entryType, title, content, metaJson, existingId);
    return;
  }

  db.prepare(
    `INSERT INTO lore_entries (id, project_id, entry_type, title, content, meta_json)
     VALUES (?,?,?,?,?,?)`,
  ).run(newId(p), projectId, entryType, title, content, metaJson);
}

function applyCharacter(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);

  if (change.action === 'delete') {
    const id = asString(p.id ?? p.character_id).trim();
    if (!id) unsupportedDelete('character');
    deleteById(db, 'characters', id);
    return;
  }

  const name = asString(p.name).trim();
  let id =
    asString(p.id ?? p.character_id).trim() ||
    (name
      ? findIdBy(
          db,
          'SELECT id FROM characters WHERE project_id=? AND name=? LIMIT 1',
          projectId,
          name,
        )
      : undefined);

  const role = asString(p.role);
  const description = asString(p.description);
  const isPlaceholder = asInt(p.is_placeholder ?? p.isPlaceholder, 0);
  const voiceSamples = asString(p.voice_samples ?? p.voiceSamples);

  if (id && change.action !== 'create') {
    db.prepare(
      `UPDATE characters SET name=COALESCE(NULLIF(?, ''), name), role=?, description=?,
         is_placeholder=?, voice_samples=COALESCE(NULLIF(?, ''), voice_samples)
       WHERE id=?`,
    ).run(name, role, description, isPlaceholder, voiceSamples, id);
  } else {
    if (!name) throw new Error('character requires name');
    id = newId(p);
    db.prepare(
      `INSERT INTO characters (id, project_id, name, role, description, is_placeholder, voice_samples)
       VALUES (?,?,?,?,?,?,?)`,
    ).run(id, projectId, name, role, description, isPlaceholder, voiceSamples);
  }

  const state = asString(p.current_state ?? p.state).trim();
  if (state && id) {
    applyCharacterState(
      db,
      {
        entity: 'character_state',
        action: 'create',
        payload: {
          character_id: id,
          current_state: state,
          scene_id: p.scene_id,
          label: p.label,
          source_chapter_no: p.source_chapter_no,
          source_chapter_id: p.source_chapter_id,
        },
      },
      ctx,
    );
  }
}

function applyCharacterState(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('character_state');
    deleteById(db, 'character_states', id);
    return;
  }

  const characterId = asString(p.character_id ?? p.characterId).trim();
  if (!characterId) throw new Error('character_state requires character_id');
  const currentState = asString(p.current_state ?? p.state);
  const sceneId = asString(p.scene_id ?? p.sceneId) || null;
  const label = asString(p.label);
  const sourceChapterNo = p.source_chapter_no ?? p.sourceChapterNo;
  const sourceChapterId = asString(p.source_chapter_id ?? p.sourceChapterId) || null;
  const appearedAt = asString(p.appeared_at ?? p.appearedAt) || null;

  const maxSeq =
    (
      db
        .prepare(
          'SELECT COALESCE(MAX(seq_no), 0) AS m FROM character_states WHERE character_id=?',
        )
        .get(characterId) as { m: number }
    ).m + 1;

  const id = newId(p);
  db.prepare(
    `INSERT INTO character_states
      (id, character_id, scene_id, current_state, seq_no, label, source_chapter_no, source_chapter_id, appeared_at)
     VALUES (?,?,?,?,?,?,?,?,COALESCE(?, datetime('now')))`,
  ).run(
    id,
    characterId,
    sceneId,
    currentState,
    maxSeq,
    label,
    sourceChapterNo == null ? null : asInt(sourceChapterNo),
    sourceChapterId,
    appearedAt,
  );
  void ctx;
}

function applyRelationship(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);

  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('relationship');
    deleteById(db, 'relationships', id);
    return;
  }

  const fromId = asString(p.from_character_id ?? p.fromCharacterId).trim();
  const toId = asString(p.to_character_id ?? p.toCharacterId).trim();
  if (!fromId || !toId) {
    throw new Error('relationship requires from_character_id and to_character_id');
  }

  const id =
    asString(p.id).trim() ||
    findIdBy(
      db,
      `SELECT id FROM relationships WHERE project_id=? AND from_character_id=? AND to_character_id=?
       AND relation_type=? LIMIT 1`,
      projectId,
      fromId,
      toId,
      asString(p.relation_type ?? p.relationType),
    ) ||
    newId(p);

  const existing = db
    .prepare('SELECT id FROM relationships WHERE id=?')
    .get(id) as { id: string } | undefined;

  const fields = {
    relation_type: asString(p.relation_type ?? p.relationType),
    description: asString(p.description),
    status: asString(p.status, 'active') || 'active',
    label: asString(p.label),
    seq_no: asInt(p.seq_no ?? p.seqNo, 1),
    source_chapter_no:
      p.source_chapter_no == null && p.sourceChapterNo == null
        ? null
        : asInt(p.source_chapter_no ?? p.sourceChapterNo),
    source_chapter_id:
      asString(p.source_chapter_id ?? p.sourceChapterId) || null,
    appeared_at: asString(p.appeared_at ?? p.appearedAt) || null,
  };

  if (existing && change.action !== 'create') {
    db.prepare(
      `UPDATE relationships SET from_character_id=?, to_character_id=?, relation_type=?,
         description=?, status=?, label=?, seq_no=?, source_chapter_no=?, source_chapter_id=?,
         appeared_at=COALESCE(?, appeared_at), updated_at=datetime('now') WHERE id=?`,
    ).run(
      fromId,
      toId,
      fields.relation_type,
      fields.description,
      fields.status,
      fields.label,
      fields.seq_no,
      fields.source_chapter_no,
      fields.source_chapter_id,
      fields.appeared_at,
      id,
    );
  } else {
    db.prepare(
      `INSERT INTO relationships
        (id, project_id, from_character_id, to_character_id, relation_type, description, status,
         seq_no, label, source_chapter_no, source_chapter_id, appeared_at)
       VALUES (?,?,?,?,?,?,?,?,?,?,?,COALESCE(?, datetime('now')))`,
    ).run(
      change.action === 'create' ? newId({ ...p, id: undefined }) : id,
      projectId,
      fromId,
      toId,
      fields.relation_type,
      fields.description,
      fields.status,
      fields.seq_no,
      fields.label,
      fields.source_chapter_no,
      fields.source_chapter_id,
      fields.appeared_at,
    );
  }
}

function applyWorldbuildState(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    db.prepare('DELETE FROM worldbuild_state WHERE project_id=?').run(projectId);
    return;
  }
  const status = asString(p.status, 'in_progress') || 'in_progress';
  const progressJson = asJsonString(p.progress_json ?? p.progressJson);
  db.prepare(
    `INSERT INTO worldbuild_state (project_id, status, progress_json, updated_at)
     VALUES (?,?,?,datetime('now'))
     ON CONFLICT(project_id) DO UPDATE SET
       status=excluded.status,
       progress_json=excluded.progress_json,
       updated_at=datetime('now')`,
  ).run(projectId, status, progressJson);
}

function applyWritingState(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    db.prepare('DELETE FROM writing_state WHERE project_id=?').run(projectId);
    return;
  }
  const status = asString(p.status, 'idle') || 'idle';
  const activeDocId = asString(p.active_doc_id ?? p.activeDocId) || null;
  const currentChapterNo = asInt(p.current_chapter_no ?? p.currentChapterNo, 1);
  const currentOutlineChapterId =
    asString(p.current_outline_chapter_id ?? p.currentOutlineChapterId) || null;
  const progressJson = asJsonString(p.progress_json ?? p.progressJson);

  db.prepare(
    `INSERT INTO writing_state
      (project_id, status, active_doc_id, current_chapter_no, current_outline_chapter_id, progress_json, updated_at)
     VALUES (?,?,?,?,?,?,datetime('now'))
     ON CONFLICT(project_id) DO UPDATE SET
       status=excluded.status,
       active_doc_id=excluded.active_doc_id,
       current_chapter_no=excluded.current_chapter_no,
       current_outline_chapter_id=excluded.current_outline_chapter_id,
       progress_json=excluded.progress_json,
       updated_at=datetime('now')`,
  ).run(
    projectId,
    status,
    activeDocId,
    currentChapterNo,
    currentOutlineChapterId,
    progressJson,
  );
}

function applyChapterBody(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);

  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (id) {
      deleteById(db, 'chapters', id);
      return;
    }
    const chapterNo = asInt(p.chapter_no ?? p.chapterNo, 0);
    if (chapterNo > 0) {
      db.prepare('DELETE FROM chapters WHERE project_id=? AND chapter_no=?').run(
        projectId,
        chapterNo,
      );
      return;
    }
    throw new Error('chapter_body delete requires id or chapter_no');
  }

  upsertChapterBody(db, change, projectId, ctx.narrative);
}

function applyOutlineBeats(
  db: Database.Database,
  change: ProposedChange,
  _ctx: ApplyContext,
): void {
  const p = change.payload;
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('outline_beats');
    deleteById(db, 'outline_beats', id);
    return;
  }

  const chapterId = asString(p.chapter_id ?? p.chapterId).trim();
  if (!chapterId) throw new Error('outline_beats requires chapter_id');
  const beatNo = asInt(p.beat_no ?? p.beatNo, 0);
  if (beatNo <= 0) throw new Error('outline_beats requires beat_no');

  const existing =
    asString(p.id).trim() ||
    findIdBy(
      db,
      'SELECT id FROM outline_beats WHERE chapter_id=? AND beat_no=? LIMIT 1',
      chapterId,
      beatNo,
    );

  const fields = {
    function: asString(p.function),
    summary: asString(p.summary),
    dialogue: asString(p.dialogue),
    description_focus: asString(p.description_focus ?? p.descriptionFocus),
    pace: asString(p.pace),
    word_estimate: asString(p.word_estimate ?? p.wordEstimate),
    emotion_beat: asString(p.emotion_beat ?? p.emotionBeat),
    foreshadow_action: asString(p.foreshadow_action ?? p.foreshadowAction),
  };

  if (existing && change.action !== 'create') {
    db.prepare(
      `UPDATE outline_beats SET function=?, summary=?, dialogue=?, description_focus=?,
         pace=?, word_estimate=?, emotion_beat=?, foreshadow_action=?, updated_at=datetime('now')
       WHERE id=?`,
    ).run(
      fields.function,
      fields.summary,
      fields.dialogue,
      fields.description_focus,
      fields.pace,
      fields.word_estimate,
      fields.emotion_beat,
      fields.foreshadow_action,
      existing,
    );
  } else {
    db.prepare(
      `INSERT INTO outline_beats
        (id, chapter_id, beat_no, function, summary, dialogue, description_focus, pace,
         word_estimate, emotion_beat, foreshadow_action)
       VALUES (?,?,?,?,?,?,?,?,?,?,?)`,
    ).run(
      newId(p),
      chapterId,
      beatNo,
      fields.function,
      fields.summary,
      fields.dialogue,
      fields.description_focus,
      fields.pace,
      fields.word_estimate,
      fields.emotion_beat,
      fields.foreshadow_action,
    );
  }
}

function applyScene(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('scene');
    deleteById(db, 'scenes', id);
    return;
  }

  const name = asString(p.name).trim();
  let id =
    asString(p.id).trim() ||
    (name
      ? findIdBy(
          db,
          'SELECT id FROM scenes WHERE project_id=? AND name=? LIMIT 1',
          projectId,
          name,
        )
      : undefined);

  const description = asString(p.description);
  const sortOrder = asInt(p.sort_order ?? p.sortOrder, 0);
  const isPlaceholder = asInt(p.is_placeholder ?? p.isPlaceholder, 0);
  const atmosphere = asString(p.atmosphere);
  const time = asString(p.time);

  if (id && change.action !== 'create') {
    db.prepare(
      `UPDATE scenes SET name=COALESCE(NULLIF(?, ''), name), description=?, sort_order=?,
         is_placeholder=?, atmosphere=?, time=? WHERE id=?`,
    ).run(name, description, sortOrder, isPlaceholder, atmosphere, time, id);
  } else {
    if (!name) throw new Error('scene requires name');
    id = newId(p);
    db.prepare(
      `INSERT INTO scenes (id, project_id, name, description, sort_order, is_placeholder, atmosphere, time)
       VALUES (?,?,?,?,?,?,?,?)`,
    ).run(
      id,
      projectId,
      name,
      description,
      sortOrder,
      isPlaceholder,
      atmosphere,
      time,
    );
  }
}

function applyEvent(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('event');
    deleteById(db, 'events', id);
    return;
  }

  const description = asString(p.description) || asString(change.summary);
  if (!description) throw new Error('event requires description');
  const id = newId(p);
  db.prepare(
    `INSERT INTO events
      (id, project_id, scene_id, timestamp, description, title, event_no,
       source_chapter_no, source_chapter_id)
     VALUES (?,?,?,?,?,?,?,?,?)`,
  ).run(
    id,
    projectId,
    asString(p.scene_id ?? p.sceneId) || null,
    asString(p.timestamp),
    description,
    asString(p.title),
    asInt(p.event_no ?? p.eventNo, 0),
    p.source_chapter_no == null && p.sourceChapterNo == null
      ? null
      : asInt(p.source_chapter_no ?? p.sourceChapterNo),
    asString(p.source_chapter_id ?? p.sourceChapterId) || null,
  );
}

function applyItem(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('item');
    deleteById(db, 'items', id);
    return;
  }

  const name = asString(p.name).trim();
  let id =
    asString(p.id).trim() ||
    (name
      ? findIdBy(
          db,
          'SELECT id FROM items WHERE project_id=? AND name=? LIMIT 1',
          projectId,
          name,
        )
      : undefined);

  const itemType = asString(p.item_type ?? p.itemType);
  const description = asString(p.description);
  const ownerCharacterId =
    asString(p.owner_character_id ?? p.ownerCharacterId) || null;
  const metaJson = asJsonString(p.meta_json ?? p.metaJson);

  if (id && change.action !== 'create') {
    db.prepare(
      `UPDATE items SET name=COALESCE(NULLIF(?, ''), name), item_type=?, description=?,
         owner_character_id=?, meta_json=? WHERE id=?`,
    ).run(name, itemType, description, ownerCharacterId, metaJson, id);
  } else {
    if (!name) throw new Error('item requires name');
    id = newId(p);
    db.prepare(
      `INSERT INTO items (id, project_id, name, item_type, description, owner_character_id, meta_json)
       VALUES (?,?,?,?,?,?,?)`,
    ).run(id, projectId, name, itemType, description, ownerCharacterId, metaJson);
  }
}

function applyItemState(
  db: Database.Database,
  change: ProposedChange,
  _ctx: ApplyContext,
): void {
  const p = change.payload;
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('item_state');
    deleteById(db, 'item_states', id);
    return;
  }

  const itemId = asString(p.item_id ?? p.itemId).trim();
  if (!itemId) throw new Error('item_state requires item_id');
  const maxSeq =
    (
      db
        .prepare(
          'SELECT COALESCE(MAX(seq_no), 0) AS m FROM item_states WHERE item_id=?',
        )
        .get(itemId) as { m: number }
    ).m + 1;

  db.prepare(
    `INSERT INTO item_states
      (id, item_id, current_state, location_note, seq_no, label, source_chapter_no, source_chapter_id, appeared_at)
     VALUES (?,?,?,?,?,?,?,?,COALESCE(?, datetime('now')))`,
  ).run(
    newId(p),
    itemId,
    asString(p.current_state ?? p.state),
    asString(p.location_note ?? p.locationNote),
    maxSeq,
    asString(p.label),
    p.source_chapter_no == null && p.sourceChapterNo == null
      ? null
      : asInt(p.source_chapter_no ?? p.sourceChapterNo),
    asString(p.source_chapter_id ?? p.sourceChapterId) || null,
    asString(p.appeared_at ?? p.appearedAt) || null,
  );
}

function applyFactionState(
  db: Database.Database,
  change: ProposedChange,
  ctx: ApplyContext,
): void {
  const p = change.payload;
  const projectId = requireProjectId(p, ctx.projectId);
  if (change.action === 'delete') {
    const id = asString(p.id).trim();
    if (!id) unsupportedDelete('faction_state');
    deleteById(db, 'faction_states', id);
    return;
  }

  const maxSeq =
    (
      db
        .prepare(
          'SELECT COALESCE(MAX(seq_no), 0) AS m FROM faction_states WHERE project_id=?',
        )
        .get(projectId) as { m: number }
    ).m + 1;

  db.prepare(
    `INSERT INTO faction_states
      (id, project_id, lore_entry_id, faction_name, current_state, stance,
       seq_no, label, source_chapter_no, source_chapter_id, appeared_at)
     VALUES (?,?,?,?,?,?,?,?,?,?,COALESCE(?, datetime('now')))`,
  ).run(
    newId(p),
    projectId,
    asString(p.lore_entry_id ?? p.loreEntryId) || null,
    asString(p.faction_name ?? p.factionName),
    asString(p.current_state ?? p.state),
    asString(p.stance),
    maxSeq,
    asString(p.label),
    p.source_chapter_no == null && p.sourceChapterNo == null
      ? null
      : asInt(p.source_chapter_no ?? p.sourceChapterNo),
    asString(p.source_chapter_id ?? p.sourceChapterId) || null,
    asString(p.appeared_at ?? p.appearedAt) || null,
  );
}

function handler(
  schema: z.ZodType,
  apply: EntityHandler['apply'],
): EntityHandler {
  return { schema, apply };
}

/** Default entity registry for structured proposal write-back. */
export function createDefaultRegistry(): Map<string, EntityHandler> {
  const map = new Map<string, EntityHandler>();
  map.set('lore_entry', handler(LooseObject, applyLoreEntry));
  map.set('character', handler(LooseObject, applyCharacter));
  map.set('character_state', handler(LooseObject, applyCharacterState));
  map.set('relationship', handler(LooseObject, applyRelationship));
  map.set('worldbuild_state', handler(LooseObject, applyWorldbuildState));
  map.set('chapter_body', handler(LooseObject, applyChapterBody));
  map.set('writing_state', handler(LooseObject, applyWritingState));
  map.set('outline_beats', handler(LooseObject, applyOutlineBeats));
  map.set('scene', handler(LooseObject, applyScene));
  map.set('event', handler(LooseObject, applyEvent));
  map.set('item', handler(LooseObject, applyItem));
  map.set('item_state', handler(LooseObject, applyItemState));
  map.set('faction_state', handler(LooseObject, applyFactionState));
  return map;
}

let defaultRegistry: Map<string, EntityHandler> | undefined;

export function getEntityRegistry(): Map<string, EntityHandler> {
  if (!defaultRegistry) defaultRegistry = createDefaultRegistry();
  return defaultRegistry;
}

export function registerEntity(name: string, handlerDef: EntityHandler): void {
  getEntityRegistry().set(name, handlerDef);
}

export function listRegisteredEntities(): string[] {
  return [...getEntityRegistry().keys()].sort();
}
