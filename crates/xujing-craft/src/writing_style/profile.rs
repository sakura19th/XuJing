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
        .unwrap_or("混合型")
        .to_string();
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
