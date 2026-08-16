//! 伏笔技法提取：delta 池归并、effect 规范化与 merge 输入保护。

use serde_json::{json, Value};
use xujing_db::{GcEffectInput, GcVariantInput, DOMAIN_FORESHADOWING};

/// merge 截流时每卡保留的 source_refs 条数（取最近 N 条）。
pub const MAX_SOURCE_REFS: usize = 40;

/// 从累积池中取出 `foreshadow_signals` 平铺数组（全书合并输入）；空/缺失返回空 Vec。
pub fn pool_foreshadow_signals_slice(pool: Option<&Value>) -> Vec<Value> {
    pool.and_then(|v| {
        v.get("foreshadow_signals")
            .and_then(|c| c.as_array())
            .cloned()
    })
    .unwrap_or_default()
}

/// 合并同一单元多窗 delta：以首个为基，后续窗的 `foreshadow_signals` 按 `_key` 归并进基对象。
pub fn merge_window_delta(base: &mut Value, later: &Value) {
    if !base.is_object() {
        *base = json!({"foreshadow_signals": []});
    }
    let Some(later_items) = later
        .get("foreshadow_signals")
        .and_then(|c| c.as_array())
    else {
        return;
    };
    if base
        .get("foreshadow_signals")
        .and_then(|c| c.as_array())
        .is_none()
    {
        base["foreshadow_signals"] = Value::Array(Vec::new());
    }
    let mut merged = base["foreshadow_signals"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for item in later_items {
        let key = item.get("_key").and_then(|k| k.as_str()).unwrap_or("");
        if !key.is_empty() {
            if let Some(existing) = merged.iter_mut().find(|c| {
                c.get("_key").and_then(|k| k.as_str()).unwrap_or("") == key
            }) {
                merge_item_into(existing, item);
                continue;
            }
        }
        merged.push(item.clone());
    }
    base["foreshadow_signals"] = Value::Array(merged);
}

/// 把后续窗单个伏笔条目归并进已存在条目。
fn merge_item_into(existing: &mut Value, incoming: &Value) {
    for key in ["notes", "source_refs"] {
        if let Some(add) = incoming.get(key).and_then(|v| v.as_array()) {
            if existing.get(key).is_none() {
                existing[key] = Value::Array(Vec::new());
            }
            if let Some(dst) = existing.get_mut(key).and_then(|v| v.as_array_mut()) {
                for s in add {
                    let text = s.as_str().unwrap_or_default();
                    if !text.is_empty() && !dst.iter().any(|x| x.as_str() == Some(text)) {
                        dst.push(s.clone());
                    }
                }
            }
        }
    }
    for key in ["do", "dont", "taboos"] {
        if let Some(add) = incoming.get(key).and_then(|v| v.as_array()) {
            if existing.get(key).is_none() {
                existing[key] = Value::Array(Vec::new());
            }
            if let Some(dst) = existing.get_mut(key).and_then(|v| v.as_array_mut()) {
                for s in add {
                    let text = s.as_str().unwrap_or_default();
                    if !text.is_empty() && !dst.iter().any(|x| x.as_str() == Some(text)) {
                        dst.push(s.clone());
                    }
                }
            }
        }
    }
    for key in [
        "when_to_use",
        "carrier",
        "visibility",
        "span",
        "plant",
        "echo",
        "payoff",
        "setup",
        "delay",
        "release",
        "risk",
    ] {
        if existing.get(key).is_none() || existing.get(key).map(|v| v.is_null()).unwrap_or(false) {
            if let Some(v) = incoming.get(key) {
                if !v.is_null() {
                    existing[key] = v.clone();
                }
            }
        } else if let Some(sub) = incoming.get(key).and_then(|v| v.as_object()) {
            if let Some(dst) = existing.get_mut(key).and_then(|v| v.as_object_mut()) {
                for (k, v) in sub {
                    dst.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }
    for key in ["name"] {
        if existing.get(key).is_none()
            || existing
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
        {
            if let Some(v) = incoming.get(key) {
                existing[key] = v.clone();
            }
        }
    }
}

/// 确定性注入 `foreshadow_signals[].source_refs` 的首条单元来源（仅当条目尚无可辨识来源时）。
pub fn inject_unit_no(delta: &mut Value, chapter_no: i64, token_chunk: bool) {
    let unit_label = if token_chunk {
        format!("装箱{chapter_no}")
    } else {
        chapter_no.to_string()
    };
    let Some(items) = delta
        .get_mut("foreshadow_signals")
        .and_then(|c| c.as_array_mut())
    else {
        return;
    };
    for item in items.iter_mut() {
        let has_source = item
            .get("source_refs")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        if has_source {
            continue;
        }
        if item.get("source_refs").is_none() {
            item["source_refs"] = Value::Array(vec![Value::String(unit_label.clone())]);
        }
    }
}

/// merge 后逐 effect 规范化：来源 notes 注入、example_anon/example 去引号。
pub fn normalize_fh_effect(effect: &mut GcEffectInput, source_title: &str) {
    let Ok(mut profile) = serde_json::from_str::<Value>(&effect.profile_json) else {
        return;
    };
    append_source_note(&mut profile, source_title);
    for key in ["example_anon", "example", "release_example"] {
        if let Some(q) = profile.get(key).and_then(|v| v.as_str()) {
            profile[key] = Value::String(strip_matching_quotes(q));
        }
    }
    for variant in &mut effect.variants {
        if !variant.example_anon.is_empty() {
            variant.example_anon = strip_matching_quotes(&variant.example_anon);
        }
    }
    effect.profile_json = profile.to_string();
}

/// 确定性追加 `来源：《title》` 行到 profile_json.notes；已有同行则跳过，多行用 \n 分隔。
fn append_source_note(profile: &mut Value, source_title: &str) {
    let source_line = format!("来源：《{source_title}》");
    match profile.get_mut("notes") {
        Some(notes) => {
            if let Some(text) = notes.as_str() {
                if text.lines().any(|l| l.trim() == source_line) {
                    return;
                }
                let merged = if text.trim().is_empty() {
                    source_line
                } else {
                    format!("{}\n{}", text.trim_end(), source_line)
                };
                *notes = Value::String(merged);
            }
        }
        None => {
            profile["notes"] = Value::String(source_line);
        }
    }
}

/// 仅当字符串整体被配对引号包裹时去掉首尾引号（ASCII 双引/单引与中文引号）。
fn strip_matching_quotes(raw: &str) -> String {
    let chars: Vec<char> = raw.trim().chars().collect();
    if chars.len() < 2 {
        return chars.into_iter().collect();
    }
    let (first, last) = (chars[0], chars[chars.len() - 1]);
    let paired = match (first, last) {
        ('"', '"') | ('\'', '\'') | ('“', '”') | ('‘', '’') => true,
        _ => false,
    };
    if !paired {
        return chars.into_iter().collect();
    }
    chars[1..chars.len() - 1]
        .iter()
        .collect::<String>()
        .trim()
        .to_string()
}

/// merge 输入保护：每卡 `source_refs` 只保留最近 MAX_SOURCE_REFS 条（避免超长）。
pub fn cap_delta_source_refs(delta: &Value) -> Value {
    let mut out = delta.clone();
    let Some(items) = out
        .get_mut("foreshadow_signals")
        .and_then(|c| c.as_array_mut())
    else {
        return out;
    };
    for item in items.iter_mut() {
        let Some(refs) = item.get_mut("source_refs").and_then(|v| v.as_array_mut()) else {
            continue;
        };
        if refs.len() > MAX_SOURCE_REFS {
            let start = refs.len() - MAX_SOURCE_REFS;
            refs.drain(0..start);
        }
    }
    out
}

pub fn fallback_foreshadowing_effect(title: &str, slug: &str, deltas: &[Value]) -> GcEffectInput {
    let profile = json!({
        "family": "",
        "carrier": "",
        "visibility": "",
        "span": "",
        "plant": null,
        "echo": null,
        "payoff": null,
        "setup": null,
        "delay": null,
        "release": null,
        "reader_need": "",
        "trigger": null,
        "aftermath": null,
        "replacable": null,
        "uncopyable": null,
        "genres": null,
        "risk": null,
        "do": [],
        "dont": [],
        "taboos": [],
        "notes": format!("提取结果为空，无伏笔 delta 可合并（{} 条）", deltas.len()),
    });
    GcEffectInput {
        name: format!("{title}·伏笔技法"),
        slug: slug.to_string(),
        when_to_use: "本书伏笔节奏提示".into(),
        prompt_block: "写作时参考已提取的伏笔技法卡（去专名代号）".into(),
        domain: DOMAIN_FORESHADOWING.into(),
        profile_json: profile.to_string(),
        variants: vec![GcVariantInput {
            label: "骨架摘要".into(),
            structure: "待重跑合并以生成完整伏笔卡".into(),
            ..Default::default()
        }],
    }
}
