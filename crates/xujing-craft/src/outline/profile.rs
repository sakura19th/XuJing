//! profile
use super::*;


pub fn profile_to_craft_row(
    kind: CraftExtractKind,
    profile: &Value,
    source_path: &str,
) -> CraftProfileRow {
    let one = profile
        .get("one_liner")
        .and_then(|v| v.as_str())
        .unwrap_or(kind.label())
        .to_string();
    let style_path = profile
        .get("style_path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut prompt_block = profile
        .get("prompt_block")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if prompt_block.trim().is_empty() {
        prompt_block = format!(
            "【{}技法】{}\n路径：{}\n按档案结构参数写大纲，禁止专名照搬。",
            kind.label(),
            one,
            style_path
        );
    }
    let title = if one.is_empty() {
        format!("{}·{}", kind.label(), Path::new(source_path).file_name().and_then(|s| s.to_str()).unwrap_or("未命名"))
    } else {
        format!("{}·{}", kind.label(), one)
    };
    CraftProfileRow {
        title,
        source_path: source_path.to_string(),
        one_liner: one,
        style_path,
        prompt_block,
        profile_json: serde_json::to_string_pretty(profile).unwrap_or_else(|_| "{}".into()),
        ..Default::default()
    }
}

pub fn required_profile_keys(kind: CraftExtractKind) -> &'static [&'static str] {
    match kind {
        CraftExtractKind::OutlineMaster => &[
            "core",
            "route",
            "conflicts",
            "structure_patterns",
            "cast_distribution",
            "plot_type_mix",
            "callback_foreshadow_policy",
            "prompt_block",
        ],
        CraftExtractKind::OutlineVolumeChapter => &[
            "volume_rules",
            "chapter_card_rules",
            "unit_cycle_10",
            "emotion_curve",
            "cast_appearance",
            "callback_frequency",
            "plot_type_ratios",
            "prompt_block",
        ],
        CraftExtractKind::OutlineBeats => &[
            "beats_per_chapter",
            "beat_functions",
            "qichengzhuanhe_in_chapter",
            "fields",
            "cast_on_beat",
            "callback_on_beat",
            "pace_mix",
            "information_fidelity",
            "prompt_block",
        ],
        CraftExtractKind::Character => &[
            "role_norms",
            "tag_contrast_rules",
            "three_dimension_model",
            "relationship_modes",
            "tension_patterns",
            "collapse_detection",
            "growth_arcs",
            "quota_limits",
            "memory_anchors",
            "support_archetypes",
            "trait_stability",
            "prompt_block",
        ],
        CraftExtractKind::Shuangdian => &[
            "dimensions",
            "density_rules",
            "rhythm_patterns",
            "type_mix",
            "expect_hooks",
            "opening_rules",
            "advanced_gates",
            "platform_targets",
            "prompt_block",
        ],
        _ => &[],
    }
}

pub fn missing_required_keys(kind: CraftExtractKind, profile: &Value) -> Vec<String> {
    let Some(obj) = profile.as_object() else {
        return required_profile_keys(kind)
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    };
    required_profile_keys(kind)
        .iter()
        .filter(|k| {
            match obj.get(**k) {
                None => true,
                Some(Value::Null) => true,
                Some(Value::String(s)) => s.trim().is_empty(),
                Some(Value::Object(o)) => o.is_empty(),
                Some(Value::Array(a)) => a.is_empty(),
                _ => false,
            }
        })
        .map(|s| (*s).to_string())
        .collect()
}

pub(super) fn enrich_missing_keys(kind: CraftExtractKind, profile: &mut Value) {
    let Some(obj) = profile.as_object_mut() else {
        return;
    };
    for k in required_profile_keys(kind) {
        if !obj.contains_key(*k) {
            let default = match (*k, kind) {
                ("support_archetypes", CraftExtractKind::Character) => {
                    default_support_archetypes()
                }
                ("trait_stability", CraftExtractKind::Character) => default_trait_stability(),
                ("density_rules", CraftExtractKind::Shuangdian) => default_shuangdian_density(),
                ("platform_targets", CraftExtractKind::Shuangdian) => {
                    default_shuangdian_platforms()
                }
                _ => json!({}),
            };
            obj.insert((*k).into(), default);
        }
    }
    if kind == CraftExtractKind::Character {
        if obj
            .get("support_archetypes")
            .and_then(|v| v.as_array())
            .map(|a| a.is_empty())
            .unwrap_or(true)
        {
            obj.insert("support_archetypes".into(), default_support_archetypes());
        }
        let trait_empty = match obj.get("trait_stability") {
            None | Some(Value::Null) => true,
            Some(Value::Object(o)) => o.is_empty(),
            _ => false,
        };
        if trait_empty {
            obj.insert("trait_stability".into(), default_trait_stability());
        }
    }
    if kind == CraftExtractKind::Shuangdian {
        let dens_empty = match obj.get("density_rules") {
            None | Some(Value::Null) => true,
            Some(Value::Object(o)) => o.is_empty(),
            _ => false,
        };
        if dens_empty {
            obj.insert("density_rules".into(), default_shuangdian_density());
        }
        let plat_empty = match obj.get("platform_targets") {
            None | Some(Value::Null) => true,
            Some(Value::Object(o)) => o.is_empty(),
            _ => false,
        };
        if plat_empty {
            obj.insert("platform_targets".into(), default_shuangdian_platforms());
        }
    }
    if !obj.contains_key("do") {
        obj.insert("do".into(), json!([]));
    }
    if !obj.contains_key("dont") {
        obj.insert("dont".into(), json!([]));
    }
    if !obj.contains_key("taboos") {
        obj.insert("taboos".into(), json!(["禁止专名", "禁止复述具体剧情梗"]));
    }
    if obj.get("prompt_block").and_then(|v| v.as_str()).unwrap_or("").trim().is_empty() {
        let one = obj
            .get("one_liner")
            .and_then(|v| v.as_str())
            .unwrap_or(kind.label());
        let block = if kind == CraftExtractKind::Character {
            format!(
                "按{}结构参数推进；去专名；选配角按类型槽补齐属性与作用；立卡区分固定层与可变层（可变须有触发）；{}",
                kind.label(),
                one
            )
        } else if kind == CraftExtractKind::Shuangdian {
            format!(
                "按{}结构参数推进；去专名；对齐平台密度与抑扬；类型交替与避雷；{}",
                kind.label(),
                one
            )
        } else {
            format!("按{}结构参数推进；去专名；{}", kind.label(), one)
        };
        obj.insert("prompt_block".into(), json!(block));
    }
}

pub(super) fn default_support_archetypes() -> Value {
    json!([
        {
            "type": "信息型",
            "attributes": ["知情差", "可被追问"],
            "function": "推进主线信息",
            "when_to_appear": "主线缺关键信息时",
            "do": [],
            "dont": ["无功能闲聊"]
        },
        {
            "type": "压力型",
            "attributes": ["资源/权力优势", "可加压"],
            "function": "制造外部压力",
            "when_to_appear": "需抬升冲突时",
            "do": [],
            "dont": ["无代价碾压"]
        },
        {
            "type": "羁绊型",
            "attributes": ["可信任或可背叛", "情感锚"],
            "function": "绑定主角情感成本",
            "when_to_appear": "需抬情感赌注时",
            "do": [],
            "dont": ["无代价牺牲"]
        },
        {
            "type": "对照型",
            "attributes": ["镜像反差", "可对照弧光"],
            "function": "映衬主角选择",
            "when_to_appear": "需强化主题对照时",
            "do": [],
            "dont": ["抢主角戏"]
        }
    ])
}

pub(super) fn default_trait_stability() -> Value {
    json!({
        "fixed": {
            "fields": ["核心驱动力本质", "底线禁忌", "关键创伤母题", "识别性记忆锚点类别"],
            "rules": ["一经立住不得无触发事件就改写", "改写须有明确代价/回收"],
            "do": [],
            "dont": ["无铺垫改底线", "遗忘已立记忆锚点"]
        },
        "mutable": {
            "fields": ["能力等级/资源", "立场与阵营归属", "关系亲疏", "表面人设/伪装层", "阶段性目标"],
            "rules": ["变化须有触发事件", "变化前后须可对照"],
            "do": [],
            "dont": ["无触发的性格突变", "能力无代价飞跃"]
        },
        "transition": {
            "require_trigger": true,
            "notes": ["固定层可被加压后显影，但不得被静默替换"]
        }
    })
}

pub(super) fn fallback_profile(kind: CraftExtractKind, partials: &[Value]) -> Value {
    let one = partials
        .first()
        .and_then(|p| p.get("one_liner"))
        .and_then(|v| v.as_str())
        .unwrap_or(kind.label())
        .to_string();
    let mut v = json!({
        "one_liner": one,
        "style_path": kind.label(),
        "do": ["按结构参数写"],
        "dont": ["照搬专名"],
        "taboos": ["禁止专名", "禁止具体剧情梗"],
        "prompt_block": format!("【{}】按可复用结构参数写。", kind.label()),
    });
    if kind == CraftExtractKind::Character {
        v["prompt_block"] = json!(
            "【人物塑造】按角色类型必填要素写人物卡；重要配角与主角须强联系；选配角按类型槽（信息/压力/羁绊/对照等）补齐属性与作用，禁止无功能路人；立卡区分固定层与可变层，可变层变化须有触发；反派破坏力大于邪恶值且不洗白；每卷重要新增≤8；成长须有触发事件；记忆锚点外貌/口头禅/小动作择一强化。"
        );
        v["support_archetypes"] = default_support_archetypes();
        v["trait_stability"] = default_trait_stability();
    }
    if kind == CraftExtractKind::Shuangdian {
        v["prompt_block"] = json!(
            "【爽点】对齐平台密度带；章末钩子必填；抑够再扬；主爽点类型不过半；同类型连续≤3；连续≥3章无爽点标黄；开篇300字内冲突；内求型爽点≥20%；禁止降智反派与纯光环兑现。"
        );
        v["density_rules"] = default_shuangdian_density();
        v["platform_targets"] = default_shuangdian_platforms();
    }
    enrich_missing_keys(kind, &mut v);
    v
}

pub(super) fn default_shuangdian_density() -> Value {
    json!({
        "per_1k_chars": "2.5-4.0",
        "small_mid_big": "5:2:1",
        "vacuum_chapters": "连续≥3章过低=黄灯",
        "overload_chapters": "连续≥3章过密=麻木",
        "notes": []
    })
}

pub(super) fn default_shuangdian_platforms() -> Value {
    json!({
        "fanqie": {"first_cheat": "≤800字", "first_shuang": "≤1000-1500字", "per_shuang_chars": "1500-2000"},
        "qidian": {"first_cheat": "≤1500字", "first_shuang": "≤3000字", "per_shuang_chars": "2500-3500"},
        "notes": []
    })
}
