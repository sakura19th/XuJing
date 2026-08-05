//! 确定性解析人物 Agent「【本轮拟写入】…【拟写入结束】」块。
//! 白名单：character | relationship

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 多个完整拟写入块按出现顺序全部解析。
pub fn parse_character_write_block(narrative: &str) -> StateChanges {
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
        "characters" => "character".into(),
        "relationships" | "relation" | "rel" => "relationship".into(),
        other => other.to_string(),
    }
}

fn is_character_entity(entity: &str) -> bool {
    matches!(entity, "character" | "relationship")
}

fn default_action(entity: &str) -> &'static str {
    match entity {
        "relationship" => "upsert",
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
    if !is_character_entity(&entity) {
        return Err(format!(
            "跳过 {entity}：entity 不在人物白名单（仅 character|relationship）"
        ));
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
            if let Some(serde_json::Value::String(s)) = map.get(*k) {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.chars().take(40).collect());
                }
            }
        }
        None
    };
    match entity {
        "character" => {
            let n = pick(&["name", "character"]).unwrap_or_else(|| "角色".into());
            let rt = pick(&["role_type"]).unwrap_or_default();
            if rt.is_empty() {
                n
            } else {
                format!("{n}（{rt}）")
            }
        }
        "relationship" => {
            let a = pick(&["from_name", "from_character", "from"]).unwrap_or_else(|| "?".into());
            let b = pick(&["to_name", "to_character", "to"]).unwrap_or_else(|| "?".into());
            let t = pick(&["relation_type"]).unwrap_or_else(|| "关系".into());
            format!("{a}→{b} · {t}")
        }
        _ => "变更".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_character_and_relationship() {
        let n = r#"
【本轮拟写入】
entity: character
name: 甲
role_type: protagonist
tag_identity: 废柴
tag_personality: 毒舌
tag_ability: 复制
appearance: 瘦高黑眼圈
core_trauma: 幼年丧母
bottom_line: 不伤无辜
primary_drive: 三年内救出父亲
description: 主角简卡足够长的描述用于测试建设定以外的人物入库路径，填充到足够字数。

entity: relationship
from_name: 甲
to_name: 乙
relation_type: 宿命对决
description: 师徒反目
status: active
label: 第1卷 · 甲→乙 · 宿命对决
【拟写入结束】
"#;
        let c = parse_character_write_block(n);
        assert_eq!(c.changes.len(), 2);
        assert_eq!(c.changes[0].entity, "character");
        assert_eq!(c.changes[1].entity, "relationship");
    }
}
