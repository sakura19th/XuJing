//! chapter_parse
use super::*;


/// 从标题/报告中提取章号列表（区间、列举、中文数字）；无则空。
pub fn parse_chapter_nos_from_text(text: &str) -> Vec<i64> {
    if let Some(nos) = parse_di_range_or_list(text) {
        return nos;
    }
    if let Some(nos) = parse_bare_arabic_list(text) {
        return nos;
    }
    Vec::new()
}

/// 提取首个章号（兼容旧调用）。
pub fn parse_chapter_no_from_text(text: &str) -> Option<i64> {
    parse_chapter_nos_from_text(text).into_iter().next()
}

pub(super) fn is_range_sep(c: char) -> bool {
    matches!(c, '-' | '–' | '—' | '~' | '～' | '至')
}

pub(super) fn is_list_sep(c: char) -> bool {
    matches!(c, '、' | ',' | '，' | '/' | '|' | ' ')
}

pub(super) fn chinese_digit(c: char) -> Option<u32> {
    match c {
        '零' | '〇' => Some(0),
        '一' | '壹' => Some(1),
        '二' | '两' | '贰' => Some(2),
        '三' | '叁' => Some(3),
        '四' | '肆' => Some(4),
        '五' | '伍' => Some(5),
        '六' | '陆' => Some(6),
        '七' | '柒' => Some(7),
        '八' | '捌' => Some(8),
        '九' | '玖' => Some(9),
        _ => None,
    }
}

/// 解析常见中文数字 1..=99（十、十一、二十、九十九等）。
pub(super) fn parse_chinese_numeral(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if s == "十" {
        return Some(10);
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() == 1 {
        return chinese_digit(chars[0]).filter(|&d| d > 0).map(|d| d as i64);
    }
    if let Some(shi) = chars.iter().position(|&c| c == '十') {
        let tens = if shi == 0 {
            1
        } else if shi == 1 {
            chinese_digit(chars[0]).filter(|&d| d >= 1 && d <= 9)?
        } else {
            return None;
        };
        let ones = if shi + 1 >= chars.len() {
            0
        } else if shi + 2 == chars.len() {
            chinese_digit(chars[shi + 1]).filter(|&d| d >= 1 && d <= 9)?
        } else {
            return None;
        };
        let n = (tens * 10 + ones) as i64;
        return (n > 0).then_some(n);
    }
    None
}

pub(super) fn parse_chapter_token(tok: &str) -> Option<i64> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(n) = t.parse::<i64>() {
        return (n > 0).then_some(n);
    }
    parse_chinese_numeral(t)
}

pub(super) fn expand_range(a: i64, b: i64) -> Vec<i64> {
    if a <= 0 || b <= 0 {
        return Vec::new();
    }
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let hi = hi.min(lo + MAX_CHAPTER_EXPAND - 1);
    (lo..=hi).collect()
}

pub(super) fn dedupe_positive(nos: Vec<i64>) -> Vec<i64> {
    let mut out = Vec::new();
    for n in nos {
        if n > 0 && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// `第4章` / `第4-6章` / `第4、5、6章` / `第四章`。
pub(super) fn parse_di_range_or_list(text: &str) -> Option<Vec<i64>> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '第' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let start = j;
        // 吃到「章」之前的一段（数字 / 中文数字 / 分隔符）
        while j < chars.len() && chars[j] != '章' {
            let c = chars[j];
            let ok = c.is_ascii_digit()
                || c.is_whitespace()
                || is_range_sep(c)
                || is_list_sep(c)
                || chinese_digit(c).is_some()
                || c == '十';
            if !ok {
                break;
            }
            j += 1;
        }
        if j >= chars.len() || chars[j] != '章' || j == start {
            i += 1;
            continue;
        }
        let mid: String = chars[start..j].iter().collect();
        let mid = mid.trim();
        if mid.is_empty() {
            i += 1;
            continue;
        }

        // 区间：4-6 / 四-六
        if let Some(sep_idx) = mid.chars().position(is_range_sep) {
            let left: String = mid.chars().take(sep_idx).collect();
            let right: String = mid.chars().skip(sep_idx + 1).collect();
            if let (Some(a), Some(b)) = (parse_chapter_token(&left), parse_chapter_token(&right)) {
                let nos = expand_range(a, b);
                if !nos.is_empty() {
                    return Some(nos);
                }
            }
        }

        // 列举：4、5、6
        let parts: Vec<&str> = mid
            .split(|c: char| is_list_sep(c))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 {
            let mut nos = Vec::new();
            for p in parts {
                if let Some(n) = parse_chapter_token(p) {
                    nos.push(n);
                } else {
                    nos.clear();
                    break;
                }
            }
            let nos = dedupe_positive(nos);
            if nos.len() >= 2 {
                return Some(nos.into_iter().take(MAX_CHAPTER_EXPAND as usize).collect());
            }
        }

        // 单章
        if let Some(n) = parse_chapter_token(mid) {
            return Some(vec![n]);
        }
        i += 1;
    }
    None
}

/// 无「第…章」时的裸列举，如「审计一下4、5、6章内容」中已由 di 路径覆盖；
/// 再兜底「4、5、6章」紧贴「章」。
pub(super) fn parse_bare_arabic_list(text: &str) -> Option<Vec<i64>> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() && chinese_digit(chars[i]).is_none() && chars[i] != '十' {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < chars.len() {
            let c = chars[j];
            if c.is_ascii_digit()
                || c.is_whitespace()
                || is_list_sep(c)
                || is_range_sep(c)
                || chinese_digit(c).is_some()
                || c == '十'
            {
                j += 1;
            } else {
                break;
            }
        }
        let mut k = j;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k >= chars.len() || chars[k] != '章' {
            i += 1;
            continue;
        }
        let mid: String = chars[start..j].iter().collect();
        let mid = mid.trim();
        if mid.is_empty() {
            i += 1;
            continue;
        }
        if let Some(sep_idx) = mid.chars().position(is_range_sep) {
            let left: String = mid.chars().take(sep_idx).collect();
            let right: String = mid.chars().skip(sep_idx + 1).collect();
            if let (Some(a), Some(b)) = (parse_chapter_token(&left), parse_chapter_token(&right)) {
                let nos = expand_range(a, b);
                if !nos.is_empty() {
                    return Some(nos);
                }
            }
        }
        let parts: Vec<&str> = mid
            .split(|c: char| is_list_sep(c))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 {
            let mut nos = Vec::new();
            for p in parts {
                if let Some(n) = parse_chapter_token(p) {
                    nos.push(n);
                } else {
                    nos.clear();
                    break;
                }
            }
            let nos = dedupe_positive(nos);
            if nos.len() >= 2 {
                return Some(nos.into_iter().take(MAX_CHAPTER_EXPAND as usize).collect());
            }
        }
        if let Some(n) = parse_chapter_token(mid) {
            return Some(vec![n]);
        }
        i += 1;
    }
    None
}
