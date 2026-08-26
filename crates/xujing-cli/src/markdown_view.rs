//! 将 Markdown 转为 ratatui `Line` 列表（叙事正文用）。

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// 解析 Markdown，输出可渲染行。
/// `max_width`：表格等块级布局的最大显示宽度（对话区内宽），避免 Paragraph 二次折行。
pub fn markdown_to_lines(input: &str, max_width: u16) -> Vec<Line<'static>> {
    let max_width = max_width.max(1) as usize;
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_TABLES);
    let parser = Parser::new_ext(input, opts);

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut cur_spans: Vec<Span<'static>> = Vec::new();
    let mut style_stack: Vec<Style> = vec![Style::default().fg(Color::White)];
    let mut list_depth: usize = 0;
    let mut ordered_idx: Vec<u64> = Vec::new();
    let mut in_code_block = false;
    let mut code_buf = String::new();
    let mut pending_prefix: Option<String> = None;
    let mut quote_depth: usize = 0;

    // GFM 表格状态
    let mut in_table = false;
    let mut table_alignments: Vec<Alignment> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut table_header_rows: usize = 0;
    let mut table_row: Vec<String> = Vec::new();
    let mut table_cell = String::new();
    let mut in_table_cell = false;

    let push_line = |lines: &mut Vec<Line<'static>>, spans: &mut Vec<Span<'static>>| {
        if spans.is_empty() {
            lines.push(Line::from(""));
        } else {
            lines.push(Line::from(std::mem::take(spans)));
        }
    };

    let current_style = |stack: &[Style]| stack.last().copied().unwrap_or_default();

    for ev in parser {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    push_line(&mut lines, &mut cur_spans);
                    let style = match level as u8 {
                        1 | 2 => Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                        _ => Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    };
                    style_stack.push(style);
                }
                Tag::Paragraph => {
                    if !cur_spans.is_empty() {
                        push_line(&mut lines, &mut cur_spans);
                    }
                    if quote_depth > 0 {
                        pending_prefix = Some("│ ".repeat(quote_depth));
                    }
                }
                Tag::BlockQuote(_) => {
                    quote_depth += 1;
                    style_stack.push(Style::default().fg(Color::DarkGray));
                }
                Tag::List(start) => {
                    list_depth += 1;
                    if let Some(n) = start {
                        ordered_idx.push(n);
                    }
                }
                Tag::Item => {
                    push_line(&mut lines, &mut cur_spans);
                    let indent = "  ".repeat(list_depth.saturating_sub(1));
                    let bullet = if ordered_idx.len() == list_depth {
                        if let Some(n) = ordered_idx.last_mut() {
                            let s = format!("{indent}{n}. ");
                            *n += 1;
                            s
                        } else {
                            format!("{indent}- ")
                        }
                    } else {
                        format!("{indent}- ")
                    };
                    pending_prefix = Some(bullet);
                }
                Tag::CodeBlock(_) => {
                    push_line(&mut lines, &mut cur_spans);
                    in_code_block = true;
                    code_buf.clear();
                }
                Tag::Emphasis => {
                    let mut s = current_style(&style_stack);
                    s = s.add_modifier(Modifier::ITALIC);
                    style_stack.push(s);
                }
                Tag::Strong => {
                    let mut s = current_style(&style_stack);
                    s = s.add_modifier(Modifier::BOLD);
                    style_stack.push(s);
                }
                Tag::Strikethrough => {
                    let mut s = current_style(&style_stack);
                    s = s.add_modifier(Modifier::CROSSED_OUT);
                    style_stack.push(s);
                }
                Tag::Link { .. } | Tag::Image { .. } => {}
                Tag::Table(aligns) => {
                    push_line(&mut lines, &mut cur_spans);
                    in_table = true;
                    table_alignments = aligns;
                    table_rows.clear();
                    table_header_rows = 0;
                    table_row.clear();
                    table_cell.clear();
                    in_table_cell = false;
                }
                Tag::TableHead => {
                    table_row.clear();
                }
                Tag::TableRow => {
                    table_row.clear();
                }
                Tag::TableCell => {
                    table_cell.clear();
                    in_table_cell = true;
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    push_line(&mut lines, &mut cur_spans);
                    style_stack.pop();
                }
                TagEnd::Paragraph => {
                    push_line(&mut lines, &mut cur_spans);
                }
                TagEnd::BlockQuote(_) => {
                    quote_depth = quote_depth.saturating_sub(1);
                    style_stack.pop();
                    push_line(&mut lines, &mut cur_spans);
                }
                TagEnd::List(_) => {
                    list_depth = list_depth.saturating_sub(1);
                    if ordered_idx.len() > list_depth {
                        ordered_idx.pop();
                    }
                    push_line(&mut lines, &mut cur_spans);
                }
                TagEnd::Item => {
                    push_line(&mut lines, &mut cur_spans);
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    let style = Style::default().fg(Color::Cyan).bg(Color::DarkGray);
                    for line in code_buf.split('\n') {
                        lines.push(Line::from(Span::styled(line.to_string(), style)));
                    }
                    if code_buf.ends_with('\n') {
                        // trailing empty already from split; ok
                    }
                    code_buf.clear();
                }
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                    style_stack.pop();
                }
                TagEnd::Link | TagEnd::Image => {}
                TagEnd::TableCell => {
                    in_table_cell = false;
                    table_row.push(std::mem::take(&mut table_cell));
                }
                TagEnd::TableHead => {
                    table_rows.push(std::mem::take(&mut table_row));
                    table_header_rows = table_rows.len();
                }
                TagEnd::TableRow => {
                    table_rows.push(std::mem::take(&mut table_row));
                }
                TagEnd::Table => {
                    flush_table_as_lines(
                        &mut lines,
                        &table_alignments,
                        &table_rows,
                        table_header_rows,
                        max_width,
                    );
                    in_table = false;
                    table_alignments.clear();
                    table_rows.clear();
                    table_header_rows = 0;
                }
                _ => {}
            },
            Event::Text(t) => {
                if in_code_block {
                    code_buf.push_str(&t);
                    continue;
                }
                if in_table && in_table_cell {
                    table_cell.push_str(&t);
                    continue;
                }
                if let Some(prefix) = pending_prefix.take() {
                    cur_spans.push(Span::styled(
                        prefix,
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                cur_spans.push(Span::styled(t.to_string(), current_style(&style_stack)));
            }
            Event::Code(t) => {
                if in_table && in_table_cell {
                    table_cell.push_str(&t);
                    continue;
                }
                if let Some(prefix) = pending_prefix.take() {
                    cur_spans.push(Span::styled(
                        prefix,
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                cur_spans.push(Span::styled(
                    t.to_string(),
                    Style::default().fg(Color::Cyan).bg(Color::DarkGray),
                ));
            }
            Event::SoftBreak => {
                if in_table && in_table_cell {
                    table_cell.push(' ');
                    continue;
                }
                cur_spans.push(Span::raw(" "));
            }
            Event::HardBreak => {
                if in_table && in_table_cell {
                    table_cell.push(' ');
                    continue;
                }
                push_line(&mut lines, &mut cur_spans);
                if quote_depth > 0 {
                    pending_prefix = Some("│ ".repeat(quote_depth));
                }
            }
            Event::Rule => {
                push_line(&mut lines, &mut cur_spans);
                lines.push(Line::from(Span::styled(
                    "────────",
                    Style::default().fg(Color::DarkGray),
                )));
            }
            Event::TaskListMarker(checked) => {
                let mark = if checked { "[x] " } else { "[ ] " };
                pending_prefix = Some(mark.to_string());
            }
            _ => {}
        }
    }
    if !cur_spans.is_empty() {
        push_line(&mut lines, &mut cur_spans);
    }
    // 去掉尾部多余空行
    while lines
        .last()
        .map(|l| l.spans.is_empty() || l.spans.iter().all(|s| s.content.trim().is_empty()))
        .unwrap_or(false)
    {
        lines.pop();
    }
    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}

fn pad_cell(text: &str, width: usize, align: Alignment) -> String {
    let tw = UnicodeWidthStr::width(text);
    let pad = width.saturating_sub(tw);
    match align {
        Alignment::Right => format!("{}{}", " ".repeat(pad), text),
        Alignment::Center => {
            let left = pad / 2;
            let right = pad - left;
            format!("{}{}{}", " ".repeat(left), text, " ".repeat(right))
        }
        Alignment::Left | Alignment::None => format!("{}{}", text, " ".repeat(pad)),
    }
}

/// 按显示宽度硬折行（CJK 友好）。
fn wrap_cell(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for ch in text.chars() {
        let cw = UnicodeWidthStr::width(ch.to_string().as_str()).max(1);
        if cur_w + cw > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        // 单字符宽于列宽时仍放入一行，避免死循环
        cur.push(ch);
        cur_w += cw;
        if cur_w >= width {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

fn max_char_display_width(text: &str) -> usize {
    text.chars()
        .map(|ch| UnicodeWidthStr::width(ch.to_string().as_str()).max(1))
        .max()
        .unwrap_or(1)
}

fn allocate_column_widths(natural: &[usize], mins: &[usize], max_width: usize) -> Vec<usize> {
    let ncols = natural.len();
    if ncols == 0 {
        return Vec::new();
    }
    debug_assert_eq!(natural.len(), mins.len());
    // 行宽 = (ncols+1) 竖线 + sum(width_i + 2) 两侧空格
    let overhead = 3 * ncols + 1;
    let min_sum: usize = mins.iter().sum();
    let budget = max_width.saturating_sub(overhead).max(min_sum);

    let natural_sum: usize = natural.iter().sum();
    if natural_sum <= budget {
        return natural.to_vec();
    }

    // 先保证每列能放下最宽单字符，剩余空间按 (natural - min) 比例分配
    let mut widths = mins.to_vec();
    let extra = budget.saturating_sub(min_sum);
    if extra == 0 {
        return widths;
    }
    let growable: Vec<usize> = natural
        .iter()
        .zip(mins.iter())
        .map(|(n, m)| n.saturating_sub(*m))
        .collect();
    let grow_sum: usize = growable.iter().sum();
    if grow_sum == 0 {
        // 均分剩余
        let mut left = extra;
        let mut i = 0;
        while left > 0 {
            widths[i % ncols] += 1;
            left -= 1;
            i += 1;
        }
        return widths;
    }

    let mut assigned = 0usize;
    for i in 0..ncols {
        let add = ((growable[i] as u64 * extra as u64) / grow_sum as u64) as usize;
        widths[i] += add;
        assigned += add;
    }
    let mut left = extra.saturating_sub(assigned);
    // 舍入余数补给可增长列
    while left > 0 {
        let Some((i, _)) = growable
            .iter()
            .enumerate()
            .filter(|(i, g)| **g > 0 && widths[*i] < natural[*i])
            .max_by_key(|(i, g)| (*g, natural[*i], widths[*i]))
        else {
            // 全部已达 natural，均分
            let mut i = 0;
            while left > 0 {
                widths[i % ncols] += 1;
                left -= 1;
                i += 1;
            }
            break;
        };
        widths[i] += 1;
        left -= 1;
    }
    widths
}

#[cfg(test)]
fn line_display_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
        .sum()
}

fn flush_table_as_lines(
    lines: &mut Vec<Line<'static>>,
    alignments: &[Alignment],
    rows: &[Vec<String>],
    header_rows: usize,
    max_width: usize,
) {
    if rows.is_empty() {
        return;
    }
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if ncols == 0 {
        return;
    }

    let mut natural = vec![1usize; ncols];
    let mut mins = vec![1usize; ncols];
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            let w = UnicodeWidthStr::width(cell.as_str()).max(1);
            natural[i] = natural[i].max(w);
            mins[i] = mins[i].max(max_char_display_width(cell));
        }
    }
    // min 不超过 natural
    for i in 0..ncols {
        mins[i] = mins[i].min(natural[i]).max(1);
    }
    let widths = allocate_column_widths(&natural, &mins, max_width);

    let border = Style::default().fg(Color::DarkGray);
    let body_style = Style::default().fg(Color::White);
    let header_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);

    let hline = |left: char, mid: char, right: char, fill: char| -> String {
        let mut s = String::new();
        s.push(left);
        for (i, w) in widths.iter().enumerate() {
            if i > 0 {
                s.push(mid);
            }
            s.push_str(&fill.to_string().repeat(w + 2));
        }
        s.push(right);
        s
    };

    lines.push(Line::from(Span::styled(
        hline('┌', '┬', '┐', '─'),
        border,
    )));

    for (ri, row) in rows.iter().enumerate() {
        let style = if ri < header_rows {
            header_style
        } else {
            body_style
        };

        let wrapped: Vec<Vec<String>> = (0..ncols)
            .map(|i| {
                let cell = row.get(i).map(|s| s.as_str()).unwrap_or("");
                wrap_cell(cell, widths[i])
            })
            .collect();
        let sub_h = wrapped.iter().map(|c| c.len()).max().unwrap_or(1);

        for sub in 0..sub_h {
            let mut spans: Vec<Span<'static>> = Vec::new();
            spans.push(Span::styled("│".to_string(), border));
            for i in 0..ncols {
                let part = wrapped[i].get(sub).map(|s| s.as_str()).unwrap_or("");
                let align = alignments.get(i).copied().unwrap_or(Alignment::None);
                // 续行一律左对齐，避免右对齐把碎片推到右侧
                let align = if sub == 0 { align } else { Alignment::Left };
                spans.push(Span::styled(
                    format!(" {} ", pad_cell(part, widths[i], align)),
                    style,
                ));
                spans.push(Span::styled("│".to_string(), border));
            }
            lines.push(Line::from(spans));
        }

        // 表头下、数据行之间用虚线分隔（最后一行后不画，留给底框）
        if ri + 1 < rows.len() {
            lines.push(Line::from(Span::styled(
                hline('├', '┼', '┤', '┄'),
                border,
            )));
        }
    }

    lines.push(Line::from(Span::styled(
        hline('└', '┴', '┘', '─'),
        border,
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(lines: &[Line<'_>]) -> String {
        lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn bold_and_heading() {
        let lines = markdown_to_lines("## 标题\n\n这是 **粗体** 与 *斜体*。", 80);
        assert!(lines.len() >= 2);
        let text = joined(&lines);
        assert!(text.contains("标题"));
        assert!(text.contains("粗体"));
    }

    #[test]
    fn list_items() {
        let lines = markdown_to_lines("- 甲\n- 乙", 80);
        assert!(lines.len() >= 2);
        let text = joined(&lines);
        assert!(text.contains("甲"));
        assert!(text.contains("乙"));
        assert!(text.contains('-'));
    }

    #[test]
    fn code_inline() {
        let lines = markdown_to_lines("用 `code` 标记", 80);
        assert!(!lines.is_empty());
        assert!(lines[0].spans.iter().any(|s| s.content.contains("code")));
    }

    #[test]
    fn gfm_table() {
        let md = "| 角色 | 等级 |\n| --- | ---: |\n| 甲 | 3 |\n| 乙 | 12 |";
        let lines = markdown_to_lines(md, 80);
        let text = joined(&lines);
        assert!(text.contains("角色"), "missing header: {text}");
        assert!(text.contains("等级"), "missing header: {text}");
        assert!(text.contains("甲"), "missing cell: {text}");
        assert!(text.contains("12"), "missing cell: {text}");
        assert!(
            text.contains('│') || text.contains('|'),
            "missing table border: {text}"
        );
        assert!(text.contains('─'), "missing separator: {text}");
        assert!(text.contains('┄'), "missing inner dashed rule: {text}");
    }

    #[test]
    fn gfm_table_long_cell_not_truncated() {
        let long = "这是一段超过二十四显示宽度的角色背景描述文字内容完整保留";
        let md = format!("| 名 | 简介 |\n| --- | --- |\n| 甲 | {long} |");
        let text = joined(&markdown_to_lines(&md, 120));
        assert!(text.contains(long), "long cell truncated: {text}");
    }

    #[test]
    fn gfm_table_fits_narrow_width() {
        let long = "这是一段超过二十四显示宽度的角色背景描述文字内容完整保留";
        let md = format!("| 名 | 简介 |\n| --- | --- |\n| 甲 | {long} |");
        let max_w = 40u16;
        let lines = markdown_to_lines(&md, max_w);
        // 单元格内折行会在片段间插入对齐空格，去掉空白与盒线后再比对全文
        let strip = |s: &str| {
            s.chars()
                .filter(|c| {
                    !c.is_whitespace()
                        && !matches!(
                            *c,
                            '│' | '┌'
                                | '┐'
                                | '└'
                                | '┘'
                                | '├'
                                | '┤'
                                | '┬'
                                | '┴'
                                | '─'
                                | '┄'
                                | '┼'
                        )
                })
                .collect::<String>()
        };
        let body = strip(&joined(&lines));
        assert!(
            body.contains(&strip(long)),
            "content lost: {body}"
        );
        for (i, line) in lines.iter().enumerate() {
            let w = line_display_width(line);
            assert!(
                w <= max_w as usize,
                "line {i} width {w} > {max_w}: {}",
                joined(std::slice::from_ref(line))
            );
        }
    }
}
