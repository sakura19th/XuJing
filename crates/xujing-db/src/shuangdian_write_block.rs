//! 确定性解析爽点 Agent「【本轮拟写入】…【拟写入结束】」块。
//! 白名单：outline_volume | outline_chapter | craft_shuangdian

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 多个完整拟写入块按出现顺序全部解析。
pub fn parse_shuangdian_write_block(narrative: &str) -> StateChanges {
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
        "outline_volumes" | "volume" => "outline_volume".into(),
        "outline_chapters" | "chapter" => "outline_chapter".into(),
        "crafts_shuangdian" | "shuangdian_craft" | "craft" => "craft_shuangdian".into(),
        other => other.to_string(),
    }
}

fn is_shuangdian_entity(entity: &str) -> bool {
    matches!(
        entity,
        "outline_volume" | "outline_chapter" | "craft_shuangdian"
    )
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
    let (entity_opt, mut map) = parse_kv_fields(entry);
    let entity = entity_opt?;
    if !is_shuangdian_entity(&entity) {
        return None;
    }
    let action = map
        .remove("action")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "upsert".to_string());
    let summary = summarize_entry(&entity, &map);
    Some(StateChange {
        entity,
        action,
        summary,
        payload: serde_json::Value::Object(map),
    })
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
        "outline_volume" => {
            let n = pick(&["volume_no"]).unwrap_or_else(|| "?".into());
            format!("卷{n}·爽点节点")
        }
        "outline_chapter" => {
            let n = pick(&["chapter_no"]).unwrap_or_else(|| "?".into());
            format!("第{n}章·爽点")
        }
        "craft_shuangdian" => pick(&["title", "one_liner"]).unwrap_or_else(|| "爽点技法".into()),
        _ => "爽点".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_volume_and_chapter() {
        let raw = r#"
讨论结束。
【本轮拟写入】
entity: outline_volume
volume_no: 1
shuangdian_json: ["大比碾压","残卷认主","身份回响"]

entity: outline_chapter
chapter_no: 3
shuangdian: 小胜打脸，章末加压

entity: craft_shuangdian
title: 本书爽点计划
prompt_block: 番茄密度；抑扬交替；主类型打脸≤45%
【拟写入结束】
"#;
        let sc = parse_shuangdian_write_block(raw);
        assert_eq!(sc.changes.len(), 3);
        assert_eq!(sc.changes[0].entity, "outline_volume");
        assert_eq!(sc.changes[1].entity, "outline_chapter");
        assert_eq!(sc.changes[2].entity, "craft_shuangdian");
    }

    #[test]
    fn empty_without_block() {
        let sc = parse_shuangdian_write_block("只有讨论，无拟写入");
        assert!(sc.changes.is_empty());
    }
}
