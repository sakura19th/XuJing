//! novel_io
use super::*;


pub fn read_novel_file(path: &Path) -> Result<String, EvolutionError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext != "txt" && ext != "md" && ext != "markdown" {
        return Err(EvolutionError::Message("仅支持 .txt / .md 文件".into()));
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| EvolutionError::Message(format!("无法读取 {}：{e}", path.display())))?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(EvolutionError::Message(format!(
            "文件超过 {} MiB 上限",
            MAX_IMPORT_BYTES / (1024 * 1024)
        )));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| EvolutionError::Message(format!("读取失败：{e}")))?;
    decode_novel_bytes(&bytes)
}

/// 去 BOM 后优先 UTF-8；失败回退 GBK（国内 txt 常见）。
pub(super) fn decode_novel_bytes(bytes: &[u8]) -> Result<String, EvolutionError> {
    let bytes = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    if let Ok(s) = String::from_utf8(bytes.to_vec()) {
        return Ok(s);
    }
    let (cow, _enc, had_errors) = encoding_rs::GBK.decode(bytes);
    if had_errors && cow.chars().all(|c| c == '\u{FFFD}' || c.is_control()) {
        return Err(EvolutionError::Message(
            "无法解码为 UTF-8/GBK".into(),
        ));
    }
    Ok(cow.into_owned())
}

pub(crate) fn deai_seed_for(project_root: Option<&str>) -> String {
    let root = project_root.map(Path::new);
    banned_words_seed_text(root)
}

pub(crate) fn style_ref_for(project_root: Option<&str>) -> String {
    let root = project_root.map(Path::new);
    xujing_templates::style_reference_for_extract(root)
}
