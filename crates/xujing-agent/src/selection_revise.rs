//! Web 选区改写：路由 body/polish + 解析改后片段。

/// 按修改意见启发式选择域 Agent；两边都无或都命中时默认 `polish`。
pub fn route_selection_agent(instruction: &str) -> &'static str {
    let t = instruction.trim();
    if t.is_empty() {
        return "polish";
    }
    let polish_hit = [
        "润色",
        "通顺",
        "降AI",
        "降ai",
        "降Ai",
        "文风",
        "句式",
        "节奏",
        "啰嗦",
        "打散",
        "重排",
        "AI味",
        "ai味",
        "Ai味",
    ]
    .iter()
    .any(|k| t.contains(k));
    let body_hit = [
        "情节", "对白", "补戏", "设定", "因果", "人物", "解释", "冲突", "爽点", "改戏",
    ]
    .iter()
    .any(|k| t.contains(k));
    match (polish_hit, body_hit) {
        (false, true) => "body",
        _ => "polish",
    }
}

/// 从标记块中抽取内容：`start` … `end`。
pub fn extract_marked_block(text: &str, start: &str, end: &str) -> Option<String> {
    let i = text.find(start)?;
    let rest = &text[i + start.len()..];
    let j = rest.find(end)?;
    Some(rest[..j].trim().to_string())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionReviseParsed {
    pub craft_block: Option<String>,
    pub modify_summary: Option<String>,
    pub revised_fragment: Option<String>,
}

/// 解析选区改写模型输出。
pub fn parse_selection_revise_output(raw: &str) -> SelectionReviseParsed {
    SelectionReviseParsed {
        craft_block: extract_marked_block(raw, "【技法】", "【技法结束】"),
        modify_summary: extract_marked_block(raw, "【修改】", "【修改结束】"),
        revised_fragment: extract_marked_block(raw, "【改后片段】", "【改后片段结束】"),
    }
}

/// 在章正文中定位选中片段；优先 before+selected+after，其次唯一 selected。
pub fn locate_selection_in_body(
    body: &str,
    selected_text: &str,
    before: &str,
    after: &str,
) -> Result<(usize, usize), String> {
    let selected = selected_text;
    if selected.is_empty() {
        return Err("选中内容不能为空".into());
    }
    let before = before.trim_end();
    let after = after.trim_start();
    if !before.is_empty() || !after.is_empty() {
        let needle = format!("{before}{selected}{after}");
        if let Some(pos) = body.find(&needle) {
            let start = pos + before.len();
            return Ok((start, start + selected.len()));
        }
    }
    let mut search_from = 0;
    let mut first: Option<usize> = None;
    let mut count = 0usize;
    while let Some(rel) = body[search_from..].find(selected) {
        let abs = search_from + rel;
        count += 1;
        if first.is_none() {
            first = Some(abs);
        }
        search_from = abs + selected.len().max(1);
        if count > 1 {
            break;
        }
    }
    match (count, first) {
        (1, Some(start)) => Ok((start, start + selected.len())),
        (0, _) => Err("选中内容在章节正文中未找到".into()),
        _ => Err("选中内容在章节中出现多次，请扩大选区或带上前后文".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_polish_keywords() {
        assert_eq!(route_selection_agent("帮我润色一下"), "polish");
        assert_eq!(route_selection_agent("降AI味，通顺一点"), "polish");
        assert_eq!(route_selection_agent("打散重排句子节奏"), "polish");
    }

    #[test]
    fn route_body_keywords() {
        assert_eq!(route_selection_agent("补一点情节因果"), "body");
        assert_eq!(route_selection_agent("改对白，加点冲突"), "body");
        assert_eq!(route_selection_agent("人物反应要更清楚"), "body");
    }

    #[test]
    fn route_default_and_conflict() {
        assert_eq!(route_selection_agent("改得更好"), "polish");
        assert_eq!(route_selection_agent(""), "polish");
        // 两边都命中 → polish
        assert_eq!(route_selection_agent("润色对白"), "polish");
    }

    #[test]
    fn parse_blocks() {
        let raw = "【技法】\n抗AI：已落实 — 去掉套话\n【技法结束】\n\
【修改】\n1. 压迫感 — 缩短句\n【修改结束】\n\
【改后片段】\n他一步跨进门。\n【改后片段结束】\n";
        let p = parse_selection_revise_output(raw);
        assert!(p.craft_block.as_deref().unwrap().contains("抗AI"));
        assert!(p.modify_summary.as_deref().unwrap().contains("压迫感"));
        assert_eq!(p.revised_fragment.as_deref(), Some("他一步跨进门。"));
    }

    #[test]
    fn locate_with_context() {
        let body = "aaa选中bbb选中ccc";
        // 仅 selected 重复，需前后文
        let r = locate_selection_in_body(body, "选中", "aaa", "bbb");
        assert_eq!(r.unwrap(), (3, 9)); // "选中" is 2 chars = 6 bytes in UTF-8... wait
        // "选中" in UTF-8 is 6 bytes (2 chars * 3). "aaa" is 3 bytes.
        // start = 3, end = 3+6 = 9. Yes.
    }

    #[test]
    fn locate_unique() {
        let body = "前文。他走了过去。后文。";
        let r = locate_selection_in_body(body, "他走了过去。", "", "").unwrap();
        assert_eq!(&body[r.0..r.1], "他走了过去。");
    }

    #[test]
    fn locate_missing() {
        assert!(locate_selection_in_body("abc", "zzz", "", "").is_err());
    }
}
