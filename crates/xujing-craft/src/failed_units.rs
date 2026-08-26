//! 提取窗口/单元解析失败名单：落盘标签 ↔ 单元号，供 resume 整单元补跑。

use std::collections::HashSet;
use std::path::Path;
use xujing_core::CraftExtractKind;

/// 各域失败名单文件名（与历史落盘一致）。
pub fn failed_units_filename(kind: CraftExtractKind) -> Option<&'static str> {
    match kind {
        CraftExtractKind::ParagraphEffect => Some("pe_failed_units.json"),
        CraftExtractKind::ChapterOutline => Some("co_failed_units.json"),
        CraftExtractKind::Worldview => Some("wv_failed_units.json"),
        CraftExtractKind::CharacterCase => Some("cc_failed_units.json"),
        CraftExtractKind::ShuangdianCase => Some("sdc_failed_units.json"),
        CraftExtractKind::VolumeOutline => Some("vo_failed_units.json"),
        CraftExtractKind::WritingStyleCase => Some("wsg_failed_units.json"),
        CraftExtractKind::Foreshadowing => Some("fh_failed_units.json"),
        CraftExtractKind::PlotLoop => Some("pl_failed_units.json"),
        _ => None,
    }
}

/// 从 `单元4` / `单元4/窗1` 解析单元号。
pub fn parse_failed_unit_label(label: &str) -> Option<i64> {
    let s = label.trim();
    let rest = s.strip_prefix("单元")?;
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if num.is_empty() {
        return None;
    }
    num.parse().ok()
}

/// 标签列表 → 去重单元号（任一窗失败即整单元重跑）。
pub fn unit_nos_from_labels(labels: &[String]) -> HashSet<i64> {
    labels
        .iter()
        .filter_map(|l| parse_failed_unit_label(l))
        .collect()
}

pub fn load_failed_unit_labels(dir: &Path, filename: &str) -> Vec<String> {
    let path = dir.join(filename);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

pub fn load_failed_unit_nos(dir: &Path, filename: &str) -> HashSet<i64> {
    unit_nos_from_labels(&load_failed_unit_labels(dir, filename))
}

pub fn has_failed_units(dir: &Path, filename: &str) -> bool {
    !load_failed_unit_nos(dir, filename).is_empty()
}

pub fn has_failed_units_for_kind(dir: &Path, kind: CraftExtractKind) -> bool {
    failed_units_filename(kind)
        .map(|f| has_failed_units(dir, f))
        .unwrap_or(false)
}

/// 写回本趟失败标签；空则删除文件。
pub fn write_failed_unit_labels(dir: &Path, filename: &str, labels: &[String]) {
    let path = dir.join(filename);
    if labels.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let _ = std::fs::write(
        &path,
        serde_json::to_string_pretty(labels).unwrap_or_else(|_| "[]".into()),
    );
}

pub fn clear_failed_units_file(dir: &Path, filename: &str) {
    let _ = std::fs::remove_file(dir.join(filename));
}

/// 按箱调度时合并失败名单：先去掉本趟已处理单元的旧标签，再并入新失败。
pub fn merge_failed_unit_labels(
    dir: &Path,
    filename: &str,
    processed_unit_nos: &[i64],
    new_labels: &[String],
) {
    let mut existing = load_failed_unit_labels(dir, filename);
    existing.retain(|l| {
        parse_failed_unit_label(l)
            .map(|n| !processed_unit_nos.contains(&n))
            .unwrap_or(true)
    });
    for l in new_labels {
        if !existing.iter().any(|e| e == l) {
            existing.push(l.clone());
        }
    }
    write_failed_unit_labels(dir, filename, &existing);
}

/// 是否处理该单元：`retry_only` 时只跑失败名单；否则名单内强制跑，其余按 done/skip。
pub fn should_process_unit(
    chapter_no: i64,
    done: Option<&HashSet<i64>>,
    skip_before: Option<usize>,
    retry_units: &HashSet<i64>,
    retry_only: bool,
) -> bool {
    if retry_only {
        return retry_units.contains(&chapter_no);
    }
    if retry_units.contains(&chapter_no) {
        return true;
    }
    if let Some(done) = done {
        if done.contains(&chapter_no) {
            return false;
        }
    }
    if let Some(sb) = skip_before {
        if (chapter_no as usize) < sb {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parse_labels() {
        assert_eq!(parse_failed_unit_label("单元4"), Some(4));
        assert_eq!(parse_failed_unit_label("单元4/窗1"), Some(4));
        assert_eq!(parse_failed_unit_label("单元12/窗2"), Some(12));
        assert_eq!(parse_failed_unit_label("坏标签"), None);
        assert_eq!(parse_failed_unit_label(""), None);
    }

    #[test]
    fn unit_nos_dedupe_windows() {
        let labels = vec![
            "单元4/窗1".into(),
            "单元4/窗2".into(),
            "单元6".into(),
        ];
        let nos = unit_nos_from_labels(&labels);
        assert_eq!(nos.len(), 2);
        assert!(nos.contains(&4));
        assert!(nos.contains(&6));
    }

    #[test]
    fn write_load_clear_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_failed_units_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let name = "pe_failed_units.json";
        assert!(!has_failed_units(&dir, name));
        write_failed_unit_labels(
            &dir,
            name,
            &["单元4/窗1".into(), "单元5".into()],
        );
        assert!(has_failed_units(&dir, name));
        let nos = load_failed_unit_nos(&dir, name);
        assert!(nos.contains(&4) && nos.contains(&5));
        write_failed_unit_labels(&dir, name, &[]);
        assert!(!has_failed_units(&dir, name));
        assert!(!dir.join(name).is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn should_process_retry_only_and_force() {
        let retry: HashSet<i64> = [4, 6].into_iter().collect();
        let done: HashSet<i64> = [1, 2, 3].into_iter().collect();
        assert!(should_process_unit(4, Some(&done), Some(7), &retry, true));
        assert!(!should_process_unit(1, Some(&done), Some(7), &retry, true));
        assert!(!should_process_unit(5, Some(&done), Some(7), &retry, true));
        // 非 retry_only：名单内强制；done 跳过；skip 跳过
        assert!(should_process_unit(4, Some(&done), Some(7), &retry, false));
        assert!(!should_process_unit(2, Some(&done), Some(7), &retry, false));
        assert!(!should_process_unit(5, Some(&done), Some(7), &HashSet::new(), false));
        assert!(should_process_unit(8, Some(&done), Some(7), &HashSet::new(), false));
    }

    #[test]
    fn filename_for_gc_kinds() {
        assert_eq!(
            failed_units_filename(CraftExtractKind::ParagraphEffect),
            Some("pe_failed_units.json")
        );
        assert_eq!(
            failed_units_filename(CraftExtractKind::PlotLoop),
            Some("pl_failed_units.json")
        );
    }
}
