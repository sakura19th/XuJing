use anyhow::Result;
use std::fs;
use std::path::Path;
use xujing_core::INSTRUCTION_BYTE_LIMIT;

use crate::config::{ensure_global_dir, global_dir};

pub struct LoadedInstructions {
    pub combined: String,
    pub truncated: bool,
}

/// 全局 AGENTS.md + 项目 PROJECT/WORLD/NARRATIVE.md；近路径覆盖靠拼接顺序（全局在前，项目在后强调）。
pub fn load_instructions(project_root: &Path) -> Result<LoadedInstructions> {
    ensure_global_dir()?;
    let mut parts = Vec::new();

    let global = global_dir().join("AGENTS.md");
    if global.exists() {
        parts.push(format!(
            "## 全局指令\n{}",
            fs::read_to_string(&global).unwrap_or_default()
        ));
    }

    for (label, file) in [
        ("项目设定", "PROJECT.md"),
        ("世界观", "WORLD.md"),
        ("叙事约束", "NARRATIVE.md"),
    ] {
        let p = project_root.join(file);
        if p.exists() {
            parts.push(format!(
                "## {label}\n{}",
                fs::read_to_string(&p).unwrap_or_default()
            ));
        }
    }

    let mut combined = parts.join("\n\n");
    let mut truncated = false;
    if combined.len() > INSTRUCTION_BYTE_LIMIT {
        combined.truncate(INSTRUCTION_BYTE_LIMIT);
        combined.push_str("\n\n…（指令已截断至 32KiB）");
        truncated = true;
    }

    Ok(LoadedInstructions {
        combined,
        truncated,
    })
}
