//! audit_summary
use super::*;


pub fn audit_report_summary(audit: &StyleAuditReport) -> String {
    audit_report_summary_for(audit, "文风", true)
}

/// `kind_label`：文风 / 人物 / 总纲…；`is_style` 为 true 时预览节称「仿写预览」，否则「抽样卡摘要」。
pub fn audit_report_summary_for(
    audit: &StyleAuditReport,
    kind_label: &str,
    is_style: bool,
) -> String {
    let preview_title = if is_style {
        "【仿写预览】"
    } else {
        "【抽样卡摘要】"
    };
    let summary_title = if is_style { "【细纲】" } else { "【抽样摘要】" };
    let mut lines = vec![
        format!("══ {kind_label}审计 ══"),
        format!("抽样章：{}", audit.chapter_title),
        format!(
            "综合：{:.1} / 10    建议通过：{}",
            audit.overall,
            if audit.suggest_pass { "是" } else { "否" }
        ),
        String::new(),
        "【分项】".into(),
    ];
    append_score_lines(&mut lines, &audit.scores);

    push_bullet_section(&mut lines, "【硬伤】", &audit.hard_fails);
    push_bullet_section(&mut lines, "【优点】", &audit.strengths);
    push_bullet_section(&mut lines, "【修订建议】", &audit.fix_actions);

    if !audit.comment.is_empty() {
        lines.push(String::new());
        lines.push("【总评】".into());
        lines.push(format!("  {}", audit.comment));
    }
    if !audit.outline_summary.is_empty() {
        lines.push(String::new());
        lines.push(summary_title.into());
        for row in wrap_preview_lines(&audit.outline_summary, 40, 6) {
            lines.push(format!("  {row}"));
        }
    }
    if !audit.generated_preview.is_empty() {
        lines.push(String::new());
        lines.push(preview_title.into());
        for row in audit.generated_preview.lines().take(12) {
            if !row.trim().is_empty() {
                lines.push(format!("  {row}"));
            }
        }
    }

    lines.push(String::new());
    lines.push("操作：y 通过入库确认 · n 修订重审 · Esc 丢弃".into());
    lines.join("\n")
}

pub(super) fn append_score_lines(lines: &mut Vec<String>, scores: &Value) {
    let Some(obj) = scores.as_object() else {
        lines.push("  （无分项）".into());
        return;
    };
    if obj.is_empty() {
        lines.push("  （无分项）".into());
        return;
    }
    for (k, v) in obj {
        let score = v
            .as_f64()
            .or_else(|| v.as_i64().map(|i| i as f64))
            .or_else(|| v.as_u64().map(|u| u as f64))
            .map(|n| format!("{n:.0}"));
        let Some(score) = score else {
            // 嵌套 object/array：展成 notes 或跳过，禁止整坨 to_string
            if let Some(inner) = v.as_object() {
                if let Some(n) = inner
                    .get("score")
                    .and_then(|s| s.as_f64().or_else(|| s.as_u64().map(|u| u as f64)))
                {
                    let width = 8usize;
                    let pad_n = width.saturating_sub(k.chars().count());
                    let label = format!("{k}{}", "　".repeat(pad_n));
                    lines.push(format!("  {label}{n:.0}"));
                }
            }
            continue;
        };
        let width = 8usize;
        let pad_n = width.saturating_sub(k.chars().count());
        let label = format!("{k}{}", "　".repeat(pad_n));
        lines.push(format!("  {label}{score}"));
    }
}

pub(super) fn push_bullet_section(lines: &mut Vec<String>, title: &str, items: &[String]) {
    lines.push(String::new());
    lines.push(title.into());
    if items.is_empty() {
        lines.push("  · （无）".into());
    } else {
        for item in items {
            lines.push(format!("  · {item}"));
        }
    }
}

/// 按句/段换行，最多 `max_lines` 行预览。
pub(super) fn wrap_preview_lines(preview: &str, chars_per_line: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let flush = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.push(std::mem::take(buf));
        }
    };
    for ch in preview.chars() {
        if out.len() >= max_lines {
            break;
        }
        if ch == '\n' || ch == '。' || ch == '！' || ch == '？' || ch == '；' {
            if ch != '\n' {
                buf.push(ch);
            }
            flush(&mut buf, &mut out);
            continue;
        }
        buf.push(ch);
        if buf.chars().count() >= chars_per_line {
            flush(&mut buf, &mut out);
        }
    }
    if out.len() < max_lines {
        flush(&mut buf, &mut out);
    }
    if out.len() >= max_lines && preview.chars().count() > chars_per_line * max_lines {
        if let Some(last) = out.last_mut() {
            if !last.ends_with('…') {
                last.push('…');
            }
        }
    }
    out
}

pub(super) fn fallback_style_profile(partials: &[Value]) -> Value {
    let one = partials
        .first()
        .and_then(|p| p.get("one_liner"))
        .and_then(|v| v.as_str())
        .unwrap_or("中等句长与感官细节定调");
    json!({
        "one_liner": one,
        "style_path": "混合型",
        "top_dimensions": ["语言质感", "叙事节奏", "画面构建"],
        "dimensions": [
            {
                "name": "语言质感",
                "summary": "优先具体感官与动作，少空泛情绪形容词；叙述句保持中等完整长度。",
                "metrics": {"avg_sentence_chars": 28},
                "examples": ["甲把杯子放下，听门外过路的脚步声。", "风从门缝里挤进来，桌沿凉了一圈。", "桌上剩半截烟，烟灰落在杯托边。"],
                "tags": ["克制"],
                "do": ["用可感细节", "句长均匀可读"],
                "dont": ["堆砌抽象形容词", "碎短句连发"],
                "confidence": "中"
            },
            {
                "name": "叙事节奏",
                "summary": "冲突与过渡都用完整句推进，靠信息密度而非碎句制造节奏。",
                "metrics": {},
                "examples": ["「走。」乙说，已经抬手去开灯。", "走廊很长，灯一盏盏灭，甲仍没有回头。", "甲把门带上，钥匙在口袋里轻轻撞了一下。"],
                "tags": ["节奏"],
                "do": ["信息句后接反应"],
                "dont": ["段末总结陈词", "为节奏故意一长一短"],
                "confidence": "中"
            }
        ],
        "human_signatures": [
            {
                "trait": "冲突后仍保持完整可读句",
                "examples": ["甲把门关上，走廊里只剩自己的呼吸。", "灯灭了，谁也没再说话。", "桌上的烟还亮着，烟灰掉了一截。"]
            },
            {
                "trait": "用物件代替情绪命名",
                "examples": ["甲拧着戒指。", "乙把杯沿掐出一道白印。", "烟灰掉在鞋面也不拍。"]
            },
            {
                "trait": "对白口语完整、一张嘴能听出是谁",
                "examples": ["「你听见了？」——「雨停了。」", "「走不走？」——「钥匙在第二层，急什么。」", "「恨吗？」——「灯油快没了，先省着。」"]
            },
            {
                "trait": "段落长度稳定、不靠碎段炫技",
                "examples": ["甲在窗边停了一会儿，才把窗帘拉严。", "随后他检查门锁，确认插销已经到底。", "走廊尽头有人咳嗽了一声，又安静下来。"]
            },
            {
                "trait": "感官偏听觉/触觉",
                "examples": ["靴底粘着泥。", "耳鸣盖过脚步。", "袖口湿冷。"]
            },
            {
                "trait": "贴视角当场反应，让读者跟着人在场",
                "examples": ["甲的手指在门把上停了一下，才拧开。", "乙听见脚步近了，把杯沿往里收了收。", "灯一晃，甲下意识侧身挡住桌上的纸。"]
            },
            {
                "trait": "章末留线头不解释",
                "examples": ["门外又停了一下。", "甲把信塞回口袋，没拆。", "灯火跳了一下。"]
            }
        ],
        "anti_ai_markers": [
            "拒绝段末升华与主题直给",
            "先否后肯句式删否定半句只留陈述",
            "叙述句长度大致均匀，中等完整句为主；不堆砌碎短句/短独段，也不刻意一长一短",
            "残句碎片并入完整句；短句仅偶发落锤",
            "对白完整口语、千人千面；禁语气标签与对白后字幕解释",
            "常见景象白描；比喻慎用、喻体须普适",
            "对白穿插与第三次躲闪；角色信息边界",
            "身体写皮肤层，解剖腔调改口语",
            "情绪不命名，改用物件与身体反应",
            "同类套话优先删减，改成具体动作或感官",
            "评价腔改成可观察反应，不直陈「令人牙酸」",
            "角色内心勿精确数数炫技，改模糊体感"
        ],
        "do": ["具体感官", "句长均匀可读", "对白活人感", "读者代入感：贴视角当场反应", "章末留钩子", "动作代情绪"],
        "dont": ["空泛抒情", "复述专名剧情", "段末总结陈词", "碎短句堆砌", "对白书面礼貌腔", "先否后肯八股", "旁白替读者总结观感"],
        "taboos": [
            "仿佛", "宛如", "不禁", "眼底闪过一丝", "嘴角勾起一抹",
            "心跳漏了一拍", "空气仿佛凝固", "这一刻", "意味深长", "若有所思",
            "瞳孔轻轻一缩", "呼吸一滞", "深吸一口气", "嗓子发干", "喉咙发干",
            "指节突然泛白", "喉结上下滚动", "睫毛轻轻颤了颤", "带着不容置疑",
            "或许这就是命运",
            "一切才刚刚开始", "禁止写入可识别的原作专名与剧透",
            "令人牙酸", "令人牙酸的感觉",
            "还剩四十七步", "误差压在两步以内"
        ],
        "prompt_block": format!(
            "续写对齐基调：「{one}」（偏中国网文氛围）。冲突推进、章有钩子；白描可感细节，读者跟着人在场。对白口语完整有温度、千人千面。情绪落到物件与身体反应，少直喊主题。贴视角可知范围；设定戏内讲清。表露浅白（小学生可读）。禁空泛抒情、段末升华、原作专名与常见 AI 套话（仿佛/宛如/不禁/眼底闪过等）。密度与抗AI细节听 body_deai，本文风不写处数配额。"
        )
    })
}

pub(super) fn json_string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let half = max / 2;
    let head: String = chars.iter().take(half).collect();
    let tail: String = chars
        .iter()
        .rev()
        .take(half)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}\n…\n{tail}")
}

pub(super) fn check_cancel(cancel: Option<&Arc<AtomicBool>>) -> Result<(), EvolutionError> {
    if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
        Err(EvolutionError::Message("已取消提取".into()))
    } else {
        Ok(())
    }
}

pub(super) fn prepare_run_dir(project_root: &Path, source: &str) -> Result<PathBuf, EvolutionError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = Path::new(source)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("novel");
    let safe: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let dir = project_root
        .join(".xujing")
        .join("extractor_runs")
        .join(format!("{stamp}_{safe}"));
    std::fs::create_dir_all(dir.join("chunks"))
        .map_err(|e| EvolutionError::Message(format!("创建 run 目录失败：{e}")))?;
    std::fs::create_dir_all(dir.join("partial"))
        .map_err(|e| EvolutionError::Message(format!("创建 partial 目录失败：{e}")))?;
    std::fs::create_dir_all(dir.join("audit"))
        .map_err(|e| EvolutionError::Message(format!("创建 audit 目录失败：{e}")))?;
    Ok(dir)
}

pub(super) fn write_json(path: PathBuf, value: &Value) -> Result<(), EvolutionError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| EvolutionError::Message(format!("创建目录失败：{e}")))?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| EvolutionError::Message(format!("JSON 序列化失败：{e}")))?;
    std::fs::write(&path, text)
        .map_err(|e| EvolutionError::Message(format!("写入 {} 失败：{e}", path.display())))
}
