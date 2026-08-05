//! 拟写入块公共检测与提取。

pub const WRITE_BLOCK_START: &str = "【本轮拟写入】";
pub const WRITE_BLOCK_END: &str = "【拟写入结束】";

/// 是否含有完整起止标记的拟写入块（块体可为空字符串以外的内容）。
pub fn has_complete_write_block(narrative: &str) -> bool {
    let Some(start) = narrative.find(WRITE_BLOCK_START) else {
        return false;
    };
    let after = start + WRITE_BLOCK_START.len();
    narrative[after..].contains(WRITE_BLOCK_END)
}

/// 是否有未闭合拟写入（开了 `【本轮拟写入】` 但缺 `【拟写入结束】`）。
/// 流式截断常见形态；完整块返回 false。
pub fn has_incomplete_write_block(narrative: &str) -> bool {
    narrative.contains(WRITE_BLOCK_START) && !has_complete_write_block(narrative)
}

/// 提取正文中**所有**完整拟写入块体（非空）。顺序与出现顺序一致。
/// 一轮可有多个 `【本轮拟写入】…【拟写入结束】`，须全部生效。
pub fn extract_all_write_blocks(narrative: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = narrative[search_from..].find(WRITE_BLOCK_START) {
        let start = search_from + rel;
        let after = start + WRITE_BLOCK_START.len();
        let Some(end_rel) = narrative[after..].find(WRITE_BLOCK_END) else {
            break;
        };
        let body = narrative[after..after + end_rel].trim();
        if !body.is_empty() {
            blocks.push(body.to_string());
        }
        search_from = after + end_rel + WRITE_BLOCK_END.len();
    }
    blocks
}

/// 匹配 `key: value` 或 `key：value`（全角冒号）。
///
/// 字段名须为标识符：首字符 ASCII 字母或 `_`，其后字母/数字/`_`。
/// 拒绝纯数字键（如正文倒计时行 `04:50。`），避免截断多行 `body`。
pub fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    // 跳过明显非字段行（markdown 标题等）
    if line.starts_with('#') || (line.starts_with('-') && !line.contains(':')) {
        return None;
    }
    let (idx, sep_len) = if let Some(i) = line.find(':') {
        (i, 1)
    } else if let Some(i) = line.find('：') {
        (i, '：'.len_utf8())
    } else {
        return None;
    };
    let key = line[..idx].trim();
    if key.is_empty() || key.contains(' ') || key.contains('\t') {
        // 含空格的左侧多半是正文续行，不是字段名
        return None;
    }
    if !is_write_block_field_key(key) {
        return None;
    }
    let rest = line[idx + sep_len..].trim();
    Some((key, rest))
}

/// 拟写入字段名：首字符须为字母或 `_`（不得以数字开头）。
pub fn is_write_block_field_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_numeric_countdown_keys() {
        assert!(split_key_value("04:50。").is_none());
        assert!(split_key_value("01:12。").is_none());
        assert!(split_key_value("00:00").is_none());
    }

    #[test]
    fn accepts_normal_field_keys() {
        assert_eq!(split_key_value("body: |").unwrap(), ("body", "|"));
        assert_eq!(
            split_key_value("status: accepted").unwrap(),
            ("status", "accepted")
        );
        assert_eq!(
            split_key_value("chapter_no: 2").unwrap(),
            ("chapter_no", "2")
        );
        assert_eq!(split_key_value("_meta: x").unwrap(), ("_meta", "x"));
    }

    #[test]
    fn incomplete_vs_complete_write_block() {
        assert!(!has_incomplete_write_block("只有正文"));
        assert!(!has_complete_write_block("只有正文"));
        let open = format!("{WRITE_BLOCK_START}\nentity: scene\n");
        assert!(has_incomplete_write_block(&open));
        assert!(!has_complete_write_block(&open));
        let full = format!("{WRITE_BLOCK_START}\nentity: scene\n{WRITE_BLOCK_END}");
        assert!(!has_incomplete_write_block(&full));
        assert!(has_complete_write_block(&full));
    }
}
