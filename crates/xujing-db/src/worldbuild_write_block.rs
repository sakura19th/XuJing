//! 确定性解析建设定「【本轮拟写入】…【拟写入结束】」块。

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 从助手正文解析拟写入块。无完整起止块或无有效条目时返回空 changes。
/// 多个完整块按出现顺序全部解析。
pub fn parse_worldbuild_write_block(narrative: &str) -> StateChanges {
    let blocks = extract_all_write_blocks(narrative);
    if blocks.is_empty() {
        return StateChanges::default();
    }
    let mut changes = Vec::new();
    let mut warnings = Vec::new();
    for block in &blocks {
        for entry in split_entries(block) {
            match entry_to_change(&entry) {
                Ok(Some(c)) => {
                    if c.entity == "character" {
                        let (payload, mut w) =
                            crate::character_card::normalize_character_payload(&c.payload);
                        warnings.append(&mut w);
                        changes.push(StateChange { payload, ..c });
                    } else {
                        changes.push(c);
                    }
                }
                Ok(None) => {}
                Err(msg) => warnings.push(msg),
            }
        }
    }
    StateChanges { changes, warnings }
}

fn normalize_entity(raw: &str) -> String {
    let e = raw.trim().to_ascii_lowercase();
    match e.as_str() {
        "lore_entries" | "lore" => "lore_entry".into(),
        "characters" => "character".into(),
        "scenes" => "scene".into(),
        "worldbuild_states" => "worldbuild_state".into(),
        other => other.to_string(),
    }
}

fn is_worldbuild_entity(entity: &str) -> bool {
    matches!(
        entity,
        "lore_entry" | "character" | "worldbuild_state"
    )
}

fn default_action(entity: &str) -> &'static str {
    match entity {
        "worldbuild_state" => "upsert",
        "character" => "upsert",
        _ => "upsert",
    }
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
            if k == "action" {
                map.insert(k, serde_json::Value::String(v));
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

fn entry_to_change(entry: &str) -> Result<Option<StateChange>, String> {
    let (entity_opt, mut map) = parse_kv_fields(entry);
    let Some(entity) = entity_opt else {
        return Ok(None);
    };
    if !is_worldbuild_entity(&entity) {
        let hint = if entity == "scene" || entity == "scenes" {
            "开场/场面请 /agent outline".to_string()
        } else {
            "entity 不在建设定白名单（lore_entry|character|worldbuild_state）".to_string()
        };
        return Err(format!("跳过 {entity}：{hint}"));
    }
    let action = map
        .remove("action")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| default_action(&entity).to_string());
    let summary = summarize_entry(&entity, &map);
    Ok(Some(StateChange {
        entity,
        action,
        summary,
        payload: serde_json::Value::Object(map),
    }))
}

fn summarize_entry(entity: &str, map: &serde_json::Map<String, serde_json::Value>) -> String {
    let pick = |keys: &[&str]| -> Option<String> {
        for k in keys {
            if let Some(v) = map.get(*k) {
                let s = match v {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    _ => continue,
                };
                if !s.is_empty() {
                    return Some(s.chars().take(40).collect());
                }
            }
        }
        None
    };
    match entity {
        "lore_entry" => {
            let t = pick(&["title"]).unwrap_or_else(|| "设定".into());
            let et = pick(&["entry_type"]).unwrap_or_default();
            if et.is_empty() {
                t
            } else {
                format!("{et} · {t}")
            }
        }
        "character" => pick(&["name"]).unwrap_or_else(|| "角色".into()),
        "worldbuild_state" => pick(&["status"]).unwrap_or_else(|| "建设定状态".into()),
        _ => entity.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lore_and_character() {
        let n = r#"确认。

【本轮拟写入】
entity: lore_entry
entry_type: power_system
title: 灵阶
content:
九层灵阶，不可越级

entity: character
name: 艾伦
role: 主角
description: 剑客少年
【拟写入结束】
"#;
        let sc = parse_worldbuild_write_block(n);
        assert_eq!(sc.changes.len(), 2);
        assert_eq!(sc.changes[0].entity, "lore_entry");
        assert_eq!(sc.changes[1].entity, "character");
    }

    #[test]
    fn no_block_empty() {
        assert!(parse_worldbuild_write_block("讨论中").changes.is_empty());
    }
}
