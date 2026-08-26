//! 输入缓冲：字符级光标与插入/删除。

use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

use crate::complete::CompletionPopup;

const BLINK_MS: u64 = 500;

#[derive(Debug, Default)]
pub struct InputState {
    pub text: String,
    /// 字符索引（0..=len）。
    pub cursor: usize,
    pub blink_on: bool,
    pub last_blink: Option<Instant>,
    pub popup: Option<CompletionPopup>,
    /// 多行粘贴占位符 → 原文（提交时展开）。
    pub pending_pastes: Vec<(String, String)>,
    /// 折行行数缓存：key=(text_len, wrap_width)，值=row_count。
    wrap_count_cache: Option<(usize, u16, u16)>,
    /// 光标位置缓存：key=(text_len, wrap_width, cursor)，值=(row, col)。
    wrap_cursor_cache: Option<(usize, u16, usize, u16, u16)>,
}

impl InputState {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            blink_on: true,
            last_blink: Some(Instant::now()),
            popup: None,
            pending_pastes: Vec::new(),
            wrap_count_cache: None,
            wrap_cursor_cache: None,
        }
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.popup = None;
        self.pending_pastes.clear();
        self.blink_on = true;
        self.last_blink = Some(Instant::now());
    }

    pub fn len_chars(&self) -> usize {
        self.text.chars().count()
    }

    pub fn tick_blink(&mut self) -> bool {
        let now = Instant::now();
        let last = self.last_blink.get_or_insert(now);
        if now.duration_since(*last) >= Duration::from_millis(BLINK_MS) {
            self.blink_on = !self.blink_on;
            *last = now;
            true
        } else {
            false
        }
    }

    pub fn reset_blink(&mut self) {
        self.blink_on = true;
        self.last_blink = Some(Instant::now());
    }

    pub fn insert_char(&mut self, c: char) {
        let mut chars: Vec<char> = self.text.chars().collect();
        let i = self.cursor.min(chars.len());
        chars.insert(i, c);
        self.text = chars.into_iter().collect();
        self.cursor = i + 1;
        self.popup = None;
        self.reset_blink();
    }

    pub fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            self.insert_char(c);
        }
    }

    /// 用整段文本替换输入缓冲（光标移到末尾）。
    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.cursor = self.len_chars();
        self.popup = None;
        self.pending_pastes.clear();
        self.reset_blink();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let mut chars: Vec<char> = self.text.chars().collect();
        chars.remove(self.cursor - 1);
        self.text = chars.into_iter().collect();
        self.cursor -= 1;
        self.popup = None;
        self.sync_pending_pastes();
        self.reset_blink();
    }

    pub fn delete_forward(&mut self) {
        let mut chars: Vec<char> = self.text.chars().collect();
        if self.cursor >= chars.len() {
            return;
        }
        chars.remove(self.cursor);
        self.text = chars.into_iter().collect();
        self.popup = None;
        self.sync_pending_pastes();
        self.reset_blink();
    }

    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.reset_blink();
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.len_chars() {
            self.cursor += 1;
            self.reset_blink();
        }
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
        self.reset_blink();
    }

    pub fn move_end(&mut self) {
        self.cursor = self.len_chars();
        self.reset_blink();
    }

    /// 接受补全：替换 range 并移动光标。
    pub fn accept_completion(&mut self) -> bool {
        let Some(popup) = self.popup.take() else {
            return false;
        };
        let Some(item) = popup.selected_item() else {
            return false;
        };
        let (start, end) = popup.replace_range;
        let mut chars: Vec<char> = self.text.chars().collect();
        let end = end.min(chars.len());
        let start = start.min(end);
        let insert: Vec<char> = item.insert.chars().collect();
        chars.splice(start..end, insert.iter().copied());
        self.text = chars.into_iter().collect();
        self.cursor = start + item.insert.chars().count();
        self.reset_blink();
        true
    }

    /// 终端显示列宽（CJK 等全角为 2）。
    pub fn display_width(ch: char) -> u16 {
        if ch == '\n' {
            return 0;
        }
        UnicodeWidthChar::width(ch).unwrap_or(0) as u16
    }

    /// 按折行规则走完 `chars[..end]`（不含 end），返回 (row, col)。
    fn walk_wrapped(chars: &[char], end: usize, wrap_width: u16) -> (u16, u16) {
        let wrap_width = wrap_width.max(1);
        let end = end.min(chars.len());
        let mut row = 0u16;
        let mut col = 0u16;
        for ch in chars.iter().take(end) {
            if *ch == '\n' {
                row = row.saturating_add(1);
                col = 0;
                continue;
            }
            let w = Self::display_width(*ch).max(1);
            if col.saturating_add(w) > wrap_width {
                row = row.saturating_add(1);
                col = 0;
            }
            col = col.saturating_add(w);
            if col >= wrap_width {
                row = row.saturating_add(1);
                col = 0;
            }
        }
        (row, col)
    }

    /// 按输入框可用宽度折行后的光标位置（col 为显示宽度）。
    pub fn cursor_row_col_wrapped(&mut self, wrap_width: u16) -> (u16, u16) {
        let key = (self.text.len(), wrap_width, self.cursor);
        if let Some((k_len, k_w, k_cursor, row, col)) = self.wrap_cursor_cache {
            if k_len == key.0 && k_w == key.1 && k_cursor == key.2 {
                return (row, col);
            }
        }
        let chars: Vec<char> = self.text.chars().collect();
        let (row, col) = Self::walk_wrapped(&chars, self.cursor, wrap_width);
        self.wrap_cursor_cache = Some((key.0, key.1, key.2, row, col));
        (row, col)
    }

    /// 按输入框可用宽度折行后的总行数（至少 1）。
    pub fn wrapped_line_count(&mut self, wrap_width: u16) -> u16 {
        let key = (self.text.len(), wrap_width);
        if let Some((k_len, k_w, rows)) = self.wrap_count_cache {
            if k_len == key.0 && k_w == key.1 {
                return rows;
            }
        }
        let chars: Vec<char> = self.text.chars().collect();
        let (row, _col) = Self::walk_wrapped(&chars, chars.len(), wrap_width);
        let rows = row.saturating_add(1);
        self.wrap_count_cache = Some((key.0, key.1, rows));
        rows
    }

    /// 按显示宽度逐字折行（与 [`walk_wrapped`] 同规则），避免 WordWrapper 在空格处把整段中文挤到下一行。
    pub fn wrap_to_display_lines(text: &str, wrap_width: u16) -> Vec<String> {
        let wrap_width = wrap_width.max(1);
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut col = 0u16;
        for ch in text.chars() {
            if ch == '\n' {
                lines.push(std::mem::take(&mut current));
                col = 0;
                continue;
            }
            let w = Self::display_width(ch).max(1);
            if col.saturating_add(w) > wrap_width {
                lines.push(std::mem::take(&mut current));
                col = 0;
            }
            current.push(ch);
            col = col.saturating_add(w);
            if col >= wrap_width {
                lines.push(std::mem::take(&mut current));
                col = 0;
            }
        }
        lines.push(current);
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }
}

/// 输入行历史：空输入 ↑↓ 浏览；编辑后退出浏览态。
#[derive(Debug, Default)]
pub struct InputHistory {
    /// 旧 → 新。
    entries: Vec<String>,
    /// None = 未浏览。
    cursor: Option<usize>,
    /// 进入浏览前的输入草稿。
    draft: String,
}

impl InputHistory {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn is_browsing(&self) -> bool {
        self.cursor.is_some()
    }

    /// trim 后非空；与末条相同则跳过。
    pub fn push(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.entries.last().is_some_and(|last| last == line) {
            return;
        }
        self.entries.push(line.to_string());
    }

    /// 从用户提交文本灌入（如 transcript User 事件）。
    pub fn seed_from_texts<I, S>(&mut self, texts: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for t in texts {
            self.push(t.as_ref());
        }
    }

    /// 退出浏览态，保留当前输入文本。
    pub fn on_edit(&mut self) {
        self.cursor = None;
    }

    pub fn up(&mut self, input: &mut InputState) {
        if self.entries.is_empty() {
            return;
        }
        let next = match self.cursor {
            None => {
                self.draft = input.text.clone();
                self.entries.len() - 1
            }
            Some(i) => i.saturating_sub(1),
        };
        self.cursor = Some(next);
        Self::apply_recall(input, &self.entries[next]);
    }

    pub fn down(&mut self, input: &mut InputState) {
        let Some(i) = self.cursor else {
            return;
        };
        if i + 1 < self.entries.len() {
            let next = i + 1;
            self.cursor = Some(next);
            Self::apply_recall(input, &self.entries[next]);
        } else {
            self.cursor = None;
            Self::apply_recall(input, &self.draft);
        }
    }

    fn apply_recall(input: &mut InputState, text: &str) {
        input.text = text.to_string();
        input.cursor = input.len_chars();
        input.popup = None;
        input.pending_pastes.clear();
        input.reset_blink();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complete::CompletionItem;

    #[test]
    fn insert_middle() {
        let mut s = InputState::new();
        s.insert_str("abc");
        s.cursor = 1;
        s.insert_char('X');
        assert_eq!(s.text, "aXbc");
        assert_eq!(s.cursor, 2);
    }

    #[test]
    fn accept_replaces_range() {
        let mut s = InputState::new();
        s.text = "/mo".into();
        s.cursor = 3;
        s.popup = Some(CompletionPopup {
            items: vec![CompletionItem {
                label: "/model".into(),
                detail: "".into(),
                insert: "/model ".into(),
            }],
            selected: 0,
            replace_range: (0, 3),
        });
        assert!(s.accept_completion());
        assert_eq!(s.text, "/model ");
        assert_eq!(s.cursor, 7);
    }

    #[test]
    fn cjk_cursor_uses_display_width() {
        let mut s = InputState::new();
        s.insert_str("你好");
        // 两个汉字 = 4 列，光标在末尾
        assert_eq!(s.cursor_row_col_wrapped(u16::MAX), (0, 4));
        s.cursor = 1; // 「你」之后
        assert_eq!(s.cursor_row_col_wrapped(u16::MAX), (0, 2));
        s.insert_str("ab");
        // 「你」+ a + b = 2+1+1 = 4
        s.cursor = 3;
        assert_eq!(s.cursor_row_col_wrapped(u16::MAX), (0, 4));
    }

    #[test]
    fn wrap_moves_to_next_row() {
        let mut s = InputState::new();
        s.insert_str("你好世界"); // 8 display cols
        s.cursor = 4;
        // width=4：两字一行，四字后落在第 3 行行首
        assert_eq!(s.cursor_row_col_wrapped(4), (2, 0));
        // width=6：「你好世」(6) 换行后再写「界」(2)
        assert_eq!(s.cursor_row_col_wrapped(6), (1, 2));
        // 「你好」之后，未换行
        s.cursor = 2;
        assert_eq!(s.cursor_row_col_wrapped(6), (0, 4));
    }

    #[test]
    fn wrapped_line_count_empty_is_one() {
        let mut s = InputState::new();
        assert_eq!(s.wrapped_line_count(40), 1);
    }

    #[test]
    fn wrapped_line_count_soft_wrap() {
        let mut s = InputState::new();
        s.insert_str("你好世界"); // 8 display cols
        // width=4：两字一行；末字恰好满宽后光标落在下一行行首 → 3 行
        assert_eq!(s.wrapped_line_count(4), 3);
        assert_eq!(s.cursor_row_col_wrapped(4).0 + 1, s.wrapped_line_count(4));
        // width=6：「你好世」一行 + 「界」一行 → 2
        assert_eq!(s.wrapped_line_count(6), 2);
        // 足够宽：1 行
        assert_eq!(s.wrapped_line_count(20), 1);
    }

    #[test]
    fn wrapped_line_count_hard_and_soft() {
        let mut s = InputState::new();
        s.insert_str("你好\n世界啊"); // 硬换行 + 第二行再软折
        // width=4：与 walk 规则一致（满宽软折后再遇 \\n）
        assert_eq!(s.wrapped_line_count(4), 4);
        assert_eq!(s.wrapped_line_count(10), 2);
    }

    #[test]
    fn wrap_goal_cjk_fills_first_line_not_word_break() {
        // 复现 WordWrapper 坏例：`/goal ` 后无空格长中文不应整词挤到下一行
        let text = format!(
            "/goal {}",
            "重新开始写第二章和第三章要在第一章的基础上引入系统的背景情况并简要介绍主角"
        );
        let lines = InputState::wrap_to_display_lines(&text, 20);
        assert!(
            lines[0].starts_with("/goal "),
            "first={:?}",
            lines[0]
        );
        assert!(
            lines[0].chars().count() > "/goal ".chars().count(),
            "第一行应续写中文，不能只剩 /goal：{:?}",
            lines[0]
        );
        assert_eq!(
            lines.len() as u16,
            InputState {
                text: text.clone(),
                ..InputState::new()
            }
            .wrapped_line_count(20),
            "折行行数应与 walk_wrapped 一致"
        );
    }

    #[test]
    fn wrap_hard_newline_preserved() {
        let lines = InputState::wrap_to_display_lines("/goal\n重写第二章", 40);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "/goal");
        assert_eq!(lines[1], "重写第二章");
    }

    #[test]
    fn wrap_matches_cursor_row_after_fill() {
        let text = "你好世界"; // 8 cols
        let lines = InputState::wrap_to_display_lines(text, 4);
        assert_eq!(lines, vec!["你好".to_string(), "世界".to_string(), String::new()]);
        let mut s = InputState::new();
        s.set_text(text);
        assert_eq!(s.cursor_row_col_wrapped(4), (2, 0));
        assert_eq!(s.wrapped_line_count(4), lines.len() as u16);
    }

    #[test]
    fn history_up_from_empty_gets_newest() {
        let mut h = InputHistory::new();
        h.push("one");
        h.push("two");
        let mut input = InputState::new();
        h.up(&mut input);
        assert_eq!(input.text, "two");
        assert!(h.is_browsing());
        h.up(&mut input);
        assert_eq!(input.text, "one");
        h.up(&mut input);
        assert_eq!(input.text, "one"); // 夹住最旧
    }

    #[test]
    fn history_down_restores_draft() {
        let mut h = InputHistory::new();
        h.push("a");
        h.push("b");
        let mut input = InputState::new();
        input.set_text("draft");
        h.up(&mut input);
        assert_eq!(input.text, "b");
        h.down(&mut input);
        assert_eq!(input.text, "draft");
        assert!(!h.is_browsing());
    }

    #[test]
    fn history_push_dedups_consecutive() {
        let mut h = InputHistory::new();
        h.push("x");
        h.push("x");
        h.push(" y ");
        assert_eq!(h.entries, vec!["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn history_on_edit_exits_browse() {
        let mut h = InputHistory::new();
        h.push("old");
        h.push("new");
        let mut input = InputState::new();
        h.up(&mut input);
        assert_eq!(input.text, "new");
        h.up(&mut input);
        assert_eq!(input.text, "old");
        h.on_edit();
        assert!(!h.is_browsing());
        // 需重新从空进入，不能从中间续翻
        input.clear();
        h.up(&mut input);
        assert_eq!(input.text, "new");
    }
}
