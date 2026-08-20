//! profile
use super::*;


pub(super) fn pick_sample_chapter(chapters: &[ChapterSpan], seed_key: &str) -> (String, String) {
    if chapters.is_empty() {
        return ("（无章）".into(), String::new());
    }
    // 跳过开篇与首尾约 10%
    let titled: Vec<&ChapterSpan> = chapters
        .iter()
        .filter(|c| c.title.starts_with('第'))
        .collect();
    let pool = if titled.len() >= 5 {
        let n = titled.len();
        let lo = (n as f64 * 0.1) as usize;
        let hi = ((n as f64 * 0.9) as usize).max(lo + 1).min(n);
        &titled[lo..hi]
    } else if !titled.is_empty() {
        &titled[..]
    } else {
        return (
            chapters[0].title.clone(),
            chapters[0].text.clone(),
        );
    };
    let mut hasher = DefaultHasher::new();
    seed_key.hash(&mut hasher);
    let idx = (hasher.finish() as usize) % pool.len();
    (pool[idx].title.clone(), pool[idx].text.clone())
}

/// 文风路径合法枚举（与提取模板一致）。
pub const STYLE_PATH_LABELS: &[&str] = &[
    "修辞密集型",
    "克制留白型",
    "节奏驱动型",
    "中国网文型",
    "混合型",
];

/// 规范化模型输出的 style_path；非法或照抄 `|` 枚举串时返回 None。
pub fn normalize_style_path(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    for p in STYLE_PATH_LABELS {
        if t == *p {
            return Some((*p).into());
        }
    }
    // 模型常把「A|B|C」整段抄进字段
    if t.contains('|') {
        return None;
    }
    for p in STYLE_PATH_LABELS {
        if t.contains(p) {
            return Some((*p).into());
        }
    }
    None
}

/// 从 one_liner / 描述里猜主型（仅作合并回退，不替代模型主判）。
pub fn infer_style_path_from_text(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains("中国网文") || t.contains("网文") {
        return Some("中国网文型".into());
    }
    if t.contains("克制留白") || (t.contains("留白") && t.contains("克制")) {
        return Some("克制留白型".into());
    }
    if t.contains("修辞密集") || t.contains("章回") || t.contains("说书") || t.contains("半文半白")
    {
        return Some("修辞密集型".into());
    }
    if t.contains("节奏驱动") || t.contains("快节奏") {
        return Some("节奏驱动型".into());
    }
    None
}

/// 合并结果若是「混合型」/非法，优先用分段众数（排除混合型），再试 one_liner 启发式。
pub fn resolve_style_path(merged: &Value, partials: &[Value]) -> String {
    let from_merge = merged
        .get("style_path")
        .and_then(|v| v.as_str())
        .and_then(normalize_style_path);

    if let Some(ref p) = from_merge {
        if p != "混合型" {
            return p.clone();
        }
    }

    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for p in partials {
        if p.get("one_liner").and_then(|x| x.as_str()) == Some("解析失败") {
            continue;
        }
        if let Some(sp) = p
            .get("style_path")
            .and_then(|v| v.as_str())
            .and_then(normalize_style_path)
        {
            if sp != "混合型" {
                *counts.entry(sp).or_default() += 1;
            }
        }
    }
    if let Some((best, _)) = counts.into_iter().max_by_key(|(_, c)| *c) {
        return best;
    }

    if let Some(one) = merged.get("one_liner").and_then(|v| v.as_str()) {
        if let Some(h) = infer_style_path_from_text(one) {
            return h;
        }
    }

    from_merge.unwrap_or_else(|| "混合型".into())
}

/// 把 resolved style_path 写回 profile JSON。
pub fn apply_resolved_style_path(profile: &mut Value, partials: &[Value]) {
    let resolved = resolve_style_path(profile, partials);
    if let Some(map) = profile.as_object_mut() {
        map.insert("style_path".into(), Value::String(resolved));
    }
}

pub fn parse_style_profile(raw: &str) -> Option<Value> {
    let v = parse_json_value(raw)?;
    // 兼容旧 crafts 格式
    if v.get("dimensions").is_some() || v.get("prompt_block").is_some() {
        return Some(v);
    }
    if let Some(crafts) = v.get("crafts").and_then(|c| c.as_array()) {
        let mut do_list = Vec::new();
        let mut contents = Vec::new();
        for c in crafts {
            if let Some(content) = c.get("content").and_then(|x| x.as_str()) {
                contents.push(content.to_string());
                do_list.push(content.to_string());
            }
        }
        return Some(json!({
            "one_liner": contents.first().cloned().unwrap_or_else(|| "混合型文风".into()),
            "style_path": "混合型",
            "top_dimensions": ["语言质感", "叙事节奏", "画面构建"],
            "dimensions": [{
                "name": "语言质感",
                "summary": contents.first().cloned().unwrap_or_default(),
                "metrics": {},
                "examples": ["甲停住脚步。", "乙没有接话。"],
                "tags": ["兼容旧格式"],
                "do": do_list,
                "dont": ["空泛抒情"],
                "confidence": "低"
            }],
            "do": do_list,
            "dont": ["照搬情节专名"],
            "taboos": ["禁止复述具体剧情专名", "仿佛", "宛如", "不禁", "眼底闪过一丝", "心跳漏了一拍", "空气仿佛凝固", "这一刻", "意味深长", "若有所思", "嘴角勾起一抹", "瞳孔轻轻一缩", "呼吸一滞", "深吸一口气", "嗓子发干", "喉咙发干", "指节突然泛白", "喉结上下滚动", "段末升华句"],
            "human_signatures": [{
                "trait": "中等句长与感官细节（兼容旧格式占位）",
                "examples": ["甲停住脚步，听了一会儿门外的动静。", "乙没有接话，只把杯子往旁边挪了挪。", "灯灭了一半，墙影晃了一下。"]
            }],
            "anti_ai_markers": [
                "拒绝空泛抒情",
                "叙述句长度均匀可读，避免碎短句堆砌与超长难句",
                "情绪用动作代替命名",
                "禁止段末升华",
                "同类套话优先改成具体动作或感官"
            ],
            "prompt_block": contents.join("\n")
        }));
    }
    None
}

/// 规范化提取源路径（相对项目根，正斜杠）。
pub fn normalize_extract_source(project_root: Option<&str>, file_path: &str) -> String {
    let path = Path::new(file_path);
    if let Some(root) = project_root {
        let root = Path::new(root);
        if let Ok(rel) = path.strip_prefix(root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    let s = file_path.replace('\\', "/");
    if s.contains('/') {
        s
    } else if s.is_empty() {
        "extractor/unknown".into()
    } else {
        format!("extractor/{s}")
    }
}

/// StyleProfile → 文风表一行（一源一行）。
pub fn profile_to_writing_style_row(profile: &Value, source_path: &str) -> WritingStyleCraft {
    let one = profile
        .get("one_liner")
        .and_then(|v| v.as_str())
        .unwrap_or("文风总览")
        .to_string();
    let style_path = profile
        .get("style_path")
        .and_then(|v| v.as_str())
        .and_then(normalize_style_path)
        .or_else(|| {
            profile
                .get("one_liner")
                .and_then(|v| v.as_str())
                .and_then(infer_style_path_from_text)
        })
        .unwrap_or_else(|| "混合型".into());
    let mut prompt_block = profile
        .get("prompt_block")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if prompt_block.trim().is_empty() {
        let global_do = json_string_list(profile.get("do"));
        let global_dont = json_string_list(profile.get("dont"));
        let taboos = json_string_list(profile.get("taboos"));
        let mut overview = format!("风格定义：{one}\n路径：{style_path}\n\n【全局 DO】\n");
        for d in &global_do {
            overview.push_str(&format!("- {d}\n"));
        }
        overview.push_str("\n【全局 DONT】\n");
        for d in &global_dont {
            overview.push_str(&format!("- {d}\n"));
        }
        overview.push_str("\n【禁忌/禁词】\n");
        for d in &taboos {
            overview.push_str(&format!("- {d}\n"));
        }
        prompt_block = overview;
    }

    let title = if one.is_empty() {
        let leaf = Path::new(source_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("未命名");
        format!("文风·{leaf}")
    } else {
        format!("文风·{one}")
    };

    let profile_json = serde_json::to_string_pretty(profile).unwrap_or_else(|_| "{}".into());

    WritingStyleCraft {
        title,
        source_path: source_path.to_string(),
        one_liner: one,
        style_path,
        prompt_block,
        profile_json,
        ..Default::default()
    }
}

/// 兼容旧名。
pub fn profile_to_candidates(profile: &Value) -> WritingStyleCraft {
    profile_to_writing_style_row(profile, "extractor/unknown")
}
