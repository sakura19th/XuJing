//! 确定性解析润色线程「【本轮拟写入】」：只保留 chapter_body。

use crate::body_write_block::parse_body_write_block;
use xujing_core::StateChanges;

/// 复用 body 拟写入解析，但丢弃非 chapter_body（写入 warnings）。
pub fn parse_polish_write_block(narrative: &str) -> StateChanges {
    let mut sc = parse_body_write_block(narrative);
    let mut kept = Vec::new();
    for c in sc.changes.drain(..) {
        if c.entity == "chapter_body" {
            kept.push(c);
        } else {
            sc.warnings.push(format!(
                "polish 线程丢弃非 chapter_body：{}/{}",
                c.entity, c.summary
            ));
        }
    }
    sc.changes = kept;
    sc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_keeps_only_chapter_body() {
        let narrative = r#"确认入库。

【本轮拟写入】
entity: chapter_body
chapter_no: 1
title: 夜雨
body: |
第一章正文很长很长很长很长很长很长很长很长很长很长

entity: item
name: 残卷
description: 不该写入
【拟写入结束】
"#;
        let sc = parse_polish_write_block(narrative);
        assert_eq!(sc.changes.len(), 1);
        assert_eq!(sc.changes[0].entity, "chapter_body");
        assert!(sc.warnings.iter().any(|w| w.contains("item")));
    }

    #[test]
    fn polish_no_block_empty() {
        assert!(parse_polish_write_block("本轮不写入").changes.is_empty());
    }
}
