//! StyleProfile → 全局文风卡（一书一卡）。

use serde_json::{json, Value};
use xujing_db::{GcEffectInput, GcVariantInput, DOMAIN_WRITING_STYLE};

use crate::writing_style::{
    infer_style_path_from_text, normalize_style_path, profile_to_writing_style_row,
};

/// 把 StyleProfile 转成一书一文风指纹卡。
pub fn profile_to_writing_style_effect(
    profile: &Value,
    source_title: &str,
    forced_slug: &str,
) -> GcEffectInput {
    let row = profile_to_writing_style_row(profile, source_title);
    let one = if row.one_liner.trim().is_empty() {
        "文风指纹".to_string()
    } else {
        row.one_liner.clone()
    };
    let style_path = normalize_style_path(&row.style_path)
        .or_else(|| infer_style_path_from_text(&row.one_liner))
        .unwrap_or_else(|| "混合型".into());
    let name = if one.starts_with("文风·") {
        format!("{source_title}·{one}")
    } else {
        format!("{source_title}·文风·{one}")
    };
    let when_to_use = format!("需要贴近「{style_path}」气质时");
    let mut profile_obj = profile.clone();
    if let Some(map) = profile_obj.as_object_mut() {
        map.insert("style_path".into(), Value::String(style_path.clone()));
        let note = format!("来源：《{source_title}》");
        let existing = map
            .get("notes")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let notes = if existing.is_empty() {
            note
        } else if existing.contains(&format!("来源：《{source_title}》")) {
            existing
        } else {
            format!("{existing}\n{note}")
        };
        map.insert("notes".into(), Value::String(notes));
    }
    let profile_json =
        serde_json::to_string_pretty(&profile_obj).unwrap_or_else(|_| row.profile_json.clone());
    let structure = format!("{style_path} · {one}");
    GcEffectInput {
        name,
        slug: forced_slug.to_string(),
        when_to_use,
        prompt_block: row.prompt_block,
        domain: DOMAIN_WRITING_STYLE.into(),
        profile_json,
        variants: vec![GcVariantInput {
            label: "文风指纹".into(),
            structure,
            source_refs: "full".into(),
            ..Default::default()
        }],
    }
}

/// 无有效 Profile 时的占位卡。
pub fn fallback_writing_style_effect(title: &str, slug: &str) -> GcEffectInput {
    let profile = json!({
        "one_liner": "待重跑提取",
        "style_path": "混合型",
        "top_dimensions": ["语言质感", "叙事节奏", "画面构建"],
        "dimensions": [],
        "do": [],
        "dont": ["照搬专名"],
        "taboos": ["禁止专名"],
        "prompt_block": "文风池为空或合并失败，请重跑 /gc run ws",
        "notes": "骨架池为空或无效，无文风可入库；请重跑提取",
    });
    profile_to_writing_style_effect(&profile, title, slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_converts_to_one_card() {
        let profile = json!({
            "one_liner": "克制短句",
            "style_path": "克制留白型",
            "prompt_block": "用短句。",
            "do": ["感官"],
            "dont": ["空泛"],
            "taboos": ["仿佛"],
        });
        let e = profile_to_writing_style_effect(&profile, "试作", "shi-zuo");
        assert_eq!(e.domain, DOMAIN_WRITING_STYLE);
        assert_eq!(e.slug, "shi-zuo");
        assert_eq!(e.variants.len(), 1);
        assert_eq!(e.variants[0].label, "文风指纹");
        assert!(e.name.contains("克制短句"));
        assert!(e.prompt_block.contains("短句"));
        assert!(e.profile_json.contains("来源：《试作》"));
    }
}
