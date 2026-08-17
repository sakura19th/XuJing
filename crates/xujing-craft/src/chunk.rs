//! 先按章拆分，再按粗估 token（chars/4）装箱。

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// 粗估 tokens ≈ 字符数 / 4（与项目用量估算一致）。
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

/// 提取切片：1-based 闭区间（章/段共用）。
///
/// - `--chapters=5` → `first(5)`（前 5 个）
/// - `--chapters=2-5` / `2..5` → `range(2, 5)`
/// - `--chapters=2-` / `2..` → 从第 2 个到末尾
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractSlice {
    /// 1-based inclusive start
    pub from: usize,
    /// 1-based inclusive end；`None` = 到末尾
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<usize>,
}

impl ExtractSlice {
    pub fn first(n: usize) -> Self {
        let n = n.max(1);
        Self {
            from: 1,
            to: Some(n),
        }
    }

    pub fn range(from: usize, to: usize) -> Self {
        let from = from.max(1);
        let to = to.max(from);
        Self {
            from,
            to: Some(to),
        }
    }

    pub fn from_only(from: usize) -> Self {
        Self {
            from: from.max(1),
            to: None,
        }
    }

    /// 解析 `5` / `2-5` / `2..5` / `2-` / `2..`；非法返回 `None`。
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        // 单数：前 N
        if let Ok(n) = s.parse::<usize>() {
            return if n >= 1 { Some(Self::first(n)) } else { None };
        }
        // A..B / A..
        if let Some((a, b)) = s.split_once("..") {
            return parse_from_to(a.trim(), b.trim());
        }
        // A-B / A-（末尾单独的 `-`）
        if let Some((a, b)) = s.split_once('-') {
            return parse_from_to(a.trim(), b.trim());
        }
        None
    }

    /// 0-based half-open `[start, end)`，钳制到 `len`。
    pub fn indices(&self, len: usize) -> Range<usize> {
        if len == 0 || self.from == 0 {
            return 0..0;
        }
        let start = self.from.saturating_sub(1).min(len);
        let end = match self.to {
            Some(to) => to.min(len),
            None => len,
        };
        if start >= end {
            return start..start;
        }
        start..end
    }

    pub fn apply<T: Clone>(&self, items: &[T]) -> Vec<T> {
        let r = self.indices(items.len());
        items[r].to_vec()
    }

    /// 人读描述：`前5章` / `第2–5章` / `第2章起`（`unit` 如「章」「段」）。
    pub fn display(&self, unit: &str) -> String {
        match (self.from, self.to) {
            (1, Some(to)) => format!("前{to}{unit}"),
            (from, Some(to)) if from == to => format!("第{from}{unit}"),
            (from, Some(to)) => format!("第{from}–{to}{unit}"),
            (from, None) => format!("第{from}{unit}起"),
        }
    }

    /// 切片内第 `ci` 项（0-based）对应的 1-based 绝对序号。
    pub fn absolute_no(&self, ci: usize) -> usize {
        self.from.saturating_add(ci)
    }
}

fn parse_from_to(a: &str, b: &str) -> Option<ExtractSlice> {
    let from = a.parse::<usize>().ok().filter(|&n| n >= 1)?;
    if b.is_empty() {
        return Some(ExtractSlice::from_only(from));
    }
    let to = b.parse::<usize>().ok().filter(|&n| n >= 1)?;
    if to < from {
        return None;
    }
    Some(ExtractSlice::range(from, to))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextChunk {
    pub index: usize,
    /// 原文切片。
    pub text: String,
    pub start_char: usize,
    pub end_char: usize,
    pub approx_tokens: usize,
}

#[derive(Debug, Clone)]
pub struct ChapterSpan {
    pub title: String,
    pub text: String,
    pub start_char: usize,
    pub end_char: usize,
}

#[derive(Debug, Clone)]
pub struct ChunkOptions {
    pub chunk_tokens: u32,
    pub overlap_tokens: u32,
    /// true：先按章拆再装箱；false：纯字符窗口切（overlap 生效）。
    pub prefer_chapter_boundary: bool,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            chunk_tokens: 100_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
        }
    }
}

/// 将全文切成多段。空文本返回空列表。
pub fn chunk_text(text: &str, opts: &ChunkOptions) -> Vec<TextChunk> {
    chunk_text_with_chapter_limit(text, opts, None).1
}

/// `/gc` 按章或按 token 装箱得到分析单元（标题+正文）；`unit_base` 为 1-based 起始序号。
pub fn build_gc_analysis_units(
    text: &str,
    mode: crate::ExtractUnitMode,
    chapter_slice: Option<ExtractSlice>,
    chunk_slice: Option<ExtractSlice>,
    opts: &ChunkOptions,
) -> Result<(Vec<ChapterSpan>, usize), String> {
    match mode {
        crate::ExtractUnitMode::Chapter => {
            let mut chapters = split_into_chapters(text);
            let base = chapter_slice.map(|s| s.from).unwrap_or(1);
            if let Some(slice) = chapter_slice {
                chapters = take_numbered_chapters_slice(&chapters, slice);
            }
            if chapters.is_empty() {
                return Err("未能拆出任何章节".into());
            }
            Ok((chapters, base))
        }
        crate::ExtractUnitMode::TokenChunk => {
            let (_chs, chunks) = chunk_text_with_chapter_limit(text, opts, None);
            let base = chunk_slice.map(|s| s.from).unwrap_or(1);
            let chunks = match chunk_slice {
                Some(slice) => slice.apply(&chunks),
                None => chunks,
            };
            if chunks.is_empty() {
                return Err("未能按 token 装箱出任何段（检查全文或 --chunk= 范围）".into());
            }
            let units = chunks
                .into_iter()
                .enumerate()
                .map(|(i, c)| ChapterSpan {
                    title: format!("装箱{}", base + i),
                    text: c.text,
                    start_char: c.start_char,
                    end_char: c.end_char,
                })
                .collect();
            Ok((units, base))
        }
    }
}

/// 可选按编号章截取后再装箱。返回 `(参与分析的章节, 装箱段)`。
pub fn chunk_text_with_chapter_limit(
    text: &str,
    opts: &ChunkOptions,
    max_chapters: Option<ExtractSlice>,
) -> (Vec<ChapterSpan>, Vec<TextChunk>) {
    if text.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if opts.prefer_chapter_boundary {
        let mut chapters = split_into_chapters(text);
        if let Some(slice) = max_chapters {
            chapters = take_numbered_chapters_slice(&chapters, slice);
        }
        let chunks = pack_chapters(&chapters, opts);
        (chapters, chunks)
    } else {
        let chapters = vec![ChapterSpan {
            title: "全文".into(),
            text: text.to_string(),
            start_char: 0,
            end_char: text.chars().count(),
        }];
        (chapters, chunk_by_chars(text, opts))
    }
}

/// 是否像「第N章/回」标题（用于跳过「开篇」等非编号块）。
pub fn is_numbered_chapter_title(title: &str) -> bool {
    looks_like_chapter_title(title)
}

/// 跳过「开篇」及非编号块，取前 `n` 个编号正文章。
/// 若全文无编号章：退回整份第一章块（通常为「全文」或唯一块）。
pub fn take_numbered_chapters(chapters: &[ChapterSpan], n: usize) -> Vec<ChapterSpan> {
    take_numbered_chapters_slice(chapters, ExtractSlice::first(n))
}

/// 跳过「开篇」及非编号块，按 [`ExtractSlice`] 取编号正文章。
/// 若全文无编号章：退回整份第一章块（通常为「全文」或唯一块），再套用 slice。
pub fn take_numbered_chapters_slice(
    chapters: &[ChapterSpan],
    slice: ExtractSlice,
) -> Vec<ChapterSpan> {
    let numbered: Vec<ChapterSpan> = chapters
        .iter()
        .filter(|c| is_numbered_chapter_title(&c.title))
        .cloned()
        .collect();
    if numbered.is_empty() {
        let fallback: Vec<ChapterSpan> = chapters.iter().take(1).cloned().collect();
        return slice.apply(&fallback);
    }
    slice.apply(&numbered)
}

/// 按行首「第N章/回」拆章；标题前文本为「开篇」。
pub fn split_into_chapters(text: &str) -> Vec<ChapterSpan> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let starts = find_chapter_starts(&chars);
    if starts.is_empty() {
        return vec![ChapterSpan {
            title: "全文".into(),
            text: text.to_string(),
            start_char: 0,
            end_char: chars.len(),
        }];
    }

    let mut chapters = Vec::new();
    if starts[0] > 0 {
        let slice: String = chars[0..starts[0]].iter().collect();
        if !slice.trim().is_empty() {
            chapters.push(ChapterSpan {
                title: "开篇".into(),
                text: slice,
                start_char: 0,
                end_char: starts[0],
            });
        }
    }

    for (i, &start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(chars.len());
        let slice: String = chars[start..end].iter().collect();
        let title = slice
            .lines()
            .next()
            .unwrap_or("章")
            .trim()
            .chars()
            .take(40)
            .collect();
        chapters.push(ChapterSpan {
            title,
            text: slice,
            start_char: start,
            end_char: end,
        });
    }
    chapters
}

/// 段分析单元（段落效果提取用）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParagraphSpan {
    pub seq: usize,
    pub text: String,
}

/// 按空行切段；过长段按句号软切。`max_chars` 默认约 800 字。
pub fn split_paragraphs(text: &str, max_chars: Option<usize>) -> Vec<ParagraphSpan> {
    let max_chars = max_chars.unwrap_or(800).max(120);
    let mut raw: Vec<String> = Vec::new();
    let mut buf = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !buf.trim().is_empty() {
                raw.push(buf.trim().to_string());
                buf.clear();
            }
            continue;
        }
        if !buf.is_empty() {
            buf.push('\n');
        }
        buf.push_str(t);
    }
    if !buf.trim().is_empty() {
        raw.push(buf.trim().to_string());
    }
    if raw.is_empty() {
        let t = text.trim();
        if !t.is_empty() {
            raw.push(t.to_string());
        }
    }

    let mut out = Vec::new();
    for block in raw {
        if block.chars().count() <= max_chars {
            out.push(block);
            continue;
        }
        // 软切：按 。！？… 断句累积
        let mut cur = String::new();
        for ch in block.chars() {
            cur.push(ch);
            let break_here = matches!(ch, '。' | '！' | '？' | '…' | '!' | '?')
                && cur.chars().count() >= max_chars / 2;
            if break_here || cur.chars().count() >= max_chars {
                let t = cur.trim().to_string();
                if !t.is_empty() {
                    out.push(t);
                }
                cur.clear();
            }
        }
        let t = cur.trim().to_string();
        if !t.is_empty() {
            out.push(t);
        }
    }

    out.into_iter()
        .enumerate()
        .map(|(i, text)| ParagraphSpan { seq: i + 1, text })
        .collect()
}

/// 按字数软切为不重叠窗口（优先句号处断开）。段效「边读边标」超长章用。
pub fn soft_windows(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(500);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.chars().count() <= max_chars {
        return vec![trimmed.to_string()];
    }
    let soft_at = (max_chars * 2) / 3;
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in trimmed.chars() {
        cur.push(ch);
        let n = cur.chars().count();
        let at_break = matches!(ch, '。' | '！' | '？' | '…' | '!' | '?');
        if n >= max_chars || (at_break && n >= soft_at) {
            let t = cur.trim().to_string();
            if !t.is_empty() {
                out.push(t);
            }
            cur.clear();
        }
    }
    let t = cur.trim().to_string();
    if !t.is_empty() {
        out.push(t);
    }
    out
}

/// 由「单元内切窗阈值（token）」派生切窗字符数上限。
/// - `Some(0)` → `None`：不切窗，整个单元直接喂。
/// - `Some(t)` → `Some(t*4)`：token 粗估 chars/4。
/// - `None` → `Some(default_tokens*4)`：用调用方默认值。
pub fn derive_window_chars(window_tokens: Option<u32>, default_tokens: u32) -> Option<usize> {
    match window_tokens {
        Some(0) => None,
        Some(t) => Some((t as usize) * 4),
        None => Some((default_tokens as usize) * 4),
    }
}

/// 与世界观同款切窗：仅 `TokenChunk` 且正文超过 `window_chars` 时 `soft_windows`；
/// 否则整段一窗。`window_chars=None`（来自 `window_tokens=0`）不切窗。
pub fn analysis_windows(
    text: &str,
    extract_unit: crate::ExtractUnitMode,
    window_chars: Option<usize>,
) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let use_windows = matches!(extract_unit, crate::ExtractUnitMode::TokenChunk)
        && window_chars
            .map(|wc| trimmed.chars().count() > wc)
            .unwrap_or(false);
    if use_windows {
        let wc = window_chars.expect("use_windows 为真时必有阈值");
        soft_windows(trimmed, wc)
    } else {
        vec![trimmed.to_string()]
    }
}

/// 顺序装箱：累计不超过 chunk_tokens；单章超限则硬切。
pub fn pack_chapters(chapters: &[ChapterSpan], opts: &ChunkOptions) -> Vec<TextChunk> {
    let budget = opts.chunk_tokens as usize;
    let mut out = Vec::new();
    if chapters.is_empty() {
        return out;
    }

    let mut bucket_text = String::new();
    let mut bucket_start = chapters[0].start_char;
    let mut bucket_tokens = 0usize;

    let flush = |out: &mut Vec<TextChunk>,
                 text: &mut String,
                 start: usize,
                 end: usize,
                 tokens: &mut usize| {
        if text.is_empty() {
            return;
        }
        out.push(TextChunk {
            index: out.len(),
            text: std::mem::take(text),
            start_char: start,
            end_char: end,
            approx_tokens: if *tokens == 0 {
                1
            } else {
                *tokens
            },
        });
        *tokens = 0;
    };

    for ch in chapters {
        let t = estimate_tokens(&ch.text);
        if t > budget {
            // 先封当前桶
            if !bucket_text.is_empty() {
                flush(
                    &mut out,
                    &mut bucket_text,
                    bucket_start,
                    ch.start_char,
                    &mut bucket_tokens,
                );
            }
            // 超长单章硬切
            let hard = chunk_by_chars(
                &ch.text,
                &ChunkOptions {
                    chunk_tokens: opts.chunk_tokens,
                    overlap_tokens: opts.overlap_tokens,
                    prefer_chapter_boundary: false,
                },
            );
            for mut piece in hard {
                piece.start_char += ch.start_char;
                piece.end_char += ch.start_char;
                piece.index = out.len();
                out.push(piece);
            }
            bucket_start = ch.end_char;
            continue;
        }
        if !bucket_text.is_empty() && bucket_tokens + t > budget {
            let end = ch.start_char;
            flush(
                &mut out,
                &mut bucket_text,
                bucket_start,
                end,
                &mut bucket_tokens,
            );
            bucket_start = ch.start_char;
        }
        if bucket_text.is_empty() {
            bucket_start = ch.start_char;
        }
        bucket_text.push_str(&ch.text);
        bucket_tokens += t;
    }
    if !bucket_text.is_empty() {
        let end = chapters.last().map(|c| c.end_char).unwrap_or(bucket_start);
        flush(
            &mut out,
            &mut bucket_text,
            bucket_start,
            end,
            &mut bucket_tokens,
        );
    }
    out
}

fn chunk_by_chars(text: &str, opts: &ChunkOptions) -> Vec<TextChunk> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let chunk_chars = (opts.chunk_tokens as usize).saturating_mul(4).max(4);
    let overlap_chars = (opts.overlap_tokens as usize)
        .saturating_mul(4)
        .min(chunk_chars / 4);

    let mut chunks = Vec::new();
    let mut start = 0usize;
    let total = chars.len();
    while start < total {
        let end = (start + chunk_chars).min(total);
        let slice: String = chars[start..end].iter().collect();
        let approx = estimate_tokens(&slice);
        chunks.push(TextChunk {
            index: chunks.len(),
            text: slice,
            start_char: start,
            end_char: end,
            approx_tokens: approx,
        });
        if end >= total {
            break;
        }
        let next = end.saturating_sub(overlap_chars);
        start = if next <= start { end } else { next };
    }
    chunks
}

/// 识别「第N章」类标题在全文中的起始字符下标。
fn find_chapter_starts(chars: &[char]) -> Vec<usize> {
    let mut starts = Vec::new();
    let text: String = chars.iter().collect();
    let mut search_from = 0usize;
    while search_from < text.len() {
        let rest = &text[search_from..];
        let at_line_start = search_from == 0
            || text[..search_from]
                .chars()
                .last()
                .map(|c| c == '\n')
                .unwrap_or(true);
        if at_line_start {
            if let Some(rel) = find_chapter_title_at(rest) {
                let byte_idx = search_from + rel;
                let char_idx = text[..byte_idx].chars().count();
                starts.push(char_idx);
                if let Some(nl) = rest[rel..].find('\n') {
                    search_from = byte_idx + nl + 1;
                    continue;
                }
                break;
            }
        }
        if let Some(nl) = text[search_from..].find('\n') {
            search_from += nl + 1;
        } else {
            break;
        }
    }
    starts
}

fn find_chapter_title_at(rest: &str) -> Option<usize> {
    let line = rest.lines().next().unwrap_or("");
    let trimmed = line.trim_start();
    let offset = line.len() - trimmed.len();
    if looks_like_chapter_title(trimmed) {
        Some(offset)
    } else {
        None
    }
}

pub(crate) fn looks_like_chapter_title(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.chars().count() > 40 {
        return false;
    }
    let chars: Vec<char> = line.chars().collect();
    if chars.first() != Some(&'第') {
        return false;
    }
    let has_zhang = chars.iter().any(|&c| c == '章' || c == '回');
    if !has_zhang {
        return false;
    }
    let mid: String = chars
        .iter()
        .skip(1)
        .take_while(|&&c| c != '章' && c != '回')
        .collect();
    !mid.is_empty()
        && mid.chars().all(|c| {
            c.is_ascii_digit()
                || matches!(
                    c,
                    '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
                        | '百' | '千' | '两' | '〇'
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn empty_yields_nothing() {
        assert!(chunk_text("", &ChunkOptions::default()).is_empty());
    }

    #[test]
    fn single_chunk_when_short() {
        let text = "短文一段。";
        let chunks = chunk_text(
            text,
            &ChunkOptions {
                chunk_tokens: 100_000,
                overlap_tokens: 0,
                prefer_chapter_boundary: true,
            },
        );
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, text);
    }

    #[test]
    fn packs_chapters_by_token_budget() {
        let mut text = String::new();
        text.push_str("前言前言\n");
        text.push_str("第1章 开端\n");
        text.push_str(&"甲".repeat(40));
        text.push('\n');
        text.push_str("第2章 发展\n");
        text.push_str(&"乙".repeat(40));
        text.push('\n');
        text.push_str("第3章 收束\n");
        text.push_str(&"丙".repeat(40));

        let chapters = split_into_chapters(&text);
        // 开篇 + 3 章
        assert_eq!(chapters.len(), 4, "titles={:?}", chapters.iter().map(|c| &c.title).collect::<Vec<_>>());

        // 每章约 10+ tokens；budget=15 应多桶且不切碎章中间
        let chunks = chunk_text(
            &text,
            &ChunkOptions {
                chunk_tokens: 15,
                overlap_tokens: 0,
                prefer_chapter_boundary: true,
            },
        );
        assert!(chunks.len() >= 2, "got {} chunks", chunks.len());
        for c in &chunks {
            let first = c.text.lines().next().unwrap_or("");
            // 桶应在章界开始（或开篇）
            assert!(
                first.starts_with("第") || first.starts_with("前言") || c.index == 0,
                "chunk {} starts with {:?}",
                c.index,
                first
            );
        }
    }

    #[test]
    fn overlap_advances_without_chapters() {
        let text: String = (0..200).map(|_| '字').collect();
        let chunks = chunk_text(
            &text,
            &ChunkOptions {
                chunk_tokens: 10,
                overlap_tokens: 2,
                prefer_chapter_boundary: false,
            },
        );
        assert!(chunks.len() >= 3);
        assert!(chunks[1].start_char < chunks[0].end_char);
    }

    #[test]
    fn chapter_title_detection() {
        assert!(looks_like_chapter_title("第12章 试炼"));
        assert!(looks_like_chapter_title("第一百零八回 大战"));
        assert!(!looks_like_chapter_title("普通段落里提到第1章混在中间"));
        assert!(!looks_like_chapter_title("第X章 不是数字"));
    }

    #[test]
    fn take_numbered_skips_preface() {
        let mut text = String::new();
        text.push_str("前言前言\n");
        text.push_str("第1章 开端\n甲\n");
        text.push_str("第2章 发展\n乙\n");
        text.push_str("第3章 收束\n丙\n");
        let chapters = split_into_chapters(&text);
        assert_eq!(chapters.len(), 4);
        let taken = take_numbered_chapters(&chapters, 2);
        assert_eq!(taken.len(), 2);
        assert!(taken[0].title.starts_with("第1章"));
        assert!(taken[1].title.starts_with("第2章"));
        let (_ch, chunks) = chunk_text_with_chapter_limit(
            &text,
            &ChunkOptions {
                chunk_tokens: 100_000,
                overlap_tokens: 0,
                prefer_chapter_boundary: true,
            },
            Some(ExtractSlice::first(2)),
        );
        assert!(!chunks.is_empty());
        let joined: String = chunks.iter().map(|c| c.text.as_str()).collect();
        assert!(joined.contains("第1章"));
        assert!(joined.contains("第2章"));
        assert!(!joined.contains("第3章"));
    }

    #[test]
    fn extract_slice_parse_and_range() {
        assert_eq!(ExtractSlice::parse("5"), Some(ExtractSlice::first(5)));
        assert_eq!(
            ExtractSlice::parse("2-5"),
            Some(ExtractSlice::range(2, 5))
        );
        assert_eq!(
            ExtractSlice::parse("2..5"),
            Some(ExtractSlice::range(2, 5))
        );
        assert_eq!(
            ExtractSlice::parse("2-"),
            Some(ExtractSlice::from_only(2))
        );
        assert_eq!(
            ExtractSlice::parse("2.."),
            Some(ExtractSlice::from_only(2))
        );
        assert!(ExtractSlice::parse("0").is_none());
        assert!(ExtractSlice::parse("5-2").is_none());
        assert!(ExtractSlice::parse("").is_none());

        let items = vec![1, 2, 3, 4, 5];
        assert_eq!(ExtractSlice::range(2, 4).apply(&items), vec![2, 3, 4]);
        assert_eq!(ExtractSlice::from_only(3).apply(&items), vec![3, 4, 5]);
        assert_eq!(ExtractSlice::first(2).apply(&items), vec![1, 2]);
        assert_eq!(ExtractSlice::range(2, 5).absolute_no(0), 2);
        assert_eq!(ExtractSlice::range(2, 5).display("章"), "第2–5章");
    }

    #[test]
    fn take_numbered_slice_skips_first() {
        let mut text = String::new();
        text.push_str("前言\n");
        text.push_str("第1章 开端\n甲\n");
        text.push_str("第2章 发展\n乙\n");
        text.push_str("第3章 中段\n丙\n");
        text.push_str("第4章 收束\n丁\n");
        let chapters = split_into_chapters(&text);
        let taken = take_numbered_chapters_slice(&chapters, ExtractSlice::range(2, 3));
        assert_eq!(taken.len(), 2);
        assert!(taken[0].title.starts_with("第2章"));
        assert!(taken[1].title.starts_with("第3章"));
    }

    #[test]
    fn split_paragraphs_by_blank_line() {
        let text = "第一段内容。\n\n第二段更长一点。\n\n第三段。";
        let paras = split_paragraphs(text, Some(800));
        assert_eq!(paras.len(), 3);
        assert_eq!(paras[0].seq, 1);
        assert!(paras[0].text.contains("第一段"));
    }

    #[test]
    fn soft_windows_splits_long_text() {
        let mut s = String::new();
        for i in 0..40 {
            s.push_str(&format!("这是第{i}句内容用于拆窗测试。"));
        }
        let wins = soft_windows(&s, 120);
        assert!(wins.len() >= 2, "expected multiple windows, got {}", wins.len());
        let joined: String = wins.concat();
        assert!(joined.chars().count() >= s.chars().count() - 5);
        let short = soft_windows("短文一段。", 12000);
        assert_eq!(short.len(), 1);
    }

    #[test]
    fn real_novel_chapter_split_and_pack() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("docs")
            .join("网文写作文笔分析")
            .join("穿进赛博游戏后干掉BOSS成功上位.txt");
        if !path.is_file() {
            eprintln!("skip: novel not found at {}", path.display());
            return;
        }
        let text = std::fs::read_to_string(&path).expect("read novel");
        let chapters = split_into_chapters(&text);
        // 书中约 361 个「第N章」；另有开篇
        assert!(
            chapters.len() >= 360,
            "expected ~361+ chapters, got {}",
            chapters.len()
        );
        let titled: usize = chapters
            .iter()
            .filter(|c| c.title.starts_with('第'))
            .count();
        assert!(
            titled >= 350 && titled <= 400,
            "titled chapters={titled} total={}",
            chapters.len()
        );

        let chunks = pack_chapters(
            &chapters,
            &ChunkOptions {
                chunk_tokens: 100_000,
                overlap_tokens: 2_000,
                prefer_chapter_boundary: true,
            },
        );
        assert!(!chunks.is_empty());
        for c in &chunks {
            assert!(c.approx_tokens <= 120_000, "chunk {} tokens={}", c.index, c.approx_tokens);
        }
        eprintln!(
            "novel: chapters={} titled={} buckets={} tokens={:?}",
            chapters.len(),
            titled,
            chunks.len(),
            chunks.iter().map(|c| c.approx_tokens).collect::<Vec<_>>()
        );
    }

    #[test]
    fn derive_window_chars_maps_tokens_and_zero() {
        // None → 默认
        assert_eq!(derive_window_chars(None, 80_000), Some(320_000));
        // Some(t) → t*4
        assert_eq!(derive_window_chars(Some(20_000), 80_000), Some(80_000));
        assert_eq!(derive_window_chars(Some(100), 80_000), Some(400));
        // Some(0) → 不切窗
        assert_eq!(derive_window_chars(Some(0), 80_000), None);
    }

    #[test]
    fn analysis_windows_matches_worldview_rules() {
        use crate::ExtractUnitMode;
        let short = "短文一段。";
        assert_eq!(
            analysis_windows(short, ExtractUnitMode::TokenChunk, Some(100)),
            vec![short.to_string()]
        );
        // Chapter 模式永不切窗
        let long: String = (0..40).map(|i| format!("这是第{i}句内容用于拆窗测试。")).collect();
        assert_eq!(
            analysis_windows(&long, ExtractUnitMode::Chapter, Some(80)).len(),
            1
        );
        // TokenChunk + 超阈 → 多窗
        let wins = analysis_windows(&long, ExtractUnitMode::TokenChunk, Some(80));
        assert!(wins.len() >= 2, "got {}", wins.len());
        // window_tokens=0 → window_chars=None → 不切
        assert_eq!(
            analysis_windows(&long, ExtractUnitMode::TokenChunk, None).len(),
            1
        );
    }
}
