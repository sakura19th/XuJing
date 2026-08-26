//! 剧情循环技法提取：delta 池归并、effect 规范化与 merge 输入保护。

use serde_json::{json, Value};
use xujing_db::{GcEffectInput, GcVariantInput, DOMAIN_PLOT_LOOP};

/// merge 截流时每卡保留的 source_refs 条数（取最近 N 条）。
pub const MAX_SOURCE_REFS: usize = 40;

/// 从累积池中取出 `plot_loop_signals` 平铺数组（全书合并输入）；空/缺失返回空 Vec。
pub fn pool_plot_loop_signals_slice(pool: Option<&Value>) -> Vec<Value> {
    pool.and_then(|v| {
        v.get("plot_loop_signals")
            .and_then(|c| c.as_array())
            .cloned()
    })
    .unwrap_or_default()
}

/// 合并同一单元多窗 delta：以首个为基，后续窗的 `plot_loop_signals` 按 `_key` 归并进基对象。
pub fn merge_window_delta(base: &mut Value, later: &Value) {
    if !base.is_object() {
        *base = json!({"plot_loop_signals": []});
    }
    let Some(later_items) = later
        .get("plot_loop_signals")
        .and_then(|c| c.as_array())
    else {
        return;
    };
    if base
        .get("plot_loop_signals")
        .and_then(|c| c.as_array())
        .is_none()
    {
        base["plot_loop_signals"] = Value::Array(Vec::new());
    }
    let mut merged = base["plot_loop_signals"]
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
    base["plot_loop_signals"] = Value::Array(merged);
}

/// 把后续窗单个剧情循环条目归并进已存在条目。
fn merge_item_into(existing: &mut Value, incoming: &Value) {
    merge_notes_field(existing, incoming);
    for key in ["source_refs"] {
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
        "loop_cell",
        "escalation",
        "hook_renewal",
        "payoff_renewal",
        "loss_gain",
        "handoff",
        "break_cycle",
        "risk",
    ] {
        merge_string_field_prefer_longer(existing, incoming, key);
    }
    for key in ["name"] {
        merge_string_field_prefer_longer(existing, incoming, key);
    }
}

/// 字符串字段：取更长非空（与 merge_delta「更完整者优先」对齐）。
fn merge_string_field_prefer_longer(existing: &mut Value, incoming: &Value, key: &str) {
    let inc = incoming
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cur = existing
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (cur, inc) {
        (None, Some(i)) => {
            existing[key] = Value::String(i.to_string());
        }
        (Some(c), Some(i)) if i.len() > c.len() => {
            existing[key] = Value::String(i.to_string());
        }
        _ => {}
    }
}

/// 确定性注入 `plot_loop_signals[].source_refs` 的首条单元来源（仅当条目尚无可辨识来源时）。
pub fn inject_unit_no(delta: &mut Value, chapter_no: i64, token_chunk: bool) {
    let unit_label = if token_chunk {
        format!("装箱{chapter_no}")
    } else {
        format!("第{chapter_no}章")
    };
    let Some(items) = delta
        .get_mut("plot_loop_signals")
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
        item["source_refs"] = Value::Array(vec![Value::String(unit_label.clone())]);
    }
}

/// `notes` 在任务模板里是字符串，merge_delta 规则又写成数组；两种都按行去重并集。
fn merge_notes_field(existing: &mut Value, incoming: &Value) {
    let extra = notes_lines(incoming.get("notes"));
    if extra.is_empty() {
        return;
    }
    let mut lines = notes_lines(existing.get("notes"));
    for line in extra {
        if !lines.iter().any(|l| l == &line) {
            lines.push(line);
        }
    }
    existing["notes"] = Value::String(lines.join("\n"));
}

fn notes_lines(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => s
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// merge 后逐 effect 规范化：来源 notes 注入、example_anon/example 去引号。
pub fn normalize_pl_effect(effect: &mut GcEffectInput, source_title: &str) {
    let Ok(mut profile) = serde_json::from_str::<Value>(&effect.profile_json) else {
        return;
    };
    append_source_note(&mut profile, source_title);
    for key in ["example_anon", "example"] {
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
/// 字符串与数组 notes 都收成字符串，避免 merge 把数组 notes 丢来源行。
fn append_source_note(profile: &mut Value, source_title: &str) {
    let source_line = format!("来源：《{source_title}》");
    let mut lines = notes_lines(profile.get("notes"));
    if !lines.iter().any(|l| l == &source_line) {
        lines.push(source_line);
    }
    profile["notes"] = Value::String(lines.join("\n"));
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
/// `merge_book` 传入的是平铺 signal 对象；池对象则截流 `plot_loop_signals[]`。
pub fn cap_delta_source_refs(delta: &Value) -> Value {
    let mut out = delta.clone();
    cap_source_refs_array(&mut out);
    if let Some(items) = out
        .get_mut("plot_loop_signals")
        .and_then(|c| c.as_array_mut())
    {
        for item in items.iter_mut() {
            cap_source_refs_array(item);
        }
    }
    out
}

fn cap_source_refs_array(obj: &mut Value) {
    let Some(refs) = obj.get_mut("source_refs").and_then(|v| v.as_array_mut()) else {
        return;
    };
    if refs.len() > MAX_SOURCE_REFS {
        let start = refs.len() - MAX_SOURCE_REFS;
        refs.drain(0..start);
    }
}

/// 空池/merge 失败时的占位卡（生产路径不再 auto_commit，保留供测试与诊断）。
#[allow(dead_code)]
pub fn fallback_plot_loop_effect(title: &str, slug: &str, deltas: &[Value]) -> GcEffectInput {
    let profile = json!({
        "family": "",
        "loop_cell": "",
        "escalation": "",
        "hook_renewal": "",
        "payoff_renewal": "",
        "loss_gain": "",
        "handoff": "",
        "break_cycle": "",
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
        "notes": format!("提取结果为空，无剧情循环 delta 可合并（{} 条）", deltas.len()),
    });
    GcEffectInput {
        name: format!("{title}·剧情循环技法"),
        slug: slug.to_string(),
        when_to_use: "本书剧情循环节奏提示".into(),
        prompt_block: "写作时参考已提取的剧情循环技法卡（去专名代号）".into(),
        domain: DOMAIN_PLOT_LOOP.into(),
        profile_json: profile.to_string(),
        variants: vec![GcVariantInput {
            label: "骨架摘要".into(),
            structure: "待重跑合并以生成完整剧情循环卡".into(),
            ..Default::default()
        }],
    }
}
