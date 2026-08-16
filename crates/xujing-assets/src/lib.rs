//! 虚静内置资源（templates / config / web 静态）内嵌 + 首启解压。
//!
//! 资源由 `build.rs` 在编译期生成清单并 `include_bytes!` 内嵌；运行期幂等解压到
//! `~/.xujing/assets/<版本>/`，作为各加载逻辑「项目覆盖 → 开发树 → 当前目录」之后的最终回退。

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tracing::warn;

/// 资源版本随 crate 版本（workspace 版本）走，升级即重新解压。
///
/// ⚠️ 版本号是资源的失效键：assets 只在版本号变化时才重解压（`.complete` 幂等短路）。
/// 因此**任何**对 templates/config/web 静态的改动，都必须同步 bump workspace 版本第三位
/// （0.1.X → 0.1.(X+1)），否则已解压目录不覆盖、继续用旧资源。历史坑：整章写章、
/// 维护删除等改动曾因未 bump 版本导致旧「按拍」资源残留、运行时仍走按拍。
const ASSETS_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 进程内记忆化解压结果：首启只解压一次，同进程多线程并发调用由 OnceLock 串行化，
/// 避免共用同一 pid 命名的临时目录互相覆盖。
static EXTRACTED: OnceLock<Option<PathBuf>> = OnceLock::new();

/// 解压后的资源根目录（幂等）。home 不可写等失败场景返回 `None`，调用方降级到项目覆盖。
pub fn ensure_extracted() -> Option<PathBuf> {
    EXTRACTED
        .get_or_init(|| {
            let root = assets_root()?;
            let extracted = ensure_extracted_into(root.clone());
            if extracted.is_some() {
                if let Some(parent) = root.parent() {
                    prune_other_versions(parent);
                }
            }
            extracted
        })
        .clone()
}

fn assets_root() -> Option<PathBuf> {
    dirs::home_dir()
        .map(|h| h.join(".xujing").join("assets").join(ASSETS_VERSION))
}

fn ensure_extracted_into(root: PathBuf) -> Option<PathBuf> {
    let marker = root.join(".complete");
    if marker.is_file() {
        return Some(root);
    }

    let parent = root.parent()?;
    let tmp = parent.join(format!(
        ".{}-tmp-{}",
        root.file_name()?.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = extract_into(&tmp) {
        warn!("[xujing-assets] 资源解压失败: {e}；依赖项目内覆盖继续运行");
        let _ = std::fs::remove_dir_all(&tmp);
        return None;
    }

    match std::fs::rename(&tmp, &root) {
        Ok(()) => Some(root),
        Err(e) => {
            // 目标已存在说明另一进程已完成，可用则用
            if marker.is_file() {
                let _ = std::fs::remove_dir_all(&tmp);
                Some(root)
            } else {
                // 无 marker 的残留半成品目录：清掉后重试一次，避免永远卡死
                let _ = std::fs::remove_dir_all(&root);
                if std::fs::rename(&tmp, &root).is_ok() {
                    Some(root)
                } else {
                    warn!("[xujing-assets] 资源落盘失败: {e}");
                    let _ = std::fs::remove_dir_all(&tmp);
                    None
                }
            }
        }
    }
}

/// 删除 `~/.xujing/assets/` 下旧版本资源目录；失败忽略（可能另一进程正在用）。
fn prune_other_versions(assets_parent: &Path) {
    let Ok(entries) = std::fs::read_dir(assets_parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else { continue };
        if name != ASSETS_VERSION && is_version_like(name) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// 形如 `0.1.0`（仅数字与点、至少一个点）的目录名，避免误删用户手放的其他目录。
fn is_version_like(name: &str) -> bool {
    name.contains('.') && name.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn extract_into(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    for (rel, bytes) in ASSET_FILES {
        let dest = root.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dest, bytes)?;
    }
    std::fs::write(root.join(".complete"), b"ok")
}

/// 内嵌模板目录（解压后）。
pub fn templates_dir() -> Option<PathBuf> {
    ensure_extracted().map(|r| r.join("templates"))
}

/// 内嵌配置目录（解压后）。
pub fn config_dir() -> Option<PathBuf> {
    ensure_extracted().map(|r| r.join("config"))
}

/// 内嵌 Web 静态目录（解压后）。
pub fn static_dir() -> Option<PathBuf> {
    ensure_extracted().map(|r| r.join("static"))
}

/// 配置文件候选路径：项目 `config/` → 源码树仓库 `config/` → 内嵌解压 `config/`。
///
/// 源码树候选基于本 crate 的 manifest（`crates/xujing-assets`）回溯仓库根，
/// 与各调用方 crate 自行回溯的结果一致；安装态（无源码树）落到内嵌解压目录。
pub fn config_candidates(project_root: &Path, file: &str) -> Vec<PathBuf> {
    let mut v = vec![
        project_root.join("config").join(file),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config")
            .join(file),
    ];
    if let Some(cfg) = config_dir() {
        v.push(cfg.join(file));
    }
    v
}

/// 直接按相对路径（如 `templates/hello.jinja`）取内嵌内容，无需落盘。
pub fn get(rel: &str) -> Option<&'static [u8]> {
    ASSET_FILES.iter().find(|(k, _)| *k == rel).map(|(_, b)| *b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_embedded() {
        assert!(ASSET_FILES.len() > 10, "expected embedded assets");
        assert!(ASSET_FILES.iter().any(|(k, _)| k == &"templates/hello.jinja"));
        assert!(ASSET_FILES.iter().any(|(k, _)| k == &"static/index.html"));
        assert!(ASSET_FILES.iter().any(|(k, _)| k == &"config/craft_types.json"));
    }

    #[test]
    fn extract_into_writes_all_assets() {
        let tmp = std::env::temp_dir().join(format!("xujing-assets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        extract_into(&tmp).unwrap();
        assert!(tmp.join("templates/hello.jinja").is_file());
        assert!(tmp.join("static/index.html").is_file());
        assert!(tmp.join("config/craft_types.json").is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ensure_extracted_into_is_idempotent() {
        let root = std::env::temp_dir().join(format!(
            "xujing-assets-ensure-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").replace([':', '\\'], "_")
        ));
        let _ = std::fs::remove_dir_all(&root);
        let first = ensure_extracted_into(root.clone()).expect("extract");
        assert!(first.join(".complete").is_file());
        assert!(first.join("templates/hello.jinja").is_file());
        assert!(first.join("static/index.html").is_file());
        assert!(first.join("config/craft_types.json").is_file());
        let second = ensure_extracted_into(root.clone()).expect("idempotent");
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_root_without_marker_is_healed() {
        let root =
            std::env::temp_dir().join(format!("xujing-assets-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // 模拟上次解压中断：目录存在但没有 .complete
        std::fs::create_dir_all(root.join("templates")).unwrap();
        std::fs::write(root.join("templates/hello.jinja"), "stale").unwrap();
        let got = ensure_extracted_into(root.clone()).expect("heal stale root");
        assert!(got.join(".complete").is_file());
        // 半成品内容被完整重写，而非沿用旧文件
        let hello = std::fs::read_to_string(got.join("templates/hello.jinja")).unwrap();
        assert_ne!(hello, "stale");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_removes_only_other_versions() {
        let parent =
            std::env::temp_dir().join(format!("xujing-assets-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(parent.join(ASSETS_VERSION)).unwrap();
        std::fs::create_dir_all(parent.join("0.0.1")).unwrap();
        std::fs::create_dir_all(parent.join("notes")).unwrap();
        std::fs::write(parent.join("readme.txt"), "x").unwrap();
        prune_other_versions(&parent);
        assert!(parent.join(ASSETS_VERSION).is_dir());
        assert!(!parent.join("0.0.1").exists());
        assert!(parent.join("notes").is_dir());
        assert!(parent.join("readme.txt").is_file());
        let _ = std::fs::remove_dir_all(&parent);
    }
}
