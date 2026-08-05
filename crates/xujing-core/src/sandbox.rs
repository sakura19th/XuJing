//! `db_sandbox`：数据库能力边界。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DbSandbox {
    /// 仅允许读库。
    ReadOnly,
    /// 允许在项目库内按 schema 写世界状态（推荐日常）。
    #[default]
    WorkspaceWrite,
    /// 允许更危险操作（如任意 SQL）。
    DangerFullAccess,
}

impl DbSandbox {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
            Self::DangerFullAccess => "danger-full-access",
        }
    }

    pub fn allows_write(self) -> bool {
        matches!(self, Self::WorkspaceWrite | Self::DangerFullAccess)
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read-only" | "readonly" | "read_only" => Some(Self::ReadOnly),
            "workspace-write" | "workspace_write" | "workspace" => Some(Self::WorkspaceWrite),
            "danger-full-access" | "danger" | "full" => Some(Self::DangerFullAccess),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_write_allows_write() {
        assert!(DbSandbox::WorkspaceWrite.allows_write());
        assert!(!DbSandbox::ReadOnly.allows_write());
    }
}
