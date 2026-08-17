//! 提取源文件路径解析：防止 `../` / 绝对路径逃出 `extractor/`。

use std::path::{Path, PathBuf};

/// 解析 `extractor/` 下的源文件路径。
///
/// - `allow_absolute = false`（Web）：只允许纯文件名，拼到 `extractor_root` 下。
/// - `allow_absolute = true`（CLI）：绝对路径仍允许（本机用户显式指定）；相对路径同样只允许纯文件名。
pub fn resolve_extractor_file(
    extractor_root: &Path,
    file: &str,
    allow_absolute: bool,
) -> Result<PathBuf, String> {
    let file = file.trim();
    if file.is_empty() {
        return Err("文件名为空".into());
    }
    if file.contains('\0') {
        return Err("文件名含非法字符".into());
    }

    let as_path = PathBuf::from(file);
    if as_path.is_absolute() {
        if !allow_absolute {
            return Err("只允许项目 extractor/ 下的纯文件名，禁止绝对路径".into());
        }
        if !as_path.is_file() {
            return Err(format!("找不到文件：{}", as_path.display()));
        }
        return Ok(as_path);
    }

    // 相对路径：只允许纯文件名（禁 / \ ..）
    if file.contains('/') || file.contains('\\') {
        return Err("文件名须为 extractor/ 下的纯文件名，不支持子目录或路径穿越".into());
    }
    if file == "." || file == ".." {
        return Err("文件名禁止为 . 或 ..".into());
    }
    // 再挡一层：Path 组件里若出现 ParentDir
    for comp in as_path.components() {
        use std::path::Component;
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err("文件名须为 extractor/ 下的纯文件名，不支持路径穿越".into());
            }
        }
    }

    let candidate = extractor_root.join(file);
    if !candidate.is_file() {
        return Err(format!(
            "找不到文件：{}（相对路径相对于 {}）",
            candidate.display(),
            extractor_root.display()
        ));
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn bare_filename_ok() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("novel.txt"), "hello").unwrap();
        let p = resolve_extractor_file(root, "novel.txt", false).unwrap();
        assert_eq!(p, root.join("novel.txt"));
    }

    #[test]
    fn reject_parent_traversal_web() {
        let dir = tempdir().unwrap();
        let err = resolve_extractor_file(dir.path(), "../secret.txt", false).unwrap_err();
        assert!(err.contains("纯文件名") || err.contains("路径"), "{err}");
    }

    #[test]
    fn reject_absolute_web() {
        let dir = tempdir().unwrap();
        let abs = dir.path().join("outside.txt");
        fs::write(&abs, "x").unwrap();
        let err = resolve_extractor_file(dir.path(), abs.to_str().unwrap(), false).unwrap_err();
        assert!(err.contains("绝对路径"), "{err}");
    }

    #[test]
    fn allow_absolute_cli() {
        let dir = tempdir().unwrap();
        let abs = dir.path().join("outside.txt");
        fs::write(&abs, "x").unwrap();
        let p = resolve_extractor_file(dir.path(), abs.to_str().unwrap(), true).unwrap();
        assert_eq!(p, abs);
    }

    #[test]
    fn reject_slash_relative() {
        let dir = tempdir().unwrap();
        let err = resolve_extractor_file(dir.path(), "sub/novel.txt", false).unwrap_err();
        assert!(err.contains("纯文件名"), "{err}");
    }

    #[test]
    fn reject_dotdot_name() {
        let dir = tempdir().unwrap();
        let err = resolve_extractor_file(dir.path(), "..", true).unwrap_err();
        assert!(err.contains(".."), "{err}");
    }
}
