//! 降低 AI 率：规则加载与 `body_deai.jinja` 渲染。

use crate::{TemplateEngine, TemplateError};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct DeaiRules {
    #[serde(default)]
    pub iron_rules: Vec<String>,
    #[serde(default)]
    pub banned_phrases: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub density_rules: Vec<String>,
    #[serde(default)]
    pub metaphor_rules: Vec<String>,
    #[serde(default)]
    pub dialogue_rules: Vec<String>,
    #[serde(default)]
    pub epistemic_rules: Vec<String>,
    #[serde(default)]
    pub body_register_rules: Vec<String>,
    #[serde(default)]
    pub positive_rules: Vec<String>,
    #[serde(default)]
    pub do_not: Vec<String>,
}

impl DeaiRules {
    /// 扁平禁词列表（供 extract 注入种子；不足五字不入种子）。
    pub fn banned_words_seed(&self) -> Vec<String> {
        let mut out = Vec::new();
        for phrases in self.banned_phrases.values() {
            for p in phrases {
                let t = p.trim();
                if !t.is_empty() && t.chars().count() >= 5 {
                    out.push(t.to_string());
                }
            }
        }
        out
    }

    pub fn to_template_ctx(&self) -> Value {
        let banned_sections: Vec<Value> = self
            .banned_phrases
            .iter()
            .map(|(category, phrases)| {
                json!({
                    "category": category,
                    "phrases": phrases,
                })
            })
            .collect();
        json!({
            "iron_rules": self.iron_rules,
            "banned_sections": banned_sections,
            "density_rules": self.density_rules,
            "metaphor_rules": self.metaphor_rules,
            "dialogue_rules": self.dialogue_rules,
            "epistemic_rules": self.epistemic_rules,
            "body_register_rules": self.body_register_rules,
            "positive_rules": self.positive_rules,
            "do_not": self.do_not,
        })
    }

    /// 近端铁律摘要（约十五行内）。
    pub fn iron_nudge_text(&self) -> String {
        let mut lines = Vec::new();
        lines.push("【本轮写作铁律】".to_string());
        lines.push("写正文时优先落实下列铁律；全量细则见 system 中《降低AI率约束》。".to_string());
        for r in &self.iron_rules {
            let t = r.trim();
            if !t.is_empty() {
                lines.push(format!("- {t}"));
            }
        }
        let mut tips: Vec<&str> = Vec::new();
        for phrases in self.banned_phrases.values() {
            for p in phrases {
                let t = p.trim();
                if t.is_empty() {
                    continue;
                }
                tips.push(t);
                if tips.len() >= 6 {
                    break;
                }
            }
            if tips.len() >= 6 {
                break;
            }
        }
        if !tips.is_empty() {
            lines.push(format!("须改写高频套话：{}。", tips.join("、")));
        }
        for extra in [
            "比喻：常见景象白描；五段至多一喻。",
            "对白：约三句叙述内有对白；连续两次干净回答后第三次须躲/反问/半答/行动。",
            "信息边界：角色只知亲历或被告知；叙述不偷给隐藏动机。",
            "身体：皮肤层可见可感；解剖腔调改口语。",
            "禁「令人牙酸」等评价腔；角色勿精确数数炫技（无戏内报数依据时改模糊体感）。",
        ] {
            lines.push(format!("- {extra}"));
        }
        lines.join("\n")
    }
}

fn resolve_config_file(project_root: Option<&Path>, name: &str) -> PathBuf {
    if let Some(root) = project_root {
        let in_project = root.join("config").join(name);
        if in_project.is_file() {
            return in_project;
        }
    }
    // 开发态：相对本 crate → 仓库根 config/
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config")
        .join(name);
    if from_manifest.is_file() {
        return from_manifest;
    }
    // 安装态旁路：cwd/config → 内嵌资源解压目录
    std::env::current_dir()
        .ok()
        .map(|c| c.join("config").join(name))
        .or_else(|| xujing_assets::config_dir().map(|c| c.join(name)))
        .unwrap_or_else(|| PathBuf::from("config").join(name))
}

fn resolve_templates_dir() -> Option<PathBuf> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("templates"))
        .filter(|p| p.is_dir())
        .or_else(xujing_assets::templates_dir)
}

/// 加载降 AI 规则（优先项目 config，再仓库 config）。
pub fn load_deai_rules(project_root: Option<&Path>) -> Result<DeaiRules, TemplateError> {
    let path = resolve_config_file(project_root, "body_deai_rules.json");
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        TemplateError::Render(format!("读取降AI规则失败 {}: {e}", path.display()))
    })?;
    serde_json::from_str(&raw).map_err(|e| {
        TemplateError::Render(format!("解析降AI规则失败 {}: {e}", path.display()))
    })
}

/// 扁平禁词种子文本（每行一条，供 extract 提示词）。
pub fn banned_words_seed_text(project_root: Option<&Path>) -> String {
    match load_deai_rules(project_root) {
        Ok(rules) => {
            let list = rules.banned_words_seed();
            if list.is_empty() {
                "（无禁词种子）".into()
            } else {
                list.join("\n")
            }
        }
        Err(_) => "（降AI规则未加载）".into(),
    }
}

/// 渲染 `body_deai.jinja` 约束块；失败时回退为精简内置文案。
pub fn render_deai_block(project_root: Option<&Path>) -> String {
    match render_deai_block_inner(project_root) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => fallback_deai_block(),
    }
}

/// 近端写作铁律（body 回合插在 history 之后）。
pub fn render_deai_iron_nudge(project_root: Option<&Path>) -> String {
    match load_deai_rules(project_root) {
        Ok(rules) => {
            let s = rules.iron_nudge_text();
            if s.trim().is_empty() {
                fallback_iron_nudge()
            } else {
                s
            }
        }
        Err(_) => fallback_iron_nudge(),
    }
}

/// 生成侧轻量降AI硬约束（body/drive 注入）：数据来自 `body_deai_rules.json`（SSOT），
/// 只取高杠杆条目；检测与定点修正仍由 `body_audit` 把关，不重复全量规则。
pub fn render_deai_generation_block(project_root: Option<&Path>) -> String {
    match load_deai_rules(project_root) {
        Ok(rules) => {
            let mut lines = Vec::new();
            lines.push(
                "【降低AI率 · 硬约束（生成前尽力落实；检测与定点修正由 body_audit 把关）】".to_string(),
            );
            for r in &rules.iron_rules {
                let t = r.trim();
                if !t.is_empty() {
                    lines.push(format!("- {t}"));
                }
            }

            lines.push("【信息边界 · 防全知】".to_string());
            for r in &rules.epistemic_rules {
                let t = r.trim();
                if !t.is_empty() {
                    lines.push(format!("- {t}"));
                }
            }

            pick_into(&mut lines, &rules.density_rules, &["句长须自然长短交替", "语境敏感副词"], "【密度与节奏】");
            pick_into(&mut lines, &rules.metaphor_rules, &["常见景象直接白描", "五个段落内至多"], "【比喻】");
            pick_into(
                &mut lines,
                &rules.dialogue_rules,
                &["对白为主通道", "千人千面", "对白只靠内容体现语气", "连续两次干净完整回答后"],
                "【对白】",
            );
            pick_into(&mut lines, &rules.body_register_rules, &["皮肤层", "指节泛白"], "【身体描写（皮肤层）】");
            pick_into(
                &mut lines,
                &rules.positive_rules,
                &["叙述句像河", "情绪落到身体", "章首禁裸时间词", "章末是截断", "禁填充式未发生腔"],
                "【正向写法（节选）】",
            );

            let seed = rules.banned_words_seed();
            if !seed.is_empty() {
                let sample: Vec<&str> = seed.iter().take(8).map(|s| s.as_str()).collect();
                lines.push("【高频套话禁词】正文须改动作/感官（全量检测由 body_audit 负责）：".to_string());
                lines.push(format!("{}。", sample.join("、")));
            }

            lines.push(
                "白名单与冲突：对白「是不是」、金句「不是一个X」、范文已现句式不改；与 style_reference 冲突时听参考，勿为删禁词把句子改碎。"
                    .to_string(),
            );
            lines.join("\n")
        }
        Err(_) => fallback_deai_generation_block(),
    }
}

/// 按关键词选取规则条目（命中任一关键词即入选，保序）。
fn pick_rules<'a>(rules: &'a [String], keywords: &[&str]) -> Vec<&'a str> {
    rules
        .iter()
        .filter(|r| keywords.iter().any(|k| r.contains(k)))
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect()
}

/// 把选中的规则条目按「分节 + 列表」写入 lines。
fn pick_into(lines: &mut Vec<String>, rules: &[String], keywords: &[&str], section: &str) {
    let chosen = pick_rules(rules, keywords);
    if chosen.is_empty() {
        return;
    }
    lines.push(section.to_string());
    for r in chosen {
        lines.push(format!("- {r}"));
    }
}

fn fallback_deai_generation_block() -> String {
    "【降低AI率 · 硬约束】\n\
     - 先否后肯句式删否定半句，只留陈述。\n\
     - 句子写完整，残句碎片并入前后句。\n\
     - 比喻常见白描，五段至多一喻；同类套话全章至多1处。\n\
     - 对白口语完整、千人千面、无语气标签字幕；信息边界；皮肤层身体描写。\n\
     - 白名单与冲突：对白「是不是」、金句「不是一个X」、范文已现句式不改；与 style_reference 冲突听参考。\n\
     （降AI规则未加载，使用内置精简约束；检测与定点修正以 body_audit 为准。）"
        .into()
}

fn render_deai_block_inner(project_root: Option<&Path>) -> Result<String, TemplateError> {
    let rules = load_deai_rules(project_root)?;
    let Some(dir) = resolve_templates_dir() else {
        return Err(TemplateError::NotFound("templates".into()));
    };
    let eng = TemplateEngine::from_dir_cached(&dir)?;
    eng.render("body_deai.jinja", &rules.to_template_ctx())
}

fn fallback_deai_block() -> String {
    let mut map = Map::new();
    map.insert(
        "note".into(),
        Value::String("降AI模板不可用，使用内置精简约束".into()),
    );
    format!(
        "【降低AI率 · 硬约束】\n\
         须改写：眼底闪过一丝、勾起一抹笑意、心跳漏了一拍、空气仿佛凝固、深吸一口气、嗓子发干、指节突然泛白。\n\
         先否后肯句式删否定半句只留陈述；句子写完整；同类套话一章最多1处；\n\
         比喻五段至多一；对白穿插；信息边界；皮肤层身体描写；情绪落到动作；段末落在动作或余波。\n\
         【读者程度】写作成品中国小学生也能看得懂；设定可深，表露须浅。\n\
         在正确用字与通顺语句下完成降AI，人工按定点改完再定稿。\n\
         （上下文：{}）",
        Value::Object(map)
    )
}

fn fallback_iron_nudge() -> String {
    "【本轮写作铁律】\n\
     - 先否后肯句式删否定半句，只留陈述。\n\
     - 单字/单纯动宾不单独成句成段。\n\
     - 同类套话全章至多1处。\n\
     - 比喻：常见白描，五段至多一喻。\n\
     - 对白穿插；信息边界；皮肤层身体描写。"
        .into()
}

/// 单条程序化铁律违规。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IronViolation {
    pub kind: String,
    pub excerpt: String,
}

/// 扫描结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IronScanReport {
    pub violations: Vec<IronViolation>,
}

impl IronScanReport {
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }
}

fn clip_excerpt(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    let count = t.chars().count();
    if count <= max_chars {
        t.to_string()
    } else {
        format!("{}…", t.chars().take(max_chars).collect::<String>())
    }
}

/// 从 `from` 起取至多 `max_bytes` 字节，并落在字符边界内。
fn safe_slice_from(text: &str, from: usize, max_bytes: usize) -> &str {
    let from = if from > text.len() {
        text.len()
    } else if text.is_char_boundary(from) {
        from
    } else {
        text.char_indices()
            .map(|(i, _)| i)
            .find(|&i| i >= from)
            .unwrap_or(text.len())
    };
    let rough = (from + max_bytes).min(text.len());
    let end = if text.is_char_boundary(rough) {
        rough
    } else {
        text.char_indices()
            .map(|(i, _)| i)
            .take_while(|&i| i <= rough)
            .last()
            .unwrap_or(from)
    };
    &text[from..end]
}

fn strip_punct_for_len(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !is_punct_char(*c))
        .collect()
}

fn is_punct_char(c: char) -> bool {
    matches!(
        c,
        '。'
            | '，'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '「'
            | '」'
            | '『'
            | '』'
            | '（'
            | '）'
            | '('
            | ')'
            | '【'
            | '】'
            | '"'
            | '\''
            | '“'
            | '”'
            | '‘'
            | '’'
            | '…'
            | '—'
            | '-'
            | '.'
            | ','
            | '!'
            | '?'
            | ':'
            | ';'
    )
}

/// 句尾虚词（三段排比检测用：结尾若含虚词则不算实词重复）。
fn is_function_tail(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '的' | '了' | '着' | '呢' | '吗' | '啊' | '吧' | '呀' | '么' | '之' | '所'))
}

/// 取短句尾二字实词（三段排比检测用：超 16 字长句或不足二字返回空，不参与判定）。
fn parallel_tail(s: &str) -> String {
    let core = strip_punct_for_len(s);
    if core.chars().count() > 16 || core.chars().count() < 2 {
        return String::new();
    }
    core.chars()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// 确定性扫描正文铁律违规（不调 LLM）。
pub fn scan_iron_violations(chapter_text: &str) -> IronScanReport {
    let mut violations = Vec::new();
    let text = chapter_text;

    // 先否后肯：不是…，是… / 不是…。是… / 不是…——是…
    // 跳过「是不是」问句；肯定半句只认对比结构，避免误伤「不是一个规矩」等金句。
    let mut search_from = 0usize;
    while let Some(rel) = text[search_from..].find("不是") {
        let start = search_from + rel;
        let after = start + "不是".len();
        // 「是不是」：不是 前一字为「是」
        let is_shi_bu_shi = text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c == '是');
        if !is_shi_bu_shi {
            let window = safe_slice_from(text, after, 96);
            let has_affirm = window.contains("——是")
                || window.contains("—是")
                || window.contains("，是")
                || window.contains("。是")
                || window.contains("；是")
                || window.contains(";是")
                || window.contains(",是")
                || window.contains("而是");
            if has_affirm {
                let excerpt = clip_excerpt(safe_slice_from(text, start, 96), 36);
                violations.push(IronViolation {
                    kind: "先否后肯".into(),
                    excerpt,
                });
            }
        }
        search_from = after;
    }

    // 短独段：空行分段，去标点后 ≤2 字；≥3 处记违规
    let paras: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let mut short_paras: Vec<String> = Vec::new();
    for p in &paras {
        if p.contains('\n') {
            continue;
        }
        let core = strip_punct_for_len(p);
        let n = core.chars().count();
        if (1..=2).contains(&n) {
            short_paras.push(clip_excerpt(p, 20));
        }
    }
    if short_paras.len() >= 3 {
        for ex in short_paras.iter().take(8) {
            violations.push(IronViolation {
                kind: "短独段".into(),
                excerpt: ex.clone(),
            });
        }
    }

    // 比喻词密度：像/仿佛/如同/好似；五段滑动窗口内至多一喻（对齐 body_deai SSOT）
    // 先匹配长词以免「像」吞掉「好像」重叠
    let metaphor_markers = ["仿佛", "如同", "好似", "像"];
    let mut occupied = vec![false; text.len()];
    let mut metaphor_starts: Vec<usize> = Vec::new();
    for m in metaphor_markers {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(m) {
            let at = from + rel;
            let end = at + m.len();
            if occupied[at..end].iter().any(|&b| b) {
                from = at + m.len();
                continue;
            }
            for slot in occupied.iter_mut().take(end).skip(at) {
                *slot = true;
            }
            metaphor_starts.push(at);
            from = end;
        }
    }
    metaphor_starts.sort_unstable();
    // 按空行分段，建立段起止字节范围（与上文 paras 一致）
    let mut para_ranges: Vec<(usize, usize)> = Vec::new();
    {
        let mut search = 0usize;
        let bytes = text.as_bytes();
        while search < bytes.len() {
            while search < bytes.len()
                && (bytes[search] == b'\n' || bytes[search] == b'\r' || bytes[search] == b' ')
            {
                search += 1;
            }
            if search >= bytes.len() {
                break;
            }
            let start = search;
            let end = text[search..]
                .find("\n\n")
                .map(|rel| search + rel)
                .unwrap_or(text.len());
            let slice = text[start..end].trim_end();
            if !slice.is_empty() {
                para_ranges.push((start, start + slice.len()));
            }
            search = end + 2;
        }
    }
    let mut dense = false;
    if para_ranges.is_empty() {
        dense = metaphor_starts.len() > 1;
    } else {
        let window = 5usize;
        for i in 0..para_ranges.len() {
            let j = (i + window).min(para_ranges.len());
            let w_start = para_ranges[i].0;
            let w_end = para_ranges[j - 1].1;
            let count = metaphor_starts
                .iter()
                .filter(|&&at| at >= w_start && at < w_end)
                .count();
            if count > 1 {
                dense = true;
                break;
            }
        }
    }
    if dense {
        for at in metaphor_starts.iter().take(8) {
            let start = at.saturating_sub(6);
            let excerpt = clip_excerpt(safe_slice_from(text, start, 48), 28);
            violations.push(IronViolation {
                kind: "比喻过密".into(),
                excerpt,
            });
        }
    }

    // 段末升华 / 主题直给 / 空泛预告：确定性禁词匹配（对齐 body_deai 的「段末升华与主题直给」）
    const CLICHES: &[&str] = &[
        "这一切才刚刚开始",
        "命运的齿轮",
        "他明白了一个道理",
        "她终于懂得",
        "真正的考验才刚刚到来",
        "从此改变了一切",
        "这注定是不平凡的一天",
        "他不知道的是",
        "她不知道的是",
        "反击才刚刚开始",
        "复仇才刚刚开始",
        "从这一刻开始",
        "命运终于露出獠牙",
        "早已布好的棋局",
        "故事才刚刚开始",
        "故事才刚刚拉开帷幕",
        "这一刻他长大了",
        "或许这就是命运",
    ];
    for phrase in CLICHES {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(phrase) {
            let at = from + rel;
            violations.push(IronViolation {
                kind: "段末升华".into(),
                excerpt: clip_excerpt(safe_slice_from(text, at, 48), 28),
            });
            from = at + phrase.len();
        }
    }

    // 三段式排比：连续 3 个短句（≤16 字）以相同 ≥2 字实词结尾（「要钱，要钱，要钱」式）；
    // 另覆盖单句内顿号连排（「要钱、要钱、要钱」式）。
    {
        let mut sent_ranges: Vec<(usize, usize)> = Vec::new();
        let mut start = 0usize;
        for (i, ch) in text.char_indices() {
            if matches!(ch, '。' | '！' | '？') {
                let s = text[start..i].trim();
                if !s.is_empty() {
                    sent_ranges.push((start, i));
                }
                start = i + ch.len_utf8();
            }
        }
        if start < text.len() {
            let s = text[start..].trim();
            if !s.is_empty() {
                sent_ranges.push((start, text.len()));
            }
        }
        for w in sent_ranges.windows(3) {
            let tails: Vec<String> = w
                .iter()
                .map(|&(a, b)| parallel_tail(text[a..b].trim()))
                .collect();
            let t = &tails[0];
            if t.is_empty() || is_function_tail(t) {
                continue;
            }
            if tails[1] == *t && tails[2] == *t {
                let excerpt = clip_excerpt(&text[w[0].0..w[2].1], 40);
                violations.push(IronViolation {
                    kind: "三段排比".into(),
                    excerpt,
                });
            }
        }
        for &(s_start, s_end) in &sent_ranges {
            let sentence = &text[s_start..s_end];
            let mut frag_ranges: Vec<(usize, usize)> = Vec::new();
            let mut frag_start = 0usize;
            for (i, ch) in sentence.char_indices() {
                if ch == '、' {
                    if !sentence[frag_start..i].trim().is_empty() {
                        frag_ranges.push((frag_start, i));
                    }
                    frag_start = i + ch.len_utf8();
                }
            }
            if !sentence[frag_start..].trim().is_empty() {
                frag_ranges.push((frag_start, sentence.len()));
            }
            for w in frag_ranges.windows(3) {
                let t = parallel_tail(sentence[w[0].0..w[0].1].trim());
                if t.is_empty() || is_function_tail(&t) {
                    continue;
                }
                if parallel_tail(sentence[w[1].0..w[1].1].trim()) == t
                    && parallel_tail(sentence[w[2].0..w[2].1].trim()) == t
                {
                    let excerpt = clip_excerpt(&text[s_start + w[0].0..s_start + w[2].1], 40);
                    violations.push(IronViolation {
                        kind: "三段排比".into(),
                        excerpt,
                    });
                }
            }
        }
    }

    IronScanReport { violations }
}

/// 渲染供 body_audit 注入的程序化铁律扫描块。
/// `audit_mode` 为 `minimal` 时，违规仍须列入【AI味定点】，但不强制 ai_smell 红灯（可改项）。
pub fn render_iron_scan_block(chapter_text: &str, audit_mode: &str) -> String {
    let report = scan_iron_violations(chapter_text);
    if report.passed() {
        return "【程序化铁律扫描】\n通过（未检出先否后肯 / 短独段堆砌 / 比喻过密 / 段末升华 / 三段排比）。\n【扫描结束】"
            .into();
    }
    let stance = if audit_mode == "minimal" {
        "下列条目必须写入【AI味定点】；minimal 档属可改项，ai_smell 最多黄灯，总评不被强行拉红"
    } else {
        "下列条目必须写入【AI味定点】，ai_smell 必须红灯"
    };
    let mut lines = Vec::new();
    lines.push("【程序化铁律扫描】".to_string());
    lines.push(format!("未通过：共 {} 处违规（{}）。", report.violations.len(), stance));
    for (i, v) in report.violations.iter().enumerate() {
        lines.push(format!("{}. [{}] {}", i + 1, v.kind, v.excerpt));
    }
    lines.push("【扫描结束】".to_string());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_and_render_repo_deai() {
        let rules = load_deai_rules(None).expect("load rules");
        assert!(!rules.banned_words_seed().is_empty());
        assert!(!rules.iron_rules.is_empty());
        assert!(!rules.metaphor_rules.is_empty());
        assert!(!rules.dialogue_rules.is_empty());
        assert!(!rules.epistemic_rules.is_empty());
        assert!(!rules.body_register_rules.is_empty());
        assert!(rules
            .banned_words_seed()
            .iter()
            .any(|s| s.contains("眼底闪过") || s.chars().count() >= 5));
        assert!(rules
            .banned_words_seed()
            .iter()
            .all(|s| s.chars().count() >= 5));
        let block = render_deai_block(None);
        assert!(block.contains("降低AI率"));
        assert!(block.contains("眼底闪过") || block.contains("须改写"));
        assert!(block.contains("铁律") || block.contains("先否后肯"));
        assert!(block.contains("比喻") || block.contains("白描"));
        assert!(block.contains("对白") || block.contains("对话"));
        assert!(block.contains("信息") || block.contains("亲历"));
        assert!(block.contains("读者程度") || block.contains("小学生"));
        // 正面化：规则区不以「禁止」开条；禁词条目可含「不是…是…」字面
        let without_banned = block
            .lines()
            .filter(|l| !l.trim_start().starts_with('-') || !l.contains("不是"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !without_banned
                .lines()
                .any(|l| l.trim_start().starts_with("- 禁止") || l.trim_start().starts_with("禁止")),
            "规则条目不应以「禁止」开头"
        );
    }

    #[test]
    fn iron_nudge_nonempty() {
        let nudge = render_deai_iron_nudge(None);
        assert!(nudge.contains("本轮写作铁律"));
        assert!(nudge.contains("先否后肯") || nudge.contains("套话"));
        assert!(nudge.lines().count() <= 20);
    }

    #[test]
    fn deai_generation_block_is_compact_and_ssot_derived() {
        let block = render_deai_generation_block(None);
        assert!(block.contains("降低AI率"));
        assert!(block.contains("信息边界"));
        assert!(block.contains("先否后肯"));
        assert!(block.contains("亲历") || block.contains("独立知识状态"));
        assert!(block.contains("皮肤层"));
        assert!(block.contains("白名单与冲突"));
        // 保持「轻量」：分节 + 精选条目，行数有上限。
        assert!(
            block.lines().count() <= 60,
            "generation block 过长: {}",
            block.lines().count()
        );

        // 漂移护栏：生成侧关键条目必须能在 SSOT（body_deai_rules.json）中溯源。
        let rules = load_deai_rules(None).unwrap();
        let all = [
            rules.iron_rules,
            rules.epistemic_rules,
            rules.density_rules,
            rules.metaphor_rules,
            rules.dialogue_rules,
            rules.body_register_rules,
            rules.positive_rules,
        ]
        .concat();
        for needle in [
            "先否后肯",
            "信息只沿可见路径流动",
            "句长须自然长短交替",
            "五个段落内至多",
            "对白只靠内容体现语气",
            "皮肤层",
            "叙述句像河",
        ] {
            assert!(all.iter().any(|r| r.contains(needle)), "SSOT 缺条目：{needle}");
        }
    }

    #[test]
    fn seed_text_nonempty() {
        let t = banned_words_seed_text(None);
        assert!(t.lines().count() > 10);
    }

    #[test]
    fn iron_scan_flags_negation_affirmation() {
        let sample = "\
不是往上沉的压迫，是窄的，尖的。\n\n\
脚步声不是走远了——是停了。\n\n\
但这次不是之前那种湿的黏的拔水声，是干的，整齐的。\n";
        let report = scan_iron_violations(sample);
        let neg = report
            .violations
            .iter()
            .filter(|v| v.kind == "先否后肯")
            .count();
        assert!(neg >= 3, "expected >=3 先否后肯, got {report:?}");
        let block = render_iron_scan_block(sample, "strict");
        assert!(block.contains("未通过"));
        assert!(!block.contains("通过（未检出"));
    }

    #[test]
    fn iron_scan_flags_ershi_variant() {
        // 「不是…而是…」是最典型的先否后肯变体，必须检出。
        let sample = "\
他不是害怕，而是愤怒。\n\n\
不是因为他强大，而是因为他坚持。\n";
        let report = scan_iron_violations(sample);
        let neg = report
            .violations
            .iter()
            .filter(|v| v.kind == "先否后肯")
            .count();
        assert!(neg >= 2, "expected >=2 先否后肯（而是变体）, got {report:?}");
    }

    #[test]
    fn iron_scan_clean_text_passes() {
        let sample = "\
沈夜推开门。走廊顶灯刺眼。\n\n\
她停在窗口外两步，背靠墙。金属托盘反光。\n\n\
气从牙缝里挤出去。腿有点软，脑子清楚。\n";
        let report = scan_iron_violations(sample);
        assert!(report.passed(), "{report:?}");
        assert!(render_iron_scan_block(sample, "strict").contains("通过"));
    }

    #[test]
    fn iron_scan_skips_shi_bu_shi_and_jinju() {
        let sample = "\
问他是不是听错了。\n\n\
这不是一个规矩。\n\n\
合门不等于开柜。\n";
        let report = scan_iron_violations(sample);
        let neg = report
            .violations
            .iter()
            .filter(|v| v.kind == "先否后肯")
            .count();
        assert_eq!(neg, 0, "expected no 先否后肯 false positives, got {report:?}");
    }

    #[test]
    fn iron_scan_metaphor_five_para_window() {
        // 五段内两喻 → 过密
        let dense = "\
天色像灰布。\n\n\
街灯亮了。\n\n\
风刮过巷口。\n\n\
远处有狗叫。\n\n\
心口仿佛被捏住。\n";
        let report = scan_iron_violations(dense);
        assert!(
            report.violations.iter().any(|v| v.kind == "比喻过密"),
            "expected 比喻过密, got {report:?}"
        );

        // 六段：前五段一喻、第六段又一喻且与第一段不在同一窗口 → 通过
        let spaced = "\
天色像灰布。\n\n\
街灯亮了。\n\n\
风刮过巷口。\n\n\
远处有狗叫。\n\n\
他停下脚步。\n\n\
心口仿佛被捏住。\n";
        let report2 = scan_iron_violations(spaced);
        assert!(
            !report2.violations.iter().any(|v| v.kind == "比喻过密"),
            "spaced metaphors should pass, got {report2:?}"
        );

        // 全章仅一喻 → 通过
        let one = "天色像灰布。\n\n街灯亮了。\n\n风刮过巷口。\n";
        assert!(
            !scan_iron_violations(one)
                .violations
                .iter()
                .any(|v| v.kind == "比喻过密")
        );
    }

    #[test]
    fn iron_scan_flags_cliche_summary() {
        // 段末升华/主题直给/空泛预告须检出。
        let sample = "\
他站在原地。这一切才刚刚开始。\n\n\
他不知道的是，门后还站着一个人。\n";
        let report = scan_iron_violations(sample);
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.kind == "段末升华"),
            "expected 段末升华, got {report:?}"
        );
    }

    #[test]
    fn iron_scan_flags_triple_parallelism() {
        // 三段式排比：「A要X。B要X。C要X。」连续三个短句以相同实词结尾。
        let sample = "入城要钱。住宿要钱。修炼要钱。";
        let report = scan_iron_violations(sample);
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.kind == "三段排比"),
            "expected 三段排比, got {report:?}"
        );

        // 普通连续三句结尾不同 → 不误报。
        let clean = "他推开门。风灌了进来。他打了个寒颤。";
        let report2 = scan_iron_violations(clean);
        assert!(
            !report2.violations.iter().any(|v| v.kind == "三段排比"),
            "clean sentences should pass, got {report2:?}"
        );
    }

    #[test]
    fn iron_scan_flags_triple_parallelism_dunhao() {
        // 顿号连排：单句内「要钱、要钱、要钱」式须检出。
        let sample = "入城要钱、住宿要钱、修炼要钱。";
        let report = scan_iron_violations(sample);
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.kind == "三段排比"),
            "expected 三段排比, got {report:?}"
        );

        // 普通顿号列举（片段结尾各不同、不足三片段）→ 不误报。
        let clean = "他买了苹果、梨和桃。";
        let report2 = scan_iron_violations(clean);
        assert!(
            !report2.violations.iter().any(|v| v.kind == "三段排比"),
            "clean enumeration should pass, got {report2:?}"
        );
    }
}
