//! Editor 统一拟写入：按块内 domain/entity 分域解析后合并。

use crate::write_block_common::{
    extract_all_write_blocks, WRITE_BLOCK_END, WRITE_BLOCK_START,
};
use crate::{
    parse_body_write_block, parse_character_write_block, parse_maintain_write_block,
    parse_outline_write_block, parse_shuangdian_write_block, parse_worldbuild_write_block,
};
use xujing_core::StateChanges;

/// 多个完整拟写入块按出现顺序解析并合并（跨域）。
pub fn parse_editor_write_block(narrative: &str) -> StateChanges {
    let blocks = extract_all_write_blocks(narrative);
    if blocks.is_empty() {
        return StateChanges::default();
    }
    let mut changes = Vec::new();
    let mut warnings = Vec::new();
    for block in &blocks {
        let prepared = match normalize_editor_block(block) {
            Ok(b) => b,
            Err(w) => {
                warnings.push(w);
                continue;
            }
        };
        let domain = peek_block_domain(&prepared);
        let wrapped = format!("{WRITE_BLOCK_START}\n{prepared}\n{WRITE_BLOCK_END}");
        let sc = match domain {
            EditorDomain::Character => parse_character_write_block(&wrapped),
            EditorDomain::Outline => parse_outline_write_block(&wrapped),
            EditorDomain::Body => parse_body_write_block(&wrapped),
            EditorDomain::Worldbuild => parse_worldbuild_write_block(&wrapped),
            EditorDomain::Maintain => parse_maintain_write_block(&wrapped),
            EditorDomain::Shuangdian => parse_shuangdian_write_block(&wrapped),
            EditorDomain::Unknown => {
                warnings.push(format!(
                    "无法判定拟写入域，已跳过块：{}",
                    prepared.chars().take(40).collect::<String>()
                ));
                StateChanges::default()
            }
        };
        changes.extend(sc.changes);
        warnings.extend(sc.warnings);
    }
    StateChanges { changes, warnings }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorDomain {
    Character,
    Outline,
    Body,
    Worldbuild,
    Maintain,
    Shuangdian,
    Unknown,
}

/// 缺 entity 时确定性补全；已有 entity 原样。无法判定则 Err(warning)。
fn normalize_editor_block(block: &str) -> Result<String, String> {
    if block_has_entity_line(block) {
        return Ok(block.to_string());
    }

    let mut inject_entity: Option<String> = None;
    let mut inject_title: Option<String> = None;

    if let Some((ent, title)) = infer_entity_from_heading(block) {
        inject_entity = Some(ent);
        inject_title = title;
    }

    if inject_entity.is_none() {
        inject_entity = infer_entity_from_domain_fields(block);
    }

    let Some(entity) = inject_entity else {
        return Err(format!(
            "块缺少 entity:，已跳过：{}",
            block.chars().take(40).collect::<String>()
        ));
    };

    let mut out = String::new();
    out.push_str("entity: ");
    out.push_str(&entity);
    out.push('\n');
    out.push_str("action: upsert\n");
    if let Some(title) = inject_title {
        if !block_has_field(block, "title") {
            out.push_str("title: ");
            out.push_str(&title);
            out.push('\n');
        }
    }
    out.push_str(block);
    Ok(out)
}

fn block_has_entity_line(block: &str) -> bool {
    for line in block.lines() {
        let t = line.trim().to_ascii_lowercase();
        if t.starts_with("entity:") || t.starts_with("entity：") {
            return true;
        }
    }
    false
}

fn block_has_field(block: &str, field: &str) -> bool {
    let prefix_en = format!("{field}:");
    let prefix_zh = format!("{field}：");
    for line in block.lines() {
        let t = line.trim().to_ascii_lowercase();
        if t.starts_with(&prefix_en) || t.starts_with(&prefix_zh) {
            return true;
        }
    }
    false
}

fn block_has_any_field(block: &str, fields: &[&str]) -> bool {
    fields.iter().any(|f| block_has_field(block, f))
}

/// 从「修订 lore_entry「标题」」等标题行抽出实体。
fn infer_entity_from_heading(block: &str) -> Option<(String, Option<String>)> {
    const ENTITIES: &[&str] = &[
        "craft_shuangdian",
        "outline_chapter",
        "outline_volume",
        "outline_master",
        "outline_state",
        "outline_beat",
        "outline_ref",
        "outline_doc",
        "worldbuild_state",
        "character_state",
        "writing_state",
        "faction_state",
        "chapter_body",
        "lore_entry",
        "relationship",
        "character",
        "scene",
        "event",
        "item_state",
        "item",
    ];

    for line in block.lines() {
        let mut s = line.trim();
        // 去掉 markdown 加粗 / 标题标记
        while s.starts_with('*') {
            s = s.trim_start_matches('*').trim();
        }
        while s.ends_with('*') {
            s = s.trim_end_matches('*').trim();
        }
        if let Some(rest) = s.strip_prefix('#') {
            s = rest.trim();
        }
        let lower = s.to_ascii_lowercase();
        // 去掉常见动词前缀
        let body = lower
            .strip_prefix("修订")
            .or_else(|| lower.strip_prefix("新建"))
            .or_else(|| lower.strip_prefix("更新"))
            .or_else(|| lower.strip_prefix("修改"))
            .or_else(|| lower.strip_prefix("写入"))
            .map(|r| r.trim_start_matches(|c: char| c == ' ' || c == '·' || c == '-' || c == '—'))
            .unwrap_or(lower.as_str());

        for ent in ENTITIES {
            if let Some(after) = body.strip_prefix(ent) {
                let after = after.trim_start();
                let title = extract_quoted_title(after).or_else(|| extract_quoted_title(s));
                return Some(((*ent).to_string(), title));
            }
        }
    }
    None
}

fn extract_quoted_title(s: &str) -> Option<String> {
    for (open, close) in [('「', '」'), ('『', '』'), ('"', '"'), ('\'', '\'')] {
        if let Some(start) = s.find(open) {
            let rest = &s[start + open.len_utf8()..];
            if let Some(end) = rest.find(close) {
                let t = rest[..end].trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
    }
    None
}

fn infer_entity_from_domain_fields(block: &str) -> Option<String> {
    let domain = peek_explicit_domain(block);
    match domain {
        Some(EditorDomain::Worldbuild) => {
            if block_has_any_field(block, &["entry_type", "title", "content"]) {
                Some("lore_entry".into())
            } else if block_has_field(block, "name") && block_has_field(block, "description") {
                Some("scene".into())
            } else {
                None
            }
        }
        Some(EditorDomain::Outline) => {
            if block_has_field(block, "chapter_no") {
                Some("outline_chapter".into())
            } else if block_has_any_field(block, &["one_liner", "theme", "conflict_internal"]) {
                Some("outline_master".into())
            } else if block_has_field(block, "volume_no") {
                Some("outline_volume".into())
            } else if block_has_any_field(block, &["kind", "scope_json", "status"]) {
                Some("outline_doc".into())
            } else {
                None
            }
        }
        Some(EditorDomain::Character) => {
            if block_has_any_field(block, &["from_character_id", "to_character_id", "from_name"]) {
                Some("relationship".into())
            } else if block_has_any_field(block, &["name", "role_type"]) {
                Some("character".into())
            } else {
                None
            }
        }
        Some(EditorDomain::Body) => {
            if block_has_any_field(block, &["chapter_no", "body"]) {
                Some("chapter_body".into())
            } else {
                None
            }
        }
        Some(EditorDomain::Shuangdian) => {
            if block_has_any_field(block, &["prompt_block", "name"]) {
                Some("craft_shuangdian".into())
            } else if block_has_field(block, "chapter_no") {
                Some("outline_chapter".into())
            } else if block_has_field(block, "volume_no") {
                Some("outline_volume".into())
            } else {
                None
            }
        }
        Some(EditorDomain::Maintain) => None,
        Some(EditorDomain::Unknown) | None => {
            // 无 domain 时仍可按字段猜
            if block_has_any_field(block, &["entry_type", "content"])
                && block_has_field(block, "title")
            {
                Some("lore_entry".into())
            } else if block_has_field(block, "chapter_no")
                && block_has_any_field(block, &["core_event", "emotion_arc", "ending_hook"])
            {
                Some("outline_chapter".into())
            } else if block_has_any_field(block, &["from_character_id", "to_character_id"]) {
                Some("relationship".into())
            } else {
                None
            }
        }
    }
}

fn peek_explicit_domain(block: &str) -> Option<EditorDomain> {
    for line in block.lines() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        let val = if let Some(rest) = lower.strip_prefix("domain:") {
            rest.trim()
        } else if let Some(rest) = lower.strip_prefix("domain：") {
            rest.trim()
        } else if let Some(rest) = lower.strip_prefix("agent:") {
            rest.trim()
        } else if let Some(rest) = lower.strip_prefix("agent：") {
            rest.trim()
        } else {
            continue;
        };
        return Some(domain_from_name(val));
    }
    None
}

fn peek_block_domain(block: &str) -> EditorDomain {
    // 显式 domain: / agent: 优先
    if let Some(d) = peek_explicit_domain(block) {
        if d != EditorDomain::Unknown {
            return d;
        }
    }

    let mut first_entity = None;
    let mut first_action = None;
    for line in block.lines() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if first_entity.is_none() {
            if let Some(rest) = lower.strip_prefix("entity:") {
                first_entity = Some(normalize_peek_entity(rest.trim()));
            } else if let Some(rest) = lower.strip_prefix("entity：") {
                first_entity = Some(normalize_peek_entity(rest.trim()));
            }
        }
        if first_action.is_none() {
            if let Some(rest) = lower.strip_prefix("action:") {
                first_action = Some(rest.trim().to_string());
            } else if let Some(rest) = lower.strip_prefix("action：") {
                first_action = Some(rest.trim().to_string());
            }
        }
        if first_entity.is_some() && first_action.is_some() {
            break;
        }
    }

    let entity = first_entity.as_deref().unwrap_or("");
    let action = first_action.as_deref().unwrap_or("");

    if matches!(action, "delete" | "merge") {
        return EditorDomain::Maintain;
    }

    // 爽点：专属 craft，或卷/章块内含爽点字段
    if entity == "craft_shuangdian"
        || ((entity == "outline_volume" || entity == "outline_chapter")
            && block_has_shuangdian_hint(block))
    {
        return EditorDomain::Shuangdian;
    }

    match entity {
        "character" | "relationship" => EditorDomain::Character,
        "outline_doc" | "outline_master" | "outline_volume" | "outline_chapter"
        | "outline_beat" | "outline_ref" | "outline_state" => EditorDomain::Outline,
        "chapter_body" | "character_state" | "writing_state" | "event" | "item"
        | "item_state" | "faction_state" => EditorDomain::Body,
        "worldbuild_state" => EditorDomain::Worldbuild,
        "lore_entry" | "scene" => EditorDomain::Worldbuild,
        _ => EditorDomain::Unknown,
    }
}

fn domain_from_name(name: &str) -> EditorDomain {
    match name.trim().to_ascii_lowercase().as_str() {
        "character" | "char" => EditorDomain::Character,
        "outline" => EditorDomain::Outline,
        "body" | "main" | "write" => EditorDomain::Body,
        "worldbuild" | "wb" | "lore" => EditorDomain::Worldbuild,
        "maintain" => EditorDomain::Maintain,
        "shuangdian" | "sd" => EditorDomain::Shuangdian,
        _ => EditorDomain::Unknown,
    }
}

fn normalize_peek_entity(raw: &str) -> String {
    let e = raw.trim().to_ascii_lowercase();
    match e.as_str() {
        "characters" => "character".into(),
        "relationships" | "relation" | "rel" => "relationship".into(),
        "chapters" | "chapter" => "chapter_body".into(),
        "lore_entries" | "lore" => "lore_entry".into(),
        "scenes" => "scene".into(),
        "events" => "event".into(),
        "items" => "item".into(),
        "item_states" => "item_state".into(),
        "faction_states" => "faction_state".into(),
        "character_states" => "character_state".into(),
        "writing_states" => "writing_state".into(),
        "worldbuild_states" => "worldbuild_state".into(),
        "outline_docs" => "outline_doc".into(),
        "outline_masters" => "outline_master".into(),
        "outline_volumes" | "volume" => "outline_volume".into(),
        "outline_chapters" => "outline_chapter".into(),
        "outline_beats" => "outline_beat".into(),
        "outline_refs" => "outline_ref".into(),
        "outline_states" => "outline_state".into(),
        "crafts_shuangdian" | "shuangdian_craft" | "craft" => "craft_shuangdian".into(),
        other => other.to_string(),
    }
}

fn block_has_shuangdian_hint(block: &str) -> bool {
    let lower = block.to_ascii_lowercase();
    lower.contains("shuangdian")
        || lower.contains("爽点")
        || lower.contains("shuangdian_json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_character_and_body_blocks() {
        let narrative = r#"
【本轮拟写入】
domain: character
entity: character
name: 甲
role_type: protagonist
tag_identity: 身份
tag_personality: 性格
tag_ability: 能力
tag_goal: 目标
【拟写入结束】

【本轮拟写入】
domain: body
entity: chapter_body
chapter_no: 1
title: 开篇
body: 这是足够长的正文内容用于通过解析校验一二三四五六七八九十。
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert!(
            sc.changes.iter().any(|c| c.entity == "character"),
            "expected character: {:?}",
            sc
        );
        assert!(
            sc.changes.iter().any(|c| c.entity == "chapter_body"),
            "expected chapter_body: {:?}",
            sc
        );
    }

    #[test]
    fn domain_override_shuangdian() {
        let narrative = r#"
【本轮拟写入】
domain: shuangdian
entity: craft_shuangdian
name: 测试爽点技法
prompt_block: 简述
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert!(
            !sc.warnings.iter().any(|w| w.contains("无法判定")),
            "{:?}",
            sc.warnings
        );
    }

    #[test]
    fn delete_action_routes_maintain() {
        let narrative = r#"
【本轮拟写入】
entity: lore_entry
action: delete
id: lore-1
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        assert_eq!(sc.changes[0].entity, "lore_entry");
        assert_eq!(sc.changes[0].action, "delete");
    }

    #[test]
    fn t10_style_heading_infers_lore_entry() {
        let narrative = r#"
【本轮拟写入】
domain: worldbuild

**修订 lore_entry「镜子规则（副本#7719）」**

entry_type: world_rule
title: 镜子规则（副本#7719）
content: |
## 镜子规则

破解奖励：精神韧性微幅提升。
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert!(
            sc.changes.iter().any(|c| c.entity == "lore_entry"),
            "expected lore_entry from heading heuristic: {:?}",
            sc
        );
        assert!(
            !sc.warnings.iter().any(|w| w.contains("缺少 entity")),
            "{:?}",
            sc.warnings
        );
    }

    #[test]
    fn missing_entity_warns_and_skips() {
        let narrative = r#"
【本轮拟写入】
domain: worldbuild
这只是一段说明，没有任何字段。
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert!(sc.changes.is_empty(), "{:?}", sc);
        assert!(
            sc.warnings.iter().any(|w| w.contains("缺少 entity")),
            "{:?}",
            sc.warnings
        );
    }

    #[test]
    fn domain_fields_infer_relationship() {
        let narrative = r#"
【本轮拟写入】
domain: character
from_character_id: aaa-bbb
to_character_id: ccc-ddd
label: 第1卷 · 甲→乙 · 协作
【拟写入结束】
"#;
        let sc = parse_editor_write_block(narrative);
        assert!(
            sc.changes.iter().any(|c| c.entity == "relationship"),
            "expected relationship: {:?}",
            sc
        );
    }
}
