//! sample
use super::*;


pub(super) fn pick_sample(
    kind: CraftExtractKind,
    chapters: &[crate::chunk::ChapterSpan],
    full_text: &str,
    seed_key: &str,
) -> (String, String) {
    if kind == CraftExtractKind::OutlineMaster {
        return pick_master_window_sample(chapters, full_text, seed_key);
    }
    if kind == CraftExtractKind::OutlineVolumeChapter {
        return pick_vc_unit_sample(chapters, full_text, seed_key);
    }
    if kind == CraftExtractKind::OutlineBeats {
        return pick_beats_multi_sample(chapters, full_text, seed_key);
    }
    if !chapters.is_empty() {
        let mut hasher = DefaultHasher::new();
        seed_key.hash(&mut hasher);
        let idx = (hasher.finish() as usize) % chapters.len();
        return (chapters[idx].title.clone(), chapters[idx].text.clone());
    }
    let take: String = full_text.chars().take(8_000).collect();
    ("（全文切片）".into(), take)
}

/// 总纲审计用约 20 章连续窗，核对中段结构密度。
pub(super) fn pick_master_window_sample(
    chapters: &[crate::chunk::ChapterSpan],
    full_text: &str,
    seed_key: &str,
) -> (String, String) {
    const WINDOW: usize = 20;
    const PER_SLICE: usize = 3_000;
    const TOTAL_CAP: usize = 60_000;
    pick_chapter_window_sample(
        chapters,
        full_text,
        seed_key,
        WINDOW,
        PER_SLICE,
        TOTAL_CAP,
        "二十章连续抽样",
    )
}

/// 卷章审计用约 10 章连续窗，对齐十章单元节奏。
pub(super) fn pick_vc_unit_sample(
    chapters: &[crate::chunk::ChapterSpan],
    full_text: &str,
    seed_key: &str,
) -> (String, String) {
    const WINDOW: usize = 10;
    const PER_SLICE: usize = 4_000;
    const TOTAL_CAP: usize = 36_000;
    pick_chapter_window_sample(
        chapters,
        full_text,
        seed_key,
        WINDOW,
        PER_SLICE,
        TOTAL_CAP,
        "十章单元抽样",
    )
}

/// 细纲审计用约 3 章连续窗，核对功能占比与章内节奏。
pub(super) fn pick_beats_multi_sample(
    chapters: &[crate::chunk::ChapterSpan],
    full_text: &str,
    seed_key: &str,
) -> (String, String) {
    const WINDOW: usize = 3;
    const PER_SLICE: usize = 4_000;
    const TOTAL_CAP: usize = 24_000;
    pick_chapter_window_sample(
        chapters,
        full_text,
        seed_key,
        WINDOW,
        PER_SLICE,
        TOTAL_CAP,
        "细纲抽样",
    )
}

pub(super) fn pick_chapter_window_sample(
    chapters: &[crate::chunk::ChapterSpan],
    full_text: &str,
    seed_key: &str,
    window: usize,
    per_slice: usize,
    total_cap: usize,
    title_prefix: &str,
) -> (String, String) {
    if chapters.is_empty() {
        let take: String = full_text.chars().take(total_cap).collect();
        return ("（全文切片）".into(), take);
    }

    let start_base = chapters
        .iter()
        .position(|c| c.title.starts_with('第'))
        .unwrap_or(0);
    let usable = &chapters[start_base..];
    if usable.is_empty() {
        let take: String = full_text.chars().take(total_cap).collect();
        return ("（全文切片）".into(), take);
    }

    let win = window.min(usable.len());
    let max_start = usable.len().saturating_sub(win);
    let mut hasher = DefaultHasher::new();
    seed_key.hash(&mut hasher);
    let start = if max_start == 0 {
        0
    } else {
        (hasher.finish() as usize) % (max_start + 1)
    };
    let slice = &usable[start..start + win];

    let mut parts = Vec::with_capacity(slice.len());
    for ch in slice {
        let body: String = ch.text.chars().take(per_slice).collect();
        parts.push(format!("【{}】\n{}", ch.title, body));
    }
    let joined = parts.join("\n\n---\n\n");
    let text: String = joined.chars().take(total_cap).collect();
    let title = format!(
        "{}({}-{})",
        title_prefix,
        slice.first().map(|c| c.title.as_str()).unwrap_or("?"),
        slice.last().map(|c| c.title.as_str()).unwrap_or("?")
    );
    (title, text)
}
