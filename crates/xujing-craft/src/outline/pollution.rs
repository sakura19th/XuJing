//! pollution
use super::*;


/// 从源文件名、抽样标题、正文《书名》收集标记；若出现在 profile/card 则视为专名污染。
pub fn outline_pollution_hits(
    profile: &Value,
    card: &Value,
    sample_title: &str,
    sample_text: &str,
    source_path: &str,
) -> Vec<String> {
    let markers = collect_pollution_markers(sample_title, sample_text, source_path);
    if markers.is_empty() {
        return Vec::new();
    }
    let hay = format!(
        "{}\n{}",
        serde_json::to_string(profile).unwrap_or_default(),
        serde_json::to_string(card).unwrap_or_default()
    );
    let mut hits = Vec::new();
    for m in markers {
        if hay.contains(&m) {
            hits.push(m);
        }
    }
    hits
}

pub(super) fn collect_pollution_markers(
    sample_title: &str,
    sample_text: &str,
    source_path: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push_marker = |s: &str| {
        let t = s.trim();
        if t.chars().count() < 2 {
            return;
        }
        if is_pollution_stopword(t) {
            return;
        }
        if !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    };

    let stem = Path::new(source_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for frag in cjk_runs(stem) {
        push_marker(&frag);
    }

    let title_rest = strip_chapter_prefix(sample_title);
    let skip_sample_title = title_rest == "（全文切片）"
        || title_rest.starts_with("二十章连续抽样");
    if !skip_sample_title {
        for frag in cjk_runs(&title_rest) {
            push_marker(&frag);
        }
        if !title_rest.is_empty() {
            push_marker(&title_rest);
        }
    }

    for book in book_title_markers(sample_text) {
        push_marker(&book);
    }

    for header in bracket_header_markers(sample_text) {
        let rest = strip_chapter_prefix(&header);
        if rest.is_empty() || is_pollution_stopword(&rest) {
            continue;
        }
        for frag in cjk_runs(&rest) {
            push_marker(&frag);
        }
        push_marker(&rest);
    }

    out
}

/// 抽样文本里的【章标题】片段。
pub(super) fn bracket_header_markers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '【' {
            let start = i + 1;
            let mut j = start;
            while j < chars.len() && chars[j] != '】' {
                j += 1;
            }
            if j < chars.len() && j > start {
                let name: String = chars[start..j].iter().collect();
                if name.chars().count() >= 2 {
                    out.push(name);
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub(super) fn strip_chapter_prefix(title: &str) -> String {
    let t = title.trim();
    let chars: Vec<char> = t.chars().collect();
    if chars.first() == Some(&'第') {
        let mut i = 1;
        while i < chars.len() && (chars[i].is_ascii_digit() || "零一二三四五六七八九十百千两".contains(chars[i])) {
            i += 1;
        }
        if i < chars.len() && chars[i] == '章' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            return chars[i..].iter().collect();
        }
    }
    t.to_string()
}

pub(super) fn book_title_markers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '《' {
            let start = i + 1;
            let mut j = start;
            while j < chars.len() && chars[j] != '》' {
                j += 1;
            }
            if j < chars.len() && j > start {
                let name: String = chars[start..j].iter().collect();
                if name.chars().count() >= 2 {
                    out.push(name);
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub(super) fn cjk_runs(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if is_cjk(ch) {
            cur.push(ch);
        } else if !cur.is_empty() {
            if cur.chars().count() >= 2 {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.chars().count() >= 2 {
        out.push(cur);
    }
    out
}

pub(super) fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{4E00}'..='\u{9FFF}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{F900}'..='\u{FAFF}'
    )
}

pub(super) fn is_pollution_stopword(s: &str) -> bool {
    const STOP: &[&str] = &[
        "的", "了", "是", "在", "有", "和", "与", "为", "我", "他", "她", "这", "那", "一个",
        "我们", "他们", "自己", "什么", "没有", "可以", "因为", "所以", "但是", "如果",
        "然后", "已经", "还是", "或者", "不是", "这个", "那个", "这里", "那里", "时候",
        "东西", "地方", "章节", "正文", "小说", "故事", "主角", "配角", "世界", "能力",
        "开篇", "结尾", "文案", "食用指南", "作者", "简介", "立意", "前言", "后记", "目录",
        "楔子", "序章", "终章", "番外",
        "二十章连续抽样", "全文切片", "匿名总纲卡", "匿名章纲切片", "匿名细纲",
    ];
    STOP.contains(&s)
}
