//! 多行粘贴折叠：输入框显示【已粘贴 N 行】，提交时展开全文。

use std::time::Instant;

use crate::input_state::InputState;
use crate::paste_burst::{CharDecision, FlushResult, PasteBurst};

/// 规范化换行后的行数（空串为 0）。
pub fn paste_line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.lines().count().max(1)
}

pub fn normalize_paste(pasted: &str) -> String {
    pasted.replace("\r\n", "\n").replace('\r', "\n")
}

/// 将 pending 占位符替换为原文（按出现顺序各替换一次）。
pub fn expand_pending_pastes(text: &str, pending: &[(String, String)]) -> String {
    if pending.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    for (ph, actual) in pending {
        if let Some(idx) = out.find(ph.as_str()) {
            out.replace_range(idx..idx + ph.len(), actual);
        }
    }
    out
}

/// 超时 flush PasteBurst → 插入输入框。
pub fn flush_paste_burst_due(burst: &mut PasteBurst, input: &mut InputState) {
    match burst.flush_if_due(Instant::now()) {
        FlushResult::Paste(s) => input.handle_paste(s),
        FlushResult::Typed(c) => input.insert_char(c),
        FlushResult::None => {}
    }
}

/// 把尚未刷出的 burst 立刻并入输入（改键/提交前）。
pub fn flush_paste_burst_now(burst: &mut PasteBurst, input: &mut InputState) {
    if let Some(s) = burst.flush_before_modified_input() {
        input.handle_paste(s);
    }
}

/// 普通字符经 PasteBurst 分类后写入缓冲或输入框。
pub fn apply_plain_char(burst: &mut PasteBurst, input: &mut InputState, ch: char) {
    let now = Instant::now();
    if ch.is_ascii() && !ch.is_control() {
        match burst.on_plain_char(ch, now) {
            CharDecision::RetainFirstChar => {}
            CharDecision::BeginBufferFromPending | CharDecision::BufferAppend => {
                burst.append_char_to_buffer(ch, now);
            }
            CharDecision::BeginBuffer { retro_chars } => {
                let before = input.text_before_cursor().to_string();
                if let Some(grab) =
                    burst.decide_begin_buffer(now, &before, retro_chars as usize)
                {
                    input.remove_bytes_before_cursor(grab.start_byte);
                    burst.append_char_to_buffer(ch, now);
                } else {
                    input.insert_char(ch);
                }
            }
        }
    } else {
        match burst.on_plain_char_no_hold(now) {
            Some(CharDecision::BufferAppend) => {
                burst.append_char_to_buffer(ch, now);
            }
            Some(CharDecision::BeginBuffer { retro_chars }) => {
                let before = input.text_before_cursor().to_string();
                if let Some(grab) =
                    burst.decide_begin_buffer(now, &before, retro_chars as usize)
                {
                    input.remove_bytes_before_cursor(grab.start_byte);
                    burst.append_char_to_buffer(ch, now);
                } else {
                    input.insert_char(ch);
                }
            }
            Some(_) | None => input.insert_char(ch),
        }
    }
}

/// Enter：爆发期换行返回 None；否则返回展开后的待发送文本。
pub fn take_submit_on_enter(
    burst: &mut PasteBurst,
    input: &mut InputState,
    shift_newline: bool,
) -> Option<String> {
    let now = Instant::now();
    if shift_newline {
        flush_paste_burst_now(burst, input);
        burst.clear_window_after_non_char();
        input.insert_char('\n');
        return None;
    }
    if burst.append_newline_if_active(now) {
        return None;
    }
    if burst.direct_insert_newline_should_insert(now) {
        flush_paste_burst_now(burst, input);
        input.insert_char('\n');
        burst.extend_window(now);
        return None;
    }
    flush_paste_burst_now(burst, input);
    burst.clear_window_after_non_char();
    Some(input.expanded_submit_text())
}

impl InputState {
    fn next_paste_placeholder(&self, line_count: usize) -> String {
        let base = format!("【已粘贴 {line_count} 行】");
        if !self.pending_pastes.iter().any(|(ph, _)| ph == &base)
            && !self.text.contains(&base)
        {
            return base;
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("【已粘贴 {line_count} 行 #{n}】");
            if !self.pending_pastes.iter().any(|(ph, _)| ph == &candidate)
                && !self.text.contains(&candidate)
            {
                return candidate;
            }
            n += 1;
        }
    }

    /// 粘贴文本：≥2 行折叠为占位符，否则原文插入。
    pub fn handle_paste(&mut self, pasted: String) {
        let pasted = normalize_paste(&pasted);
        if pasted.is_empty() {
            return;
        }
        let lines = paste_line_count(&pasted);
        if lines >= 2 {
            let placeholder = self.next_paste_placeholder(lines);
            self.pending_pastes
                .push((placeholder.clone(), pasted));
            self.insert_str(&placeholder);
        } else {
            self.insert_str(&pasted);
        }
        self.sync_pending_pastes();
    }

    /// 删除后丢掉输入里已不存在的占位符。
    pub fn sync_pending_pastes(&mut self) {
        self.pending_pastes
            .retain(|(ph, _)| self.text.contains(ph.as_str()));
    }

    /// 提交前展开占位符，返回发给模型的全文（不清空输入框）。
    pub fn expanded_submit_text(&self) -> String {
        expand_pending_pastes(&self.text, &self.pending_pastes)
    }

    /// 从光标前文本中按字节起点删除到光标（供 PasteBurst retro-grab）。
    pub fn remove_bytes_before_cursor(&mut self, start_byte: usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let cursor = self.cursor.min(chars.len());
        let cursor_byte: usize = chars[..cursor].iter().map(|c| c.len_utf8()).sum();
        let start_byte = start_byte.min(cursor_byte);
        if start_byte >= cursor_byte {
            return;
        }
        let removed: usize = self.text[start_byte..cursor_byte].chars().count();
        let mut new_text = String::with_capacity(self.text.len() - (cursor_byte - start_byte));
        new_text.push_str(&self.text[..start_byte]);
        new_text.push_str(&self.text[cursor_byte..]);
        self.text = new_text;
        self.cursor = cursor.saturating_sub(removed);
        self.popup = None;
        self.sync_pending_pastes();
        self.reset_blink();
    }

    /// 光标前的 UTF-8 切片（与 text 字节对齐）。
    pub fn text_before_cursor(&self) -> &str {
        let chars: Vec<char> = self.text.chars().collect();
        let cursor = self.cursor.min(chars.len());
        let cursor_byte: usize = chars[..cursor].iter().map(|c| c.len_utf8()).sum();
        &self.text[..cursor_byte.min(self.text.len())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiline_paste_uses_placeholder() {
        let mut s = InputState::new();
        s.handle_paste("第一行\n第二行\n第三行".into());
        assert_eq!(s.text, "【已粘贴 3 行】");
        assert_eq!(s.pending_pastes.len(), 1);
        assert_eq!(s.pending_pastes[0].1, "第一行\n第二行\n第三行");
    }

    #[test]
    fn single_line_paste_inserts_raw() {
        let mut s = InputState::new();
        s.handle_paste("单行内容".into());
        assert_eq!(s.text, "单行内容");
        assert!(s.pending_pastes.is_empty());
    }

    #[test]
    fn expand_restores_full_text() {
        let mut s = InputState::new();
        s.insert_str("前缀 ");
        s.handle_paste("a\nb".into());
        s.insert_str(" 后缀");
        assert_eq!(s.text, "前缀 【已粘贴 2 行】 后缀");
        assert_eq!(s.expanded_submit_text(), "前缀 a\nb 后缀");
    }

    #[test]
    fn delete_placeholder_drops_pending() {
        let mut s = InputState::new();
        s.handle_paste("x\ny".into());
        assert_eq!(s.pending_pastes.len(), 1);
        s.clear();
        assert!(s.pending_pastes.is_empty());
    }

    #[test]
    fn backspace_sync_drops_pending() {
        let mut s = InputState::new();
        s.handle_paste("x\ny".into());
        while !s.text.is_empty() {
            s.backspace();
        }
        s.sync_pending_pastes();
        assert!(s.pending_pastes.is_empty());
    }

    #[test]
    fn duplicate_line_count_gets_suffix() {
        let mut s = InputState::new();
        s.handle_paste("a\nb".into());
        s.handle_paste("c\nd".into());
        assert_eq!(s.text, "【已粘贴 2 行】【已粘贴 2 行 #2】");
        assert_eq!(s.expanded_submit_text(), "a\nbc\nd");
    }

    #[test]
    fn crlf_normalized() {
        let mut s = InputState::new();
        s.handle_paste("a\r\nb\r\nc".into());
        assert_eq!(s.text, "【已粘贴 3 行】");
        assert_eq!(s.pending_pastes[0].1, "a\nb\nc");
    }

    #[test]
    fn take_submit_expands_placeholder() {
        let mut burst = PasteBurst::default();
        let mut s = InputState::new();
        s.handle_paste("hello\nworld".into());
        let text = take_submit_on_enter(&mut burst, &mut s, false).expect("submit");
        assert_eq!(text, "hello\nworld");
    }
}
