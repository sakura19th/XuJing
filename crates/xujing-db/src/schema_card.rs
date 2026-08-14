//! 按 Agent 线程生成可写 entity / 字段卡片（注入 system prompt；供 db_query scope=schema）。

use crate::character_card::CARD_TEXT_COLUMNS;
use crate::web_edit::editable_columns;

/// 人物卡常用别名（拟写入键 → 库列）。
pub const CHARACTER_FIELD_ALIASES: &[(&str, &str)] = &[
    ("type", "role_type"),
    ("core_drive", "primary_drive"),
    ("drive", "primary_drive"),
    ("trauma_mother_theme", "core_trauma"),
    ("trauma", "core_trauma"),
    ("ability", "tag_ability"),
    ("arc_volume1", "growth_arc"),
    ("arc", "growth_arc"),
    ("memory_anchor", "voice_catchphrase"),
    ("voice", "voice_catchphrase"),
    ("relation_to_protagonist", "bond_with_protagonist"),
    ("character", "name"),
];

/// 本线程允许写入的 entity 列表。
pub fn agent_writable_entities(agent_id: &str) -> &'static [&'static str] {
    match agent_id {
        "worldbuild" | "lore" => &[
            "lore_entry",
            "character",
            "worldbuild_state",
        ],
        "outline" => &[
            "outline_doc",
            "outline_master",
            "outline_volume",
            "outline_chapter",
            "outline_beat",
            "outline_ref",
            "outline_state",
            "character",
            "relationship",
            "scene",
        ],
        "character" => &["character", "relationship"],
        "polish" => &["chapter_body"],
        "body" | "drive" | "main" => &[
            "chapter_body",
            "character",
            "character_state",
            "item",
            "item_state",
            "faction_state",
            "relationship",
            "event",
            "scene",
            "writing_state",
        ],
        "maintain" => &[
            "lore_entry",
            "character",
            "scene",
            "event",
            "item",
            "item_state",
            "faction_state",
            "relationship",
            "outline_ref",
        ],
        "shuangdian" => &["outline_volume", "outline_chapter", "craft_shuangdian"],
        "editor" => &[
            "lore_entry",
            "character",
            "scene",
            "worldbuild_state",
            "outline_doc",
            "outline_master",
            "outline_volume",
            "outline_chapter",
            "outline_beat",
            "outline_ref",
            "outline_state",
            "relationship",
            "chapter_body",
            "character_state",
            "item",
            "item_state",
            "faction_state",
            "event",
            "writing_state",
            "craft_shuangdian",
        ],
        _ => &[],
    }
}

fn entity_to_table(entity: &str) -> Option<&'static str> {
    match entity {
        "lore_entry" => Some("lore_entries"),
        "character" => Some("characters"),
        "scene" => Some("scenes"),
        "event" => Some("events"),
        "item" => Some("items"),
        "item_state" => Some("item_states"),
        "faction_state" => Some("faction_states"),
        "relationship" => Some("relationships"),
        "character_state" => Some("character_states"),
        "outline_doc" => Some("outline_docs"),
        "outline_master" => Some("outline_master"),
        "outline_volume" => Some("outline_volumes"),
        "outline_chapter" => Some("outline_chapters"),
        "outline_beat" => Some("outline_beats"),
        "outline_ref" => Some("outline_refs"),
        "outline_state" => Some("outline_state"),
        "worldbuild_state" => Some("worldbuild_state"),
        "writing_state" => Some("writing_state"),
        "chapter_body" | "chapters" => Some("chapters"),
        "craft_shuangdian" => Some("crafts_shuangdian"),
        _ => None,
    }
}

fn fields_for_entity(entity: &str) -> Vec<&'static str> {
    match entity {
        "character" => {
            let mut v = vec!["name", "role", "description"];
            v.extend_from_slice(CARD_TEXT_COLUMNS);
            v
        }
        "lore_entry" => vec!["entry_type", "title", "content", "meta_json"],
        "relationship" => vec![
            "from_name",
            "to_name",
            "from_character_id",
            "to_character_id",
            "relation_type",
            "description",
            "status",
            "label",
        ],
        "chapter_body" => vec!["chapter_no", "title", "body", "outline_chapter_id", "doc_id"],
        "outline_doc" => vec![
            "kind",
            "title",
            "status",
            "scope_json",
            "route",
            "platform",
            "word_target",
            "user_notes",
            "premise_snapshot",
            "summary",
            "version",
            "parent_doc_id",
        ],
        "outline_master" => vec![
            "doc_id",
            "one_liner",
            "theme",
            "conflict_primary",
            "conflict_secondary_json",
            "conflict_internal",
            "conflict_interpersonal",
            "conflict_external",
            "ending_type",
            "ending_detail",
            "development_arc",
            "structure_json",
            "hard_rules_excerpt",
            "meta_json",
        ],
        "outline_volume" => vec![
            "doc_id",
            "volume_no",
            "title",
            "word_target",
            "core_conflict",
            "stage_goal",
            "theme",
            "theme_note",
            "role_in_book",
            "cast_json",
            "development_arc",
            "structure_json",
            "map_change",
            "shuangdian_json",
            "foreshadow_json",
            "faction_ref_ids_json",
            "geo_ref_ids_json",
            "status",
            "meta_json",
        ],
        "outline_chapter" => vec![
            "doc_id",
            "volume_id",
            "volume_no",
            "chapter_no",
            "title",
            "core_event",
            "emotion_arc",
            "ending_hook",
            "conflict_type",
            "shuangdian",
            "plot_enrichment",
            "cast_ids_json",
            "lore_ref_ids_json",
            "causal_from_prev",
            "status",
        ],
        "outline_beat" => vec![
            "chapter_id",
            "beat_no",
            "function",
            "summary",
            "dialogue",
            "description_focus",
            "pace",
            "word_estimate",
            "emotion_beat",
            "foreshadow_action",
        ],
        "outline_ref" => vec![
            "doc_id",
            "outline_entity",
            "outline_row_id",
            "source_table",
            "source_id",
            "ref_role",
            "source_hash",
            "conflict_status",
            "note",
        ],
        "outline_state" => vec!["status", "active_doc_id", "progress_json"],
        "worldbuild_state" => vec!["status", "progress_json"],
        "writing_state" => vec![
            "status",
            "current_chapter_no",
            "current_outline_chapter_id",
            "progress_json",
        ],
        "scene" => vec!["name", "description", "sort_order"],
        "event" => vec![
            "title",
            "description",
            "scene_id",
            "timestamp",
            "event_no",
            "source_chapter_no",
        ],
        // 拟写入用人读定位键；勿只暴露库列 character_id/item_id
        "character_state" => vec![
            "name",
            "current_state",
            "label",
            "scene_id",
            "source_chapter_no",
            "source_chapter_id",
        ],
        "item_state" => vec![
            "name",
            "current_state",
            "location_note",
            "label",
            "source_chapter_no",
            "source_chapter_id",
        ],
        "faction_state" => vec![
            "faction_name",
            "current_state",
            "stance",
            "label",
            "lore_entry_id",
            "source_chapter_no",
        ],
        other => {
            if let Some(table) = entity_to_table(other) {
                if let Some(cols) = editable_columns(table) {
                    return cols
                        .iter()
                        .copied()
                        .filter(|c| {
                            *c != "project_id"
                                && *c != "id"
                                && *c != "created_at"
                                && *c != "updated_at"
                        })
                        .collect();
                }
            }
            Vec::new()
        }
    }
}

fn entity_notes(agent_id: &str, entity: &str) -> &'static str {
    match (agent_id, entity) {
        (_, "character") => {
            "必填语义：name；简卡建议 role_type + tag_identity/tag_personality/tag_ability + appearance + core_trauma/bottom_line/primary_drive"
        }
        (_, "lore_entry") => {
            "必填：entry_type(premise|power_system|world_rule|society|geography|faction|conflict_seed|background|timeline)、title、content"
        }
        ("outline", "outline_volume") => {
            "方向级：volume_no、title、theme、core_conflict、stage_goal；其余可选；非空长字段约≥15字"
        }
        ("outline", "outline_master") => {
            "方向级：one_liner、theme、ending_detail、conflict_primary、development_arc、hard_rules_excerpt；structure_json 可选短骨架；禁止再写 act1–3"
        }
        ("outline", "outline_chapter") => {
            "方向级必填：chapter_no、title短名、core_event一句；emotion_arc/ending_hook 等可选；plot_enrichment 存剧情/丰富占比 JSON 字符串（可选，空则正文用全局兜底规则）"
        }
        ("outline", "outline_beat") => {
            "定位键：chapter_id 可省略（须为库中已存在章节 UUID，禁止 ch15 这类占位符）；省略/无效时系统按 doc_id + chapter_no 解析目标章节，务必同时给出两者"
        }
        ("outline", _) if entity.starts_with("outline_") => "字段名须与库一致；doc_id 缺省用 active_doc；细纲可选默认不推",
        ("body" | "drive" | "main", "chapter_body") => "title 短名必填非空；body 为正文",
        ("polish", "chapter_body") => {
            "title 短名必填；body 为润色后全文；outline_chapter_id 可省略（按 chapter_no 补全）；禁止世界增量 entity"
        }
        (_, "character_state") => {
            "必填 name（已有角色名）；禁止只写 character_id；写库兼容 character_id/id 别名"
        }
        (_, "item_state") => {
            "必填 name（已有物品名）；写库兼容 item_id 别名"
        }
        (_, "faction_state") => {
            "必填 faction_name（或 name）；定位优先势力名"
        }
        _ => "",
    }
}

/// 注入系统提示的紧凑 schema 卡片。
pub fn schema_card_for_agent(agent_id: &str) -> String {
    let entities = agent_writable_entities(agent_id);
    if entities.is_empty() {
        return "（本线程无拟写入 entity；只读查询可用 db_query。）".into();
    }
    let mut out = String::from("【本线程可写 entity / 字段】（以本卡片为准；不确定时用 db_query scope=schema）\n");
    for ent in entities {
        let fields = fields_for_entity(ent);
        let note = entity_notes(agent_id, ent);
        out.push_str(&format!("· {ent}：{}\n", fields.join(", ")));
        if !note.is_empty() {
            out.push_str(&format!("  注：{note}\n"));
        }
    }
    if agent_id == "outline" {
        out.push_str(
            "· 禁止 entity：lore_entry（设定补丁请 /agent worldbuild）。开场用 scene（地点/时间/初始处境/激励事件）；角色用 character；关系用 relationship。\n",
        );
    }
    if matches!(agent_id, "worldbuild" | "lore") {
        out.push_str(
            "· 禁止 entity：scene（开场/场面请 /agent outline）；地理用 lore_entry entry_type=geography。\n",
        );
    }
    if matches!(agent_id, "outline" | "character" | "worldbuild" | "lore" | "body" | "drive" | "main") {
        out.push_str("· 人物字段别名：type→role_type；core_drive→primary_drive；trauma/trauma_mother_theme→core_trauma；ability→tag_ability；arc/arc_volume1→growth_arc；memory_anchor→voice_catchphrase。\n");
    }
    if matches!(agent_id, "body" | "drive" | "main" | "editor" | "maintain") {
        out.push_str(
            "· 状态定位别名：character_state 优先 name（兼容 character_id/id）；item_state 优先 name（兼容 item_id）；faction_state 优先 faction_name；relationship 优先 from_name/to_name。\n",
        );
    }
    out.push_str("· 写库流程：先 db_query 核对已有内容/字段，确认后仅用【本轮拟写入】块；勿自称已入库。\n");
    out
}

/// db_query scope=schema / schema_all 用的文本。
pub fn schema_query_text(agent_id: &str, entity_filter: Option<&str>) -> String {
    let entities = agent_writable_entities(agent_id);
    if let Some(raw) = entity_filter {
        let e = raw.trim().to_ascii_lowercase();
        let e = match e.as_str() {
            "lore" | "lore_entries" => "lore_entry".to_string(),
            "characters" => "character".to_string(),
            "scenes" => "scene".to_string(),
            other => other.to_string(),
        };
        if !entities.iter().any(|x| *x == e) {
            return format!(
                "调用了 db_query · schema：entity `{e}` 不在本线程（{agent_id}）可写白名单。可写：{}",
                entities.join(", ")
            );
        }
        let fields = fields_for_entity(&e);
        let note = entity_notes(agent_id, &e);
        let mut s = format!(
            "调用了 db_query · schema（{e}）：\n字段：{}\n",
            fields.join(", ")
        );
        if !note.is_empty() {
            s.push_str(&format!("注：{note}\n"));
        }
        if e == "character" {
            s.push_str("别名：");
            for (a, b) in CHARACTER_FIELD_ALIASES {
                s.push_str(&format!("{a}→{b}; "));
            }
            s.push('\n');
        }
        return s;
    }
    format!(
        "调用了 db_query · schema_all（{agent_id}）：\n{}",
        schema_card_for_agent(agent_id)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_excludes_lore() {
        let ents = agent_writable_entities("outline");
        assert!(!ents.contains(&"lore_entry"));
        assert!(ents.contains(&"outline_volume"));
        assert!(ents.contains(&"scene"));
        let card = schema_card_for_agent("outline");
        assert!(card.contains("禁止 entity：lore_entry"));
    }

    #[test]
    fn worldbuild_has_lore() {
        assert!(agent_writable_entities("worldbuild").contains(&"lore_entry"));
        assert!(!agent_writable_entities("worldbuild").contains(&"scene"));
    }

    #[test]
    fn schema_query_filters_entity() {
        let t = schema_query_text("character", Some("character"));
        assert!(t.contains("role_type"));
        let bad = schema_query_text("outline", Some("lore_entry"));
        assert!(bad.contains("不在本线程"));
    }

    #[test]
    fn body_schema_prefers_name_for_character_state() {
        let card = schema_card_for_agent("body");
        assert!(card.contains("character_state：name"));
        assert!(card.contains("必填 name（已有角色名）"));
        assert!(card.contains("状态定位别名"));
        assert!(!card.contains("character_state：character_id"));
    }
}
