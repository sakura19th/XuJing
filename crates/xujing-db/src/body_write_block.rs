//! 确定性解析正文「【本轮拟写入】…【拟写入结束】」块 → StateChange 列表。

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 从助手正文解析拟写入块。无完整起止块或无有效条目时返回空 changes。
/// 多个完整块按出现顺序全部解析。
pub fn parse_body_write_block(narrative: &str) -> StateChanges {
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
        "chapters" | "chapter" => "chapter_body".into(),
        "characters" => "character".into(),
        "character_states" => "character_state".into(),
        "items" => "item".into(),
        "item_states" => "item_state".into(),
        "faction_states" => "faction_state".into(),
        "relationships" => "relationship".into(),
        "events" => "event".into(),
        "scenes" => "scene".into(),
        "writing_states" => "writing_state".into(),
        other => other.to_string(),
    }
}

fn default_action(entity: &str) -> &'static str {
    match entity {
        "event" => "append",
        "character_state" => "upsert",
        "character" => "upsert",
        "scene" => "update_description",
        _ => "upsert",
    }
}

fn is_body_entity(entity: &str) -> bool {
    matches!(
        entity,
        "chapter_body"
            | "character"
            | "character_state"
            | "item"
            | "item_state"
            | "faction_state"
            | "relationship"
            | "event"
            | "scene"
            | "writing_state"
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

/// 多行字面量（`body: |` / `body: >`）的结束字段白名单。
/// 只有这些**顶格**字段会终止字面量；正文里的 `title:`/`---` 等一律并入 body，
/// 防止正文首行 `title: 黄昏入盘` 把 body 截断成空串（历史「正文过短」假失败）。
const LITERAL_END_KEYS: &[&str] = &[
    "entity",
    "status",
    "word_count",
    "audit_json",
    "writing_card_json",
];

fn parse_kv_fields(entry: &str) -> (Option<String>, serde_json::Map<String, serde_json::Value>) {
    let mut entity: Option<String> = None;
    let mut map = serde_json::Map::new();
    let mut current_key: Option<String> = None;
    let mut current_val = String::new();
    let mut in_literal = false;

    let flush = |key: &mut Option<String>,
                 val: &mut String,
                 map: &mut serde_json::Map<String, serde_json::Value>| {
        if let Some(k) = key.take() {
            let mut v = val.trim().to_string();
            *val = String::new();
            if k == "entity" {
                return;
            }
            if k == "action" {
                map.insert(k, serde_json::Value::String(v));
                return;
            }
            // YAML-ish `|`/`>` 仅作多行标记；残留时清空兜底
            if v == "|" || v == ">" {
                v.clear();
            }
            if matches!(
                k.as_str(),
                "chapter_no" | "word_count" | "version" | "current_chapter_no"
            ) {
                if let Ok(n) = v.parse::<i64>() {
                    map.insert(k, serde_json::json!(n));
                    return;
                }
            }
            map.insert(k, serde_json::Value::String(v));
        }
    };

    for line in entry.lines() {
        let trimmed = line.trim_end();

        if in_literal {
            let indent = trimmed.len() - trimmed.trim_start().len();
            let ender = if indent == 0 {
                split_key_value(trimmed).and_then(|(k, _)| {
                    let kl = k.to_ascii_lowercase();
                    LITERAL_END_KEYS.contains(&kl.as_str()).then_some(kl)
                })
            } else {
                None
            };
            if let Some(k) = ender {
                flush(&mut current_key, &mut current_val, &mut map);
                in_literal = false;
                let rest = split_key_value(trimmed).map(|(_, r)| r).unwrap_or("");
                if k == "entity" {
                    entity = Some(normalize_entity(rest));
                    current_key = None;
                } else {
                    current_key = Some(k);
                    current_val = rest.to_string();
                }
                continue;
            }
            if !current_val.is_empty() {
                current_val.push('\n');
            }
            current_val.push_str(trimmed.trim_start());
            continue;
        }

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
            let r = rest.trim();
            if r == "|" || r == ">" {
                in_literal = true;
                current_val.clear();
            } else {
                current_val = rest.to_string();
            }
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
    if !is_body_entity(&entity) {
        return None;
    }
    let action = map
        .remove("action")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| default_action(&entity).to_string());
    // 兼容 narrative 旧动作名
    let action = match (entity.as_str(), action.as_str()) {
        ("character_state", "update_state") => "upsert".into(),
        ("character", "update_state") => "upsert".into(),
        ("writing_state", "update_state") => "upsert".into(),
        _ => action,
    };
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
            if let Some(v) = map.get(*k) {
                let s = match v {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                if !s.is_empty() {
                    return Some(s.chars().take(48).collect());
                }
            }
        }
        None
    };
    match entity {
        "chapter_body" => {
            let no = pick(&["chapter_no"]).unwrap_or_else(|| "?".into());
            pick(&["title"])
                .map(|t| format!("第{no}章 {t}"))
                .unwrap_or_else(|| format!("第{no}章正文"))
        }
        "character" | "character_state" => {
            pick(&["name", "character_id", "current_state"]).unwrap_or_else(|| "角色状态".into())
        }
        "item" | "item_state" => {
            pick(&["name", "item_id", "current_state"]).unwrap_or_else(|| "物品".into())
        }
        "faction_state" => {
            pick(&["faction_name", "current_state"]).unwrap_or_else(|| "势力状态".into())
        }
        "relationship" => pick(&["relation_type", "description"]).unwrap_or_else(|| "关系".into()),
        "event" => pick(&["description"]).unwrap_or_else(|| "事件".into()),
        "scene" => pick(&["name", "description"]).unwrap_or_else(|| "场景".into()),
        "writing_state" => pick(&["status", "current_chapter_no"]).unwrap_or_else(|| "写作进度".into()),
        _ => entity.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_chapter_and_item() {
        let narrative = r#"确认入库。

【本轮拟写入】
条目 1
entity: chapter_body
outline_chapter_id: oc-1
chapter_no: 1
title: 夜雨
body: |
第一章正文很长很长很长很长很长很长很长很长很长很长
status: accepted
word_count: 1200

条目 2
entity: item
name: 残卷
item_type: 法宝
description: 缺页的上古残卷，边缘焦黑
owner_character_id:
meta_json: {}

条目 3
entity: item_state
name: 残卷
current_state: 主角贴身收藏，尚未认主
location_note: 内袋
【拟写入结束】
"#;
        let sc = parse_body_write_block(narrative);
        assert_eq!(sc.changes.len(), 3);
        assert_eq!(sc.changes[0].entity, "chapter_body");
        assert!(sc.changes[0].payload["body"]
            .as_str()
            .unwrap()
            .contains("第一章正文"));
        assert_eq!(sc.changes[1].entity, "item");
        assert_eq!(sc.changes[2].entity, "item_state");
    }

    #[test]
    fn no_block_empty() {
        assert!(parse_body_write_block("本轮不写入").changes.is_empty());
    }

    #[test]
    fn countdown_lines_do_not_truncate_body() {
        let narrative = r#"确认入库。

【本轮拟写入】
条目 1
entity: chapter_body
outline_chapter_id: e09d0174-7b00-4b7a-8bcc-d5a4a454d8f0
doc_id: d6d47d5e-6793-4c49-8d7b-217e06954811
chapter_no: 2
title: 倒计时
body: |
  04:50。

  沈夜把录音笔塞进口袋。

  倒计时还在跳：01:14。

  01:13。

  01:12。

  00:03。

  00:02。

  00:01。

  灯灭了。

  APP界面刷新，白底黑字：

  ```
  庇护所已失效。
  ```

  她推开门。
status: accepted
word_count: 120

条目 2
entity: character_state
name: 沈夜
current_state: 庇护所失效后离开值班室
source_chapter_no: 2
【拟写入结束】
"#;
        let sc = parse_body_write_block(narrative);
        assert_eq!(sc.changes.len(), 2);
        let body = sc.changes[0].payload["body"].as_str().unwrap();
        assert!(
            body.contains("庇护所已失效"),
            "body truncated: {body:?}"
        );
        assert!(body.contains("04:50"), "countdown lost: {body:?}");
        assert!(body.contains("01:12"), "countdown lost: {body:?}");
        assert!(!sc.changes[0].payload.as_object().unwrap().contains_key("04"));
        assert!(!sc.changes[0].payload.as_object().unwrap().contains_key("01"));
        assert!(!sc.changes[0].payload.as_object().unwrap().contains_key("00"));
        assert_eq!(
            sc.changes[0].payload["status"].as_str().unwrap(),
            "accepted"
        );
        assert_eq!(sc.changes[0].payload["word_count"].as_i64().unwrap(), 120);
    }

    #[test]
    fn prose_header_title_line_does_not_truncate_body() {
        // 采纳轮模型把整段【正文】稿（含 title 头与 --- 分隔）抄进 body 的形态：
        // body 内顶格 `title:`/`---` 不得把 body 截断成空串，否则写库报「正文过短」。
        let narrative = r#"确认入库。

【本轮拟写入】
条目 1
entity: chapter_body
outline_chapter_id: oc-1
doc_id: doc-1
chapter_no: 1
title: 黄昏入盘
body: |
  title: 黄昏入盘
  ---
  肺里全是一股焦糊的粉尘味，安全气囊的碎屑还沾在脸上。胸口沉得抬不起气，吸气只到嗓子眼。
  急救人员的喊声隔着一层水膜般朦胧传来。苏晚凭着急诊科医生的本能想要抬手，手腕和胸口却被固定带死死勒住。
status: accepted
word_count: 1500

条目 2
entity: character_state
name: 苏晚
current_state: 初次濒死首拉进入轮回盘，身处D级废弃疗养院副本
【拟写入结束】
"#;
        let sc = parse_body_write_block(narrative);
        assert_eq!(sc.changes.len(), 2);
        let ch = &sc.changes[0];
        assert_eq!(ch.entity, "chapter_body");
        let body = ch.payload["body"].as_str().unwrap();
        assert!(
            body.contains("肺里全是一股焦糊的粉尘味"),
            "body 被 title 头截断: {body:?}"
        );
        assert!(
            body.chars().count() >= 80,
            "body 应保留完整正文（库门槛 80 字）: {body:?}"
        );
        assert_eq!(
            ch.payload["title"].as_str().unwrap(),
            "黄昏入盘",
            "外层短名 title 不应被 body 内 title 覆盖"
        );
        assert_eq!(ch.payload["word_count"].as_i64().unwrap(), 1500);
        assert_eq!(sc.changes[1].entity, "character_state");
        assert_eq!(sc.changes[1].payload["name"].as_str().unwrap(), "苏晚");
    }
}
