//! 项目根 `reference/` 目录：项目参考文档（世界观/设定/时间线等）按需阅读。
//!
//! 与 style_reference.txt（单文件硬加载、只管文风）不同：本目录为多文档、
//! 仅注入目录清单，全文由 `reference_read` tool 按需读取，控制上下文体积。
//! 文档直接平铺在 `reference/` 下，不支持子目录。

use crate::style_ref::decode_text_bytes;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// 项目参考文档目录名（项目根下）。
pub const REFERENCE_DIRNAME: &str = "reference";
/// 单篇参考文档读取上限（字符数，约 40k 字量级）。
pub const REFERENCE_MAX_CHARS: usize = 40_000;
/// 目录清单首行摘要截断长度。
const SUMMARY_MAX_CHARS: usize = 80;
/// 摘要仅读文件头部字节，避免为大文件整读。
const SUMMARY_READ_BYTES: usize = 8192;

/// 目录清单条目。
#[derive(Debug, Clone, Serialize)]
pub struct ReferenceDocEntry {
    /// `reference/` 下的文件名（平铺，不含路径分隔符）。
    pub name: String,
    /// 文件字节数。
    pub bytes: u64,
    /// 首个非空行摘要（截断至 80 字）。
    pub summary: String,
}

fn is_supported_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("txt") | Some("md") | Some("html") | Some("htm")
    )
}

fn is_html_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("html") | Some("htm")
    )
}

/// 块级开始标签（其后补换行，把 HTML 排版转成可读段落）。
fn is_block_start_tag(low: &str) -> bool {
    [
        "<p", "<div", "<li", "<br", "<tr", "<td", "<h1", "<h2", "<h3", "<h4", "<h5",
        "<h6", "<ul", "<ol", "<table", "<section", "<article",
    ]
    .iter()
    .any(|b| low.starts_with(b))
}

/// 简单 HTML→纯文本：去注释 / script / style / head 块、去标签、
/// 块级标签换行、解常见实体、压缩空白行。
pub(crate) fn html_to_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while !rest.is_empty() {
        match rest.find('<') {
            None => {
                out.push_str(rest);
                break;
            }
            Some(pos) => {
                out.push_str(&rest[..pos]);
                let tag = &rest[pos..];
                let low = tag.to_lowercase();
                if low.starts_with("<!--") {
                    match tag.find("-->") {
                        Some(e) => rest = &tag[e + 3..],
                        None => break,
                    }
                } else if low.starts_with("<script") {
                    match tag.find("</script") {
                        Some(e) => rest = &tag[e..],
                        None => break,
                    }
                } else if low.starts_with("<style") {
                    match tag.find("</style") {
                        Some(e) => rest = &tag[e..],
                        None => break,
                    }
                } else if low.starts_with("<head") {
                    match tag.find("</head") {
                        Some(e) => rest = &tag[e..],
                        None => break,
                    }
                } else {
                    if is_block_start_tag(&low) {
                        out.push('\n');
                    }
                    match tag.find('>') {
                        Some(e) => rest = &tag[e + 1..],
                        None => break,
                    }
                }
            }
        }
    }
    for (from, to) in [
        ("&nbsp;", " "),
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&ldquo;", "“"),
        ("&rdquo;", "”"),
        ("&hellip;", "…"),
        ("&mdash;", "—"),
    ] {
        out = out.replace(from, to);
    }
    let mut cleaned = String::with_capacity(out.len());
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !cleaned.is_empty() && !cleaned.ends_with("\n\n") {
                cleaned.push('\n');
            }
        } else {
            cleaned.push_str(t);
            cleaned.push('\n');
        }
    }
    cleaned.trim().to_string()
}

fn is_readme(path: &Path) -> bool {
    matches!(
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("readme")
    )
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

fn first_nonempty_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(SUMMARY_MAX_CHARS)
        .collect()
}

fn human_bytes(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1}MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.1}KB", b as f64 / 1024.0)
    } else {
        format!("{b}B")
    }
}

/// 列出 `reference/` 下平铺的参考文档（排除 README 与隐藏文件），按文件名排序。
pub fn list_reference_docs(project_root: Option<&Path>) -> Vec<ReferenceDocEntry> {
    let Some(root) = project_root else {
        return Vec::new();
    };
    let dir = root.join(REFERENCE_DIRNAME);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(meta) = e.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if !is_supported_ext(&p) || is_readme(&p) || is_hidden(&p) {
            continue;
        }
        let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let head = std::fs::read(&p)
            .ok()
            .map(|b| b.into_iter().take(SUMMARY_READ_BYTES).collect::<Vec<_>>())
            .and_then(|b| decode_text_bytes(&b).ok())
            .map(|s| if is_html_ext(&p) { html_to_text(&s) } else { s })
            .unwrap_or_default();
        out.push(ReferenceDocEntry {
            name,
            bytes: meta.len(),
            summary: first_nonempty_line(&head),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 组装上下文注入块：目录清单 + 按需读取提示；目录不存在/为空时给一句提示。
pub fn render_reference_block(project_root: Option<&Path>) -> String {
    let docs = list_reference_docs(project_root);
    if docs.is_empty() {
        return "【项目参考文档 reference/】目录不存在或为空。可把世界观、势力、时间线、角色设定等文档放进项目根 reference/ 下（.txt/.md/.html）；需要核对设定时由用户提供或另行建立。"
            .into();
    }
    let lines = docs
        .iter()
        .map(|d| {
            if d.summary.is_empty() {
                format!("- {}（{}）", d.name, human_bytes(d.bytes))
            } else {
                format!("- {}：{}", d.name, d.summary)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "【项目参考文档 reference/ · 按需阅读】\n{lines}\n\n以上仅目录清单（已排除 README）。当用户提及或写作需要核对世界观/设定/设定冲突时，调用 reference_read 读取对应文档全文再下结论，勿凭空猜测。"
    )
}

/// 校验 `reference/` 下文件名为纯文件名（禁止路径分隔符/绝对路径/`..`/NUL）。
fn resolve_doc_path(project_root: &Path, file: &str) -> Result<PathBuf, String> {
    let file = file.trim();
    if file.is_empty() {
        return Err("file 为空".into());
    }
    if file.contains('\0') {
        return Err("file 含非法字符".into());
    }
    if file.contains('/') || file.contains('\\') {
        return Err("file 须为 reference/ 下的纯文件名，不支持子目录或路径".into());
    }
    if file == ".." {
        return Err("file 禁止为 ..".into());
    }
    Ok(project_root.join(REFERENCE_DIRNAME).join(file))
}

/// 读取单篇参考文档全文（供 reference_read tool 复用）。
/// UTF-8 优先回退 GBK；超限截断并标注；非法路径/不存在/为空返回 Err。
pub fn load_reference_doc(project_root: Option<&Path>, file: &str) -> Result<String, String> {
    let Some(root) = project_root else {
        return Err("未提供项目根，无法读取 reference/".into());
    };
    let full = resolve_doc_path(root, file)?;
    if !full.is_file() {
        return Err(format!("参考文档不存在：{file}（须在项目 reference/ 目录下）"));
    }
    let bytes = std::fs::read(&full).map_err(|e| format!("读取参考文档失败：{e}"))?;
    let raw = decode_text_bytes(&bytes).map_err(|e| format!("解码参考文档失败：{e}"))?;
    let content = if is_html_ext(&full) {
        html_to_text(&raw)
    } else {
        raw
    };
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(format!("参考文档 {file} 为空"));
    }
    let (text, truncated) = if trimmed.chars().count() > REFERENCE_MAX_CHARS {
        let cut: String = trimmed.chars().take(REFERENCE_MAX_CHARS).collect();
        (
            format!("{cut}\n…（已截断，上限 {REFERENCE_MAX_CHARS} 字）"),
            true,
        )
    } else {
        (trimmed.to_string(), false)
    };
    let trunc_note = if truncated { "（已截断）" } else { "" };
    Ok(format!("【{file}{trunc_note}】\n{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn setup_docs(dir: &Path) {
        let ref_dir = dir.join(REFERENCE_DIRNAME);
        fs::create_dir_all(&ref_dir).unwrap();
        fs::write(
            ref_dir.join("README.txt"),
            "本段不应出现在清单",
        )
        .unwrap();
        fs::write(
            ref_dir.join("势力.md"),
            "# 势力\n天渊帝国\n大陆唯一王朝。",
        )
        .unwrap();
        fs::write(ref_dir.join("主角.txt"), "主角\n林澈，剑修。")
            .unwrap();
        fs::write(
            ref_dir.join("世界观.html"),
            "<!doctype html><head><title>世界观</title></head><body><h1>都市高武</h1><p>灵气复苏</p><ul><li>境界：黄阶</li></ul></body>",
        )
        .unwrap();
        fs::write(ref_dir.join("ignored.tmp"), "不支持扩展名").unwrap();
        fs::write(ref_dir.join(".hidden.txt"), "隐藏文件").unwrap();
        // 子目录不扫描
        fs::create_dir_all(ref_dir.join("worldview")).unwrap();
        fs::write(ref_dir.join("worldview").join("ignore.md"), "子目录内容").unwrap();
    }

    #[test]
    fn missing_dir_is_empty() {
        let dir = tempdir().unwrap();
        assert!(list_reference_docs(Some(dir.path())).is_empty());
        let block = render_reference_block(Some(dir.path()));
        assert!(block.contains("reference"));
    }

    #[test]
    fn lists_flat_files_excludes_readme_hidden_and_subdirs() {
        let dir = tempdir().unwrap();
        setup_docs(dir.path());
        let docs = list_reference_docs(Some(dir.path()));
        let names: Vec<&str> = docs.iter().map(|d| d.name.as_str()).collect();
        assert!(names.contains(&"势力.md"));
        assert!(names.contains(&"主角.txt"));
        assert!(names.contains(&"世界观.html"));
        assert!(!names.iter().any(|n| n.contains("README")));
        assert!(!names.iter().any(|n| n.contains("ignored.tmp")));
        assert!(!names.iter().any(|n| n.contains(".hidden")));
        assert!(!names.iter().any(|n| n.contains("worldview")));
        let wv = docs.iter().find(|d| d.name == "势力.md").unwrap();
        assert!(wv.summary.contains("势力"));
        assert!(wv.bytes > 0);
        // html 摘要应去除标签，取首个非空文本行
        let html = docs.iter().find(|d| d.name == "世界观.html").unwrap();
        assert_eq!(html.summary, "都市高武", "html 摘要应去标签: {}", html.summary);
    }

    #[test]
    fn render_block_includes_catalog() {
        let dir = tempdir().unwrap();
        setup_docs(dir.path());
        let block = render_reference_block(Some(dir.path()));
        assert!(block.contains("势力.md"));
        assert!(block.contains("主角.txt"));
        assert!(block.contains("reference_read"));
        assert!(!block.contains("README.txt"));
        assert!(!block.contains("ignored.tmp"));
    }

    #[test]
    fn loads_utf8_doc_content() {
        let dir = tempdir().unwrap();
        setup_docs(dir.path());
        let text = load_reference_doc(Some(dir.path()), "主角.txt").unwrap();
        assert!(text.contains("林澈"));
        assert!(!text.contains("已截断"));
    }

    #[test]
    fn loads_html_doc_content_stripped() {
        let dir = tempdir().unwrap();
        setup_docs(dir.path());
        let text = load_reference_doc(Some(dir.path()), "世界观.html").unwrap();
        assert!(text.contains("都市高武"));
        assert!(text.contains("灵气复苏"));
        assert!(text.contains("黄阶"));
        assert!(!text.contains("<html") && !text.contains("<h1>"), "html 应去标签: {text}");
    }

    #[test]
    fn html_to_text_skips_script_style_and_comments() {
        let raw = "<html><head><title>t</title></head><body>\
        <script>var a=1;</script><style>.x{color:red}</style>\
        <!-- 注释 -->正文&nbsp;&amp;&lt;ok&gt;\
        <div>第二段</div></body></html>";
        let t = html_to_text(raw);
        assert!(t.contains("正文"));
        assert!(t.contains("第二段"));
        assert!(!t.contains("var a"));
        assert!(!t.contains(".x{"));
        assert!(!t.contains("<!--"));
        assert!(!t.contains("&nbsp;"));
    }

    #[test]
    fn truncates_long_doc() {
        let dir = tempdir().unwrap();
        let ref_dir = dir.path().join(REFERENCE_DIRNAME);
        fs::create_dir_all(&ref_dir).unwrap();
        let long: String = "字".repeat(REFERENCE_MAX_CHARS + 100);
        fs::write(ref_dir.join("long.txt"), &long).unwrap();
        let text = load_reference_doc(Some(dir.path()), "long.txt").unwrap();
        assert!(text.contains("已截断"));
    }

    #[test]
    fn rejects_path_traversal_and_absolute() {
        let dir = tempdir().unwrap();
        setup_docs(dir.path());
        assert!(load_reference_doc(Some(dir.path()), "../style_reference.txt").is_err());
        assert!(load_reference_doc(Some(dir.path()), "a/../../b.txt").is_err());
        assert!(load_reference_doc(Some(dir.path()), "worldview/势力.md").is_err());
        assert!(load_reference_doc(Some(dir.path()), "C:\\tmp\\x.txt").is_err());
        assert!(load_reference_doc(Some(dir.path()), "").is_err());
        assert!(load_reference_doc(Some(dir.path()), "no_such.txt").is_err());
        assert!(load_reference_doc(Some(dir.path()), "..").is_err());
    }
}
