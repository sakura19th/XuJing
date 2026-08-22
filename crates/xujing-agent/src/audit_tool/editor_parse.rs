//! editor_parse

/// 修复路由一条：目标 agent + 问题 + 证据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixRouteItem {
    pub agent: String,
    pub issue: String,
    pub evidence: String,
}

pub(super) const FIX_ROUTE_AGENTS: &[&str] = &[
    "worldbuild",
    "outline",
    "body",
    "character",
    "shuangdian",
    "maintain",
];

/// 从【修复路由】…【修复路由结束】解析派修条目。
pub fn parse_fix_routes(report: &str) -> Vec<FixRouteItem> {
    let start = report.find("【修复路由】");
    let end = report.find("【修复路由结束】");
    let (Some(s), Some(e)) = (start, end) else {
        return Vec::new();
    };
    if e <= s {
        return Vec::new();
    }
    let block = &report[s + "【修复路由】".len()..e];
    let mut out = Vec::new();
    for line in block.lines() {
        let line = line.trim();
        if line.is_empty() || line.contains("本轮无必修") {
            continue;
        }
        // 去序号前缀：`1. ` / `1、` / `- `
        let mut rest = line;
        if let Some(pos) = rest.find(['.', '、', ')', '）']) {
            let head = &rest[..pos];
            if head
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ' || c == '(' || c == '（')
                || head.trim().chars().all(|c| c.is_ascii_digit())
            {
                rest = rest[pos + 1..].trim();
            }
        }
        if let Some(stripped) = rest.strip_prefix('-') {
            rest = stripped.trim();
        }
        let parts: Vec<&str> = rest.splitn(3, '—').map(|p| p.trim()).collect();
        let parts = if parts.len() < 2 {
            rest.splitn(3, '-')
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        } else {
            parts
        };
        if parts.is_empty() {
            continue;
        }
        let agent_raw = parts[0]
            .split_whitespace()
            .next()
            .unwrap_or(parts[0])
            .trim()
            .to_ascii_lowercase();
        if !FIX_ROUTE_AGENTS.contains(&agent_raw.as_str()) {
            continue;
        }
        let issue = parts.get(1).copied().unwrap_or("").to_string();
        let evidence = parts.get(2).copied().unwrap_or("").to_string();
        if issue.is_empty() && evidence.is_empty() {
            continue;
        }
        out.push(FixRouteItem {
            agent: agent_raw,
            issue,
            evidence,
        });
    }
    out
}

/// 从【入库建议】…【入库建议结束】解析是否通过与理由。
/// `Some((true, reason))` = 通过；`Some((false, reason))` = 不通过；无块则 `None`。
pub fn parse_commit_advice(report: &str) -> Option<(bool, String)> {
    let start = report.find("【入库建议】")?;
    let end = report.find("【入库建议结束】")?;
    if end <= start {
        return None;
    }
    let block = report[start + "【入库建议】".len()..end].trim();
    if block.is_empty() {
        return None;
    }
    let first_line = block.lines().next().unwrap_or(block).trim();
    let reason = if let Some((_, rest)) = first_line.split_once('—') {
        rest.trim().to_string()
    } else if let Some((_, rest)) = first_line.split_once('-') {
        let rest = rest.trim();
        if rest.is_empty() {
            block.to_string()
        } else {
            rest.to_string()
        }
    } else {
        block.to_string()
    };
    // 「不通过」优先于「通过」，避免「不通过」被误判。
    let approved = first_line.contains("通过") && !first_line.contains("不通过");
    Some((approved, reason))
}

/// 优先抽取【修改草案】块；无则返回全文截断。
pub fn extract_fix_draft(text: &str, max_chars: usize) -> String {
    let start = text.find("【修改草案】");
    let end = text.find("【修改草案结束】");
    let body = if let (Some(s), Some(e)) = (start, end) {
        if e > s {
            text[s + "【修改草案】".len()..e].trim().to_string()
        } else {
            text.trim().to_string()
        }
    } else {
        text.trim().to_string()
    };
    truncate_chars(&body, max_chars)
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let truncated: String = s.chars().take(max_chars).collect();
    format!("{truncated}…（已截断）")
}
