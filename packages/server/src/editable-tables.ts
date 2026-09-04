/** Whitelist tables — same as agent.md / Rust EDITABLE_TABLES. */
export const EDITABLE_TABLES = [
  'scenes',
  'characters',
  'character_states',
  'events',
  'crafts_writing_styles',
  'crafts_shuangdian',
  'crafts_character',
  'crafts_foreshadowing',
  'crafts_outline_master',
  'crafts_outline_volume_chapter',
  'crafts_outline_beats',
  'crafts_custom',
  'outputs',
  'lore_entries',
  'chapters',
  'items',
  'item_states',
  'faction_states',
  'relationships',
  'reverse_custom',
] as const;

export type EditableTable = (typeof EDITABLE_TABLES)[number];

export function isEditableTable(table: string): boolean {
  return (EDITABLE_TABLES as readonly string[]).includes(table);
}

export function isSafeIdent(name: string): boolean {
  return (
    name.length > 0 &&
    name.length <= 64 &&
    /^[a-z0-9_]+$/.test(name)
  );
}
