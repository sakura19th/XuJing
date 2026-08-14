//! 确定性解析大纲「【本轮拟写入】…【拟写入结束】」块 → StateChange 列表。
//! 优先于 Phase2 LLM 提取，避免只落库 outline_doc。

use crate::write_block_common::{extract_all_write_blocks, split_key_value};
use xujing_core::{StateChange, StateChanges};

/// 从助手正文解析拟写入块。无完整起止块或无有效条目时返回空 changes。
/// 多个完整块按出现顺序全部解析。非白名单 entity 记入 warnings（不静默丢弃无提示）。
pub fn parse_outline_write_block(narrative: &str) -> StateChanges {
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
                        changes.push(StateChange {
                            payload,
                            ..c
                        });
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
        "outline_docs" => "outline_doc".into(),
        "outline_masters" => "outline_master".into(),
        "outline_volumes" => "outline_volume".into(),
        "outline_chapters" => "outline_chapter".into(),
        "outline_beats" => "outline_beat".into(),
        "outline_refs" => "outline_ref".into(),
        "outline_states" => "outline_state".into(),
        "characters" => "character".into(),
        "relationships" | "relation" | "rel" => "relationship".into(),
        "scenes" => "scene".into(),
        other => other.to_string(),
    }
}

fn default_action(entity: &str) -> &'static str {
    match entity {
        "outline_state" => "upsert",
        _ => "upsert",
    }
}

fn is_outline_entity(entity: &str) -> bool {
    matches!(
        entity,
        "outline_doc"
            | "outline_master"
            | "outline_volume"
            | "outline_chapter"
            | "outline_beat"
            | "outline_ref"
            | "outline_state"
            | "character"
            | "relationship"
            | "scene"
    )
}

/// 将块正文按 `entity:` 切成多条（每条含 entity 行及后续字段）。
fn split_entries(block: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut current = String::new();
    for line in block.lines() {
        let trimmed = line.trim();
        // 「条目 N」仅作分隔提示，可忽略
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
            // 数字字段尽量写成 Number，便于 payload_i64
            if matches!(
                k.as_str(),
                "volume_no" | "chapter_no" | "beat_no" | "version"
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

/// Ok(Some) = 有效变更；Ok(None) = 无 entity；Err = 非白名单等可展示警告。
fn entry_to_change(entry: &str) -> Result<Option<StateChange>, String> {
    let (entity_opt, mut map) = parse_kv_fields(entry);
    let Some(entity) = entity_opt else {
        return Ok(None);
    };
    if !is_outline_entity(&entity) {
        let hint = if entity == "lore_entry" || entity == "lore" || entity == "lore_entries" {
            "大纲线程不可写设定，请 /agent worldbuild".to_string()
        } else {
            format!("entity `{entity}` 不在大纲白名单")
        };
        return Err(format!("跳过 {entity}：{hint}"));
    }
    let action = map
        .remove("action")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| default_action(&entity).to_string());
    // outline_state：模板曾用 update_state，统一成 upsert（apply 层亦兼容 update_state）
    let action = if entity == "outline_state" && action == "update_state" {
        "upsert".to_string()
    } else {
        action
    };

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
                    serde_json::Value::Number(n) => n.to_string(),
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
        "outline_doc" => pick(&["title", "kind"]).unwrap_or_else(|| "大纲文档".into()),
        "outline_master" => pick(&["one_liner", "theme"]).unwrap_or_else(|| "总纲".into()),
        "outline_volume" => {
            let no = pick(&["volume_no"]).unwrap_or_else(|| "?".into());
            let title = pick(&["title"]).unwrap_or_default();
            if title.is_empty() {
                format!("第{no}卷")
            } else {
                format!("第{no}卷 {title}")
            }
        }
        "outline_chapter" => {
            let no = pick(&["chapter_no"]).unwrap_or_else(|| "?".into());
            pick(&["core_event"])
                .map(|e| format!("第{no}章 {e}"))
                .unwrap_or_else(|| format!("第{no}章"))
        }
        "outline_beat" => {
            let no = pick(&["beat_no"]).unwrap_or_else(|| "?".into());
            pick(&["summary"])
                .map(|s| format!("节拍{no} {s}"))
                .unwrap_or_else(|| format!("节拍{no}"))
        }
        "outline_ref" => pick(&["note", "ref_role"]).unwrap_or_else(|| "引用同步".into()),
        "outline_state" => pick(&["status"]).unwrap_or_else(|| "大纲状态".into()),
        "character" => pick(&["name", "character"]).unwrap_or_else(|| "角色".into()),
        "relationship" => {
            let a = pick(&["from_name", "from"]).unwrap_or_else(|| "?".into());
            let b = pick(&["to_name", "to"]).unwrap_or_else(|| "?".into());
            let t = pick(&["relation_type"]).unwrap_or_else(|| "关系".into());
            format!("{a}→{b} · {t}")
        }
        "scene" => pick(&["name"]).unwrap_or_else(|| "场景".into()),
        _ => entity.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_master_and_volume() {
        let narrative = r#"确认入库。

【本轮拟写入】
条目 1
entity: outline_master
doc_id: doc-1
one_liner: 少年逆天改命踏上修仙之路最终揭开身世真相
theme: 成长与牺牲：以个人自由对抗宿命枷锁
conflict_primary: 个人自由意志与宿命枷锁的对抗贯穿全书始终
conflict_secondary_json: [{"name":"师门派系","summary":"内斗消耗","relation_to_primary":"放大外部压迫"}]
conflict_internal: 想要平凡却不得不卷入大势
conflict_interpersonal: 师门期望与挚友立场撕裂
conflict_external: 魔族入侵与宗门内斗交织
ending_type: 开放
ending_detail: 主角守住人间但失去半生记忆，留下再启之门
development_arc: 从废柴觉醒到宗门立足再到决战封印，最终以牺牲换取人间安宁
structure_json: [{"stage_no":1,"title":"觉醒","summary":"废柴觉醒误入禁地得残卷"},{"stage_no":2,"title":"立足","summary":"宗门大比崭露头角"},{"stage_no":3,"title":"决战","summary":"决战魔渊放弃力量封印裂隙"}]
hard_rules_excerpt: 不可随意穿越位面；灵力守恒

条目 2
entity: outline_volume
doc_id: doc-1
volume_no: 1
title: 废柴崛起
word_target: 30万
theme: 底层觉醒与第一次选择
role_in_book: 开篇定调，立人设与金手指规则
core_conflict: 底层弟子如何在宗门倾轧中活下来并掌握残卷秘密
stage_goal: 完成筑基并拿到进入秘境的资格
theme_note: 对应「个人自由」的第一层觉醒
cast_json: [{"name":"少年","role":"主角","arc_in_volume":"从自弃到握权"}]
development_arc: 杂役区求生→残卷认主→内门立足
structure_json: [{"stage_no":1,"title":"求生","summary":"杂役区求生"},{"stage_no":2,"title":"认主","summary":"残卷认主"}]
map_change: 从外围杂役区扩展到内门峰
shuangdian_json: ["大比碾压","残卷认主"]
foreshadow_json: ["残卷缺页","魔渊异动"]
status: draft
【拟写入结束】
"#;
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 2);
        assert_eq!(sc.changes[0].entity, "outline_master");
        assert_eq!(sc.changes[0].action, "upsert");
        assert_eq!(
            sc.changes[0].payload["one_liner"].as_str().unwrap(),
            "少年逆天改命踏上修仙之路最终揭开身世真相"
        );
        assert!(sc.changes[0]
            .payload["conflict_primary"]
            .as_str()
            .unwrap()
            .contains("宿命"));
        assert!(sc.changes[0]
            .payload["structure_json"]
            .as_str()
            .unwrap()
            .contains("觉醒"));
        assert_eq!(sc.changes[1].entity, "outline_volume");
        assert_eq!(sc.changes[1].payload["volume_no"], 1);
        assert_eq!(sc.changes[1].payload["title"], "废柴崛起");
        assert_eq!(sc.changes[1].payload["theme"], "底层觉醒与第一次选择");
    }

    #[test]
    fn no_block_returns_empty() {
        let sc = parse_outline_write_block("只是讨论，本轮不写入。");
        assert!(sc.changes.is_empty());
    }

    #[test]
    fn incomplete_block_returns_empty() {
        let sc = parse_outline_write_block("【本轮拟写入】\nentity: outline_doc\ntitle: x");
        assert!(sc.changes.is_empty());
    }

    #[test]
    fn plural_entity_alias() {
        let narrative = "【本轮拟写入】\nentity: outline_docs\nkind: full\ntitle: 测试大纲文档标题足够长\nroute: event_driven\nplatform: 番茄\n【拟写入结束】";
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        assert_eq!(sc.changes[0].entity, "outline_doc");
    }

    #[test]
    fn outline_state_update_state_normalized() {
        let narrative = "【本轮拟写入】\nentity: outline_state\naction: update_state\nstatus: reviewing\n【拟写入结束】";
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        assert_eq!(sc.changes[0].action, "upsert");
        assert_eq!(sc.changes[0].payload["status"], "reviewing");
    }

    #[test]
    fn multiline_field() {
        let narrative = r#"【本轮拟写入】
entity: outline_master
one_liner: 一句话主线要足够长才能通过后续 body guard 检查啊
theme: 主旨立意公式也需要足够长度才不算过短内容
ending_detail: 结局说明同样要写得足够丰满详细完整
conflict_primary: 主要矛盾描述需要超过四十个汉字左右才算合格长度
development_arc: 发展脉络描述同样需要足够字数才能通过后续校验门闩
structure_json:
[{"stage_no":1,"title":"启程","summary":"第一段要点第一行"},{"stage_no":2,"title":"升级","summary":"第二段"}]
conflict_internal: 内心矛盾描述需要超过四十个汉字左右才算合格长度
conflict_interpersonal: 人际矛盾描述同样需要足够字数才能通过校验
conflict_external: 外部矛盾描述也要写得足够长才行啊朋友们
【拟写入结束】"#;
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        let sj = sc.changes[0].payload["structure_json"].as_str().unwrap();
        assert!(sj.contains("启程"));
        assert!(sj.contains("第一行"));
    }

    #[test]
    fn parses_multiple_complete_blocks() {
        let narrative = r#"确认。

【本轮拟写入】
entity: outline_volume
doc_id: doc-1
volume_no: 1
title: 卷一标题
core_conflict: 冲突A需要足够长的描述文字才能算合格内容啊朋友们继续写
stage_goal: 目标A需要足够长的描述文字才能算合格内容啊朋友们继续写
【拟写入结束】

【本轮拟写入】
entity: outline_volume
doc_id: doc-1
volume_no: 2
title: 卷二标题
core_conflict: 冲突B需要足够长的描述文字才能算合格内容啊朋友们继续写
stage_goal: 目标B需要足够长的描述文字才能算合格内容啊朋友们继续写
【拟写入结束】
"#;
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 2);
        assert_eq!(sc.changes[0].payload["title"], "卷一标题");
        assert_eq!(sc.changes[1].payload["title"], "卷二标题");
    }

    #[test]
    fn drops_lore_with_warning_and_aliases_character() {
        let narrative = "【本轮拟写入】\n\
entity: outline_volume\n\
volume_no: 1\n\
title: 试作卷\n\
core_conflict: 主角在本卷必须面对足够长的核心冲突描述以通过守卫。\n\
stage_goal: 达到阶段性目标且描述足够长。\n\
entity: lore_entry\n\
entry_type: world_rule\n\
title: 新人福利\n\
content: 首次征召会有恍惚激发。\n\
entity: character\n\
name: 甲\n\
type: major_support\n\
appearance: 高个子\n\
【拟写入结束】";
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 2);
        assert!(sc.changes.iter().any(|c| c.entity == "outline_volume"));
        assert!(sc.changes.iter().any(|c| c.entity == "character"));
        assert!(!sc.changes.iter().any(|c| c.entity == "lore_entry"));
        assert!(sc.warnings.iter().any(|w| w.contains("lore_entry")));
        let ch = sc.changes.iter().find(|c| c.entity == "character").unwrap();
        assert_eq!(
            ch.payload.get("role_type").and_then(|v| v.as_str()),
            Some("major_support")
        );
    }

    #[test]
    fn parse_opening_scene() {
        let narrative = "【本轮拟写入】\n\
entity: scene\n\
name: 开场·夜雨码头\n\
description: 地点：滨海码头货仓区。时间：雨夜。初始处境：主角刚丢了工。激励事件：收到匿名纸条约见。\n\
【拟写入结束】";
        let sc = parse_outline_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        assert_eq!(sc.changes[0].entity, "scene");
        assert_eq!(
            sc.changes[0].payload.get("name").and_then(|v| v.as_str()),
            Some("开场·夜雨码头")
        );
        assert!(sc
            .changes[0]
            .payload
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("激励事件"));
    }
}
