//! 写回决策：沙箱 × 审批 × 操作危险等级。

use crate::{ApprovalPolicy, DbSandbox};

/// 写回操作危险等级（白名单 schema 写为 Safe）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOpKind {
    /// 经仓库白名单写世界状态 / outputs。
    SchemaSafe,
    /// 任意 SQL 等危险操作（M2 不执行，仅用于决策）。
    Dangerous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritebackDecision {
    /// 自动 commit。
    Auto,
    /// TUI 需确认。
    NeedConfirm,
    /// 拒绝写回。
    Forbidden,
}

/// 依据沙箱 × 审批 × 操作种类决定是否写回。
pub fn decide_writeback(
    sandbox: DbSandbox,
    policy: ApprovalPolicy,
    op: WriteOpKind,
) -> WritebackDecision {
    match sandbox {
        DbSandbox::ReadOnly => WritebackDecision::Forbidden,
        DbSandbox::WorkspaceWrite => match op {
            WriteOpKind::Dangerous => match policy {
                ApprovalPolicy::Never => WritebackDecision::Forbidden, // workspace 内仍禁止任意 SQL
                ApprovalPolicy::OnRequest | ApprovalPolicy::Untrusted => {
                    WritebackDecision::Forbidden
                }
            },
            WriteOpKind::SchemaSafe => match policy {
                ApprovalPolicy::Never => WritebackDecision::Auto,
                ApprovalPolicy::OnRequest => WritebackDecision::Auto,
                ApprovalPolicy::Untrusted => WritebackDecision::NeedConfirm,
            },
        },
        DbSandbox::DangerFullAccess => match op {
            WriteOpKind::SchemaSafe => match policy {
                ApprovalPolicy::Never | ApprovalPolicy::OnRequest => WritebackDecision::Auto,
                ApprovalPolicy::Untrusted => WritebackDecision::NeedConfirm,
            },
            WriteOpKind::Dangerous => match policy {
                ApprovalPolicy::Never => WritebackDecision::Auto,
                ApprovalPolicy::OnRequest | ApprovalPolicy::Untrusted => {
                    WritebackDecision::NeedConfirm
                }
            },
        },
    }
}

/// 自然语言 diff 摘要（供确认 UI）。
pub fn pending_diff_summary(narrative_preview: &str, change_summaries: &[String]) -> String {
    let mut lines = Vec::new();
    let preview: String = narrative_preview.chars().take(120).collect();
    lines.push(format!("叙事预览: {preview}…"));
    if change_summaries.is_empty() {
        lines.push("状态变更: （无；仍将写入本回合叙事）".into());
    } else {
        lines.push("状态变更（含正文预览）:".into());
        for s in change_summaries {
            lines.push(format!("  - {s}"));
        }
    }
    lines.push("确认写回？ [y/Enter] 确认  [n/Esc] 丢弃".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_matrix() {
        assert_eq!(
            decide_writeback(
                DbSandbox::ReadOnly,
                ApprovalPolicy::OnRequest,
                WriteOpKind::SchemaSafe
            ),
            WritebackDecision::Forbidden
        );
        assert_eq!(
            decide_writeback(
                DbSandbox::WorkspaceWrite,
                ApprovalPolicy::OnRequest,
                WriteOpKind::SchemaSafe
            ),
            WritebackDecision::Auto
        );
        assert_eq!(
            decide_writeback(
                DbSandbox::WorkspaceWrite,
                ApprovalPolicy::Untrusted,
                WriteOpKind::SchemaSafe
            ),
            WritebackDecision::NeedConfirm
        );
        assert_eq!(
            decide_writeback(
                DbSandbox::WorkspaceWrite,
                ApprovalPolicy::Never,
                WriteOpKind::SchemaSafe
            ),
            WritebackDecision::Auto
        );
        assert_eq!(
            decide_writeback(
                DbSandbox::WorkspaceWrite,
                ApprovalPolicy::OnRequest,
                WriteOpKind::Dangerous
            ),
            WritebackDecision::Forbidden
        );
        assert_eq!(
            decide_writeback(
                DbSandbox::DangerFullAccess,
                ApprovalPolicy::OnRequest,
                WriteOpKind::Dangerous
            ),
            WritebackDecision::NeedConfirm
        );
    }
}
