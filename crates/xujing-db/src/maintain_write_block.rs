//! 确定性解析维护线程「【本轮拟写入】…【拟写入结束】」块。

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 从助手正文解析拟写入块。无完整起止块或无有效条目时返回空 changes。
/// 多个完整块按出现顺序全部解析。
pub fn parse_maintain_write_block(narrative: &str) -> StateChanges {
    let blocks = extract_all_write_blocks(narrative);
    if blocks.is_empty() {
        return StateChanges::default();
    }
    let mut changes = Vec::new();
    for block in &blocks {
        for entry in split_entries(block) {
            if let Some(c) = entry_to_change(&entry) {
                changes.push(c);
            }
        }
    }
    StateChanges {
        changes,
        warnings: Vec::new(),
    }
}

fn normalize_entity(raw: &str) -> String {
    let e = raw.trim().to_ascii_lowercase();
    match e.as_str() {
        "lore_entries" | "lore" => "lore_entry".into(),
        "characters" => "character".into(),
        "scenes" => "scene".into(),
        "events" => "event".into(),
        "items" => "item".into(),
        "item_states" => "item_state".into(),
        "faction_states" => "faction_state".into(),
        "relationships" => "relationship".into(),
        "outline_refs" => "outline_ref".into(),
        other => other.to_string(),
    }
}

fn is_maintain_entity(entity: &str) -> bool {
    matches!(
        entity,
        "lore_entry"
            | "character"
            | "scene"
            | "event"
            | "item"
            | "item_state"
            | "faction_state"
            | "relationship"
            | "outline_ref"
    )
}

fn normalize_action(raw: &str) -> String {
    let a = raw.trim().to_ascii_lowercase();
    match a.as_str() {
        "upsert" | "patch" | "edit" => "update".into(),
        "remove" | "del" => "delete".into(),
        "combine" | "dedupe" => "merge".into(),
        other => other.to_string(),
    }
}

fn is_maintain_action(action: &str) -> bool {
    matches!(action, "update" | "delete" | "merge" | "upsert")
}

fn split_entries(block: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut current = String::new();
    for line in block.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("条目") && !trimmed.contains(':') {
            continue;
        }
        let is_entity_line = trimmed.to_ascii_lowercase().starts_with("entity:")
            || trimmed.to_ascii_lowercase().starts_with("entity：");
        if is_entity_line && !current.trim().is_empty() {
            entries.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
    }
    if !current.trim().is_empty() {
        entries.push(current);
    }
    entries
}

fn parse_kv_fields(entry: &str) -> (Option<String>, serde_json::Map<String, serde_json::Value>) {
    let mut entity: Option<String> = None;
    let mut map = serde_json::Map::new();
    let mut current_key: Option<String> = None;
    let mut current_val = String::new();

    let flush = |key: &mut Option<String>,
                 val: &mut String,
                 map: &mut serde_json::Map<String, serde_json::Value>| {
        if let Some(k) = key.take() {
            let v = val.trim().to_string();
            *val = String::new();
            if k == "entity" {
                return;
            }
            map.insert(k, serde_json::Value::String(v));
        }
    };

    for line in entry.lines() {
        let trimmed = line.trim_end();
        if let Some((key, rest)) = split_key_value(trimmed) {
            let key_l = key.to_ascii_lowercase();
            if key_l == "entity" {
                flush(&mut current_key, &mut current_val, &mut map);
                entity = Some(normalize_entity(rest));
                current_key = None;
                continue;
            }
            flush(&mut current_key, &mut current_val, &mut map);
            current_key = Some(key_l);
            current_val = rest.to_string();
        } else if current_key.is_some() {
            if !current_val.is_empty() {
                current_val.push('\n');
            }
            current_val.push_str(trimmed.trim_start());
        }
    }
    flush(&mut current_key, &mut current_val, &mut map);
    (entity, map)
}

fn entry_to_change(entry: &str) -> Option<StateChange> {
    let (entity, mut map) = parse_kv_fields(entry);
    let entity = entity?;
    if !is_maintain_entity(&entity) {
        return None;
    }
    let action_raw = map
        .remove("action")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "update".into());
    let action = normalize_action(&action_raw);
    if !is_maintain_action(&action) {
        return None;
    }
    // upsert 归一到 update（新建也走 update 路径里的 upsert 逻辑）
    let action = if action == "upsert" {
        "update".into()
    } else {
        action
    };
    let summary = summarize_entry(&entity, &action, &map);
    Some(StateChange {
        entity,
        action,
        summary,
        payload: serde_json::Value::Object(map),
    })
}

fn summarize_entry(
    entity: &str,
    action: &str,
    map: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let name = map
        .get("name")
        .or_else(|| map.get("title"))
        .or_else(|| map.get("keep_name"))
        .or_else(|| map.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    match action {
        "delete" => format!("删除 {entity} {name}"),
        "merge" => {
            let keep = map
                .get("keep_name")
                .or_else(|| map.get("keep_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let drop = map
                .get("drop_name")
                .or_else(|| map.get("drop_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            format!("合并 {entity}：保留 {keep}，丢弃 {drop}")
        }
        _ => format!("更新 {entity} {name}"),
    }
}

/// 是否含 delete/merge（提交前需打快照）。
pub fn maintain_changes_need_snapshot(changes: &StateChanges) -> bool {
    changes.changes.iter().any(|c| {
        let a = c.action.to_ascii_lowercase();
        a == "delete" || a == "merge"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_update_delete_merge() {
        let raw = r#"
说明一下。
【本轮拟写入】
entity: character
action: merge
keep_name: 林远
drop_name: 林渊

entity: lore_entry
action: delete
id: abc-1

entity: scene
action: update
name: 开场
description: 新描述
【拟写入结束】
"#;
        let sc = parse_maintain_write_block(raw);
        assert_eq!(sc.changes.len(), 3);
        assert_eq!(sc.changes[0].action, "merge");
        assert_eq!(sc.changes[1].action, "delete");
        assert_eq!(sc.changes[2].action, "update");
        assert!(maintain_changes_need_snapshot(&sc));
    }

    #[test]
    fn empty_without_block() {
        let sc = parse_maintain_write_block("只聊天不写库");
        assert!(sc.changes.is_empty());
    }
}
