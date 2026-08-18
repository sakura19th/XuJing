//! `xujing.toml` `[extractor].dir`：必须是项目内相对目录。

use super::*;
use std::path::Component;

/// 规范化并校验相对项目根的提取目录（禁绝对路径与 `..`）。
pub fn validate_extractor_dir(dir: &str) -> Result<String> {
    let dir = dir.trim();
    if dir.is_empty() {
        bail!("extractor.dir 不能为空");
    }
    if dir.contains('\0') {
        bail!("extractor.dir 含非法字符");
    }
    let path = Path::new(dir);
    if path.is_absolute() {
        bail!("extractor.dir 须为相对项目根的目录，禁止绝对路径");
    }
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if s == ".." {
                    bail!("extractor.dir 禁止路径穿越");
                }
                parts.push(s.into_owned());
            }
            Component::CurDir => {}
            _ => bail!("extractor.dir 禁止路径穿越或盘符"),
        }
    }
    if parts.is_empty() {
        bail!("extractor.dir 不能为 .");
    }
    Ok(parts.join("/"))
}

fn path_is_within(root: &Path, child: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let Ok(child) = child.canonicalize() else {
        return false;
    };
    child.starts_with(&root)
}

/// 解析项目内的 extractor 根目录。目录尚不存在时只做字符串校验并拼接。
pub fn resolve_extractor_root(project_root: &Path, dir: &str) -> Result<PathBuf> {
    let rel = validate_extractor_dir(dir)?;
    let candidate = project_root.join(&rel);
    if candidate.exists() {
        if !path_is_within(project_root, &candidate) {
            bail!("extractor.dir 必须落在项目目录内：{rel}");
        }
        return candidate
            .canonicalize()
            .with_context(|| format!("canonicalize {}", candidate.display()));
    }
    Ok(candidate)
}
