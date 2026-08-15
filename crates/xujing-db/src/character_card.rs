//! 人物卡字段：从 payload 部分更新、摘要展示。

use crate::schema_card::CHARACTER_FIELD_ALIASES;
use serde_json::{Map, Value};

/// characters 表人物卡加列（不含 id/project_id/name/role/description/is_placeholder/sort_order）。
pub const CARD_TEXT_COLUMNS: &[&str] = &[
    "role_type",
    "age_span",
    "surface_identity",
    "hidden_identity",
    "tag_identity",
    "tag_personality",
    "tag_ability",
    "contrast_surface",
    "contrast_truth",
    "contrast_reveal",
    "core_trauma",
    "bottom_line",
    "growth_arc",
    "primary_drive",
    "secondary_drive",
    "function_type",
    "antagonist_level",
    "core_threat",
    "appearance",
    "voice_catchphrase",
    "voice_samples",
    "signature_gesture",
    "signature_prop",
    "image_notes",
    "family_background",
    "emotional_ties",
    "bond_with_protagonist",
    "debut_note",
    "exit_note",
    "card_json",
];

/// 应用字段别名；返回规范化后的 payload，以及未识别键的警告。
pub fn normalize_character_payload(payload: &Value) -> (Value, Vec<String>) {
    let Some(obj) = payload.as_object() else {
        return (payload.clone(), Vec::new());
    };
    let mut out = Map::new();
    let mut warnings = Vec::new();
    let alias_sources: Vec<&str> = CHARACTER_FIELD_ALIASES.iter().map(|(a, _)| *a).collect();

    for (k, v) in obj {
        let key = k.as_str();
        if key == "action" || key == "status" {
            continue;
        }
        if key == "race" {
            if !obj.contains_key("tag_identity") && !out.contains_key("tag_identity") {
                if let Some(s) = v.as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    out.insert("tag_identity".into(), Value::String(s.to_string()));
                }
            }
            continue;
        }
        let canon = CHARACTER_FIELD_ALIASES
            .iter()
            .find(|(a, _)| *a == key)
            .map(|(_, b)| *b)
            .unwrap_or(key);

        let is_base = matches!(canon, "name" | "role" | "description");
        let is_card = CARD_TEXT_COLUMNS.contains(&canon);
        let is_alias_src = alias_sources.contains(&key);
        if !is_base && !is_card && !is_alias_src && key != "character" {
            warnings.push(format!("character 未知字段 `{key}` 已忽略"));
            continue;
        }
        if canon != key && (out.contains_key(canon) || obj.contains_key(canon)) {
            continue;
        }
        out.insert(canon.to_string(), v.clone());
    }
    (Value::Object(out), warnings)
}

/// 从 JSON payload 取字符串字段（空串视为未提供）。
pub fn payload_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

/// reusable：true/1/"1"/"true" → Some(true)；false/0 → Some(false)；缺省 → None。
pub fn payload_reusable(payload: &Value) -> Option<bool> {
    match payload.get("reusable") {
        None => None,
        Some(v) if v.is_null() => None,
        Some(v) if v.as_bool() == Some(true) => Some(true),
        Some(v) if v.as_bool() == Some(false) => Some(false),
        Some(v) if v.as_i64() == Some(1) => Some(true),
        Some(v) if v.as_i64() == Some(0) => Some(false),
        Some(v) => match v.as_str().map(|s| s.trim().to_ascii_lowercase()) {
            Some(s) if s == "1" || s == "true" || s == "yes" => Some(true),
            Some(s) if s == "0" || s == "false" || s == "no" => Some(false),
            _ => None,
        },
    }
}

/// 建设定简卡：description 够长，或关键加列组合够实质内容。
pub fn character_body_substantial(payload: &Value, min_chars: usize) -> Result<(), String> {
    let (normalized, _) = normalize_character_payload(payload);
    let desc = normalized
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let desc_n = desc.chars().filter(|c| !c.is_whitespace()).count();
    if desc_n >= min_chars {
        return Ok(());
    }
    let mut parts = String::new();
    for k in [
        "tag_identity",
        "tag_personality",
        "tag_ability",
        "appearance",
        "core_trauma",
        "bottom_line",
        "primary_drive",
        "core_threat",
        "growth_arc",
    ] {
        if let Some(s) = payload_str(&normalized, k) {
            parts.push_str(s);
        }
    }
    let n = parts.chars().filter(|c| !c.is_whitespace()).count();
    if n >= min_chars {
        return Ok(());
    }
    Err(format!(
        "character 正文过短（description 有效 {desc_n} 字，卡字段合计 {n} 字，至少 {min_chars} 字），已跳过以免一句话入库"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn substantial_via_card_fields() {
        let p = json!({
            "name": "甲",
            "role_type": "protagonist",
            "tag_identity": "废柴穿越者",
            "tag_personality": "懒散毒舌却心思缜密",
            "tag_ability": "复制术但每次使用都有代价",
            "appearance": "瘦高、常年黑眼圈、左手戴铜镯，走路时肩膀微微塌着",
            "core_trauma": "十岁时亲眼目睹母亲被仇人杀害，从此不轻易信任任何人，睡觉也握着武器",
            "bottom_line": "绝不伤害无辜，也不出卖同伴",
            "primary_drive": "三年内达到斗皇境界救出被囚禁的父亲"
        });
        assert!(character_body_substantial(&p, 80).is_ok());
    }

    #[test]
    fn reusable_parse() {
        assert_eq!(payload_reusable(&json!({"reusable": true})), Some(true));
        assert_eq!(payload_reusable(&json!({"reusable": 0})), Some(false));
        assert_eq!(payload_reusable(&json!({})), None);
    }

    #[test]
    fn aliases_map_type_and_drive() {
        let (n, w) = normalize_character_payload(&json!({
            "name": "克雷",
            "type": "major_support",
            "core_drive": "活下去",
            "ability": "硬质化",
            "trauma_mother_theme": "被背叛",
            "arc_volume1": "建立信任",
            "memory_anchor": "停顿两秒",
            "bogus_field": "x"
        }));
        assert_eq!(payload_str(&n, "role_type"), Some("major_support"));
        assert_eq!(payload_str(&n, "primary_drive"), Some("活下去"));
        assert_eq!(payload_str(&n, "tag_ability"), Some("硬质化"));
        assert_eq!(payload_str(&n, "core_trauma"), Some("被背叛"));
        assert_eq!(payload_str(&n, "growth_arc"), Some("建立信任"));
        assert_eq!(payload_str(&n, "voice_catchphrase"), Some("停顿两秒"));
        assert!(w.iter().any(|s| s.contains("bogus_field")));
    }
}
