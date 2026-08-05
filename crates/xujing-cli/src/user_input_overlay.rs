//! 可点击问答卡片 Overlay（系统门闩 + request_user_input 共用）。

use crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;
use xujing_agent::{
    UserInputAnswer, UserInputRequest, UserInputResponse, UserQuestion, OTHER_OPTION_DESCRIPTION,
    OTHER_OPTION_LABEL, USER_NOTE_PREFIX,
};

/// 每题本地作答状态。
#[derive(Debug, Clone)]
struct QuestionAnswerState {
    /// 选中的选项下标；`options.len()` 表示「其它」。
    selected: usize,
    note: String,
    /// 是否已确认本题（前进后锁定展示，仍可回退修改）。
    confirmed: bool,
}

impl Default for QuestionAnswerState {
    fn default() -> Self {
        Self {
            selected: 0,
            note: String::new(),
            confirmed: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Options,
    Notes,
}

/// Overlay 交互状态机。
#[derive(Debug, Clone)]
pub struct OverlayState {
    pub request: UserInputRequest,
    answers: Vec<QuestionAnswerState>,
    q_idx: usize,
    focus: Focus,
    list_state: ListState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAction {
    /// 继续等待输入。
    Continue,
    /// 全部答完，提交。
    Submit,
    /// Esc 取消整单。
    Cancel,
}

impl OverlayState {
    pub fn new(request: UserInputRequest) -> Self {
        let n = request.questions.len().max(1);
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        Self {
            answers: (0..n).map(|_| QuestionAnswerState::default()).collect(),
            request,
            q_idx: 0,
            focus: Focus::Options,
            list_state,
        }
    }

    pub fn question_count(&self) -> usize {
        self.request.questions.len()
    }

    pub fn current_question(&self) -> Option<&UserQuestion> {
        self.request.questions.get(self.q_idx)
    }

    fn options_len(&self) -> usize {
        let Some(q) = self.current_question() else {
            return 0;
        };
        // 固定选项 + 「其它」
        q.options.len() + 1
    }

    fn current_answer_mut(&mut self) -> &mut QuestionAnswerState {
        &mut self.answers[self.q_idx]
    }

    pub fn preferred_height(&self) -> u16 {
        let opts = self.options_len() as u16;
        // 标题2 + 问句2 + 选项 + 备注行2 + 帮助1 + border
        (opts + 10).clamp(8, 18)
    }

    pub fn handle_key(&mut self, code: KeyCode) -> OverlayAction {
        match code {
            KeyCode::Esc => return OverlayAction::Cancel,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Options => Focus::Notes,
                    Focus::Notes => Focus::Options,
                };
                return OverlayAction::Continue;
            }
            KeyCode::Up | KeyCode::Char('k') if self.focus == Focus::Options => {
                let len = self.options_len();
                if len == 0 {
                    return OverlayAction::Continue;
                }
                let cur = self.answers[self.q_idx].selected;
                let next = if cur == 0 { len - 1 } else { cur - 1 };
                self.answers[self.q_idx].selected = next;
                self.list_state.select(Some(next));
                return OverlayAction::Continue;
            }
            KeyCode::Down | KeyCode::Char('j') if self.focus == Focus::Options => {
                let len = self.options_len();
                if len == 0 {
                    return OverlayAction::Continue;
                }
                let cur = self.answers[self.q_idx].selected;
                let next = (cur + 1) % len;
                self.answers[self.q_idx].selected = next;
                self.list_state.select(Some(next));
                return OverlayAction::Continue;
            }
            KeyCode::Char(c) if self.focus == Focus::Notes => {
                if !c.is_control() {
                    self.current_answer_mut().note.push(c);
                }
                return OverlayAction::Continue;
            }
            KeyCode::Backspace if self.focus == Focus::Notes => {
                self.current_answer_mut().note.pop();
                return OverlayAction::Continue;
            }
            // 数字键快速选题（1..n 对应固定选项，「其它」用最后一档或 0）
            KeyCode::Char(c) if self.focus == Focus::Options && c.is_ascii_digit() => {
                let len = self.options_len();
                let d = c.to_digit(10).unwrap_or(0) as usize;
                if d >= 1 && d <= len {
                    let idx = d - 1;
                    self.answers[self.q_idx].selected = idx;
                    self.list_state.select(Some(idx));
                    // 选到「其它」自动切备注
                    if idx + 1 == len {
                        self.focus = Focus::Notes;
                    }
                }
                return OverlayAction::Continue;
            }
            KeyCode::Enter => {
                return self.confirm_current();
            }
            KeyCode::Left | KeyCode::BackTab => {
                if self.q_idx > 0 {
                    self.q_idx -= 1;
                    self.focus = Focus::Options;
                    let sel = self.answers[self.q_idx].selected;
                    self.list_state.select(Some(sel));
                }
                return OverlayAction::Continue;
            }
            KeyCode::Right => {
                if self.q_idx + 1 < self.question_count() && self.answers[self.q_idx].confirmed {
                    self.q_idx += 1;
                    self.focus = Focus::Options;
                    let sel = self.answers[self.q_idx].selected;
                    self.list_state.select(Some(sel));
                }
                return OverlayAction::Continue;
            }
            _ => {}
        }
        OverlayAction::Continue
    }

    fn confirm_current(&mut self) -> OverlayAction {
        let q = match self.current_question() {
            Some(q) => q,
            None => return OverlayAction::Cancel,
        };
        let opt_count = q.options.len();
        let sel = self.answers[self.q_idx].selected;
        // 选「其它」且备注为空 → 切到备注聚焦，不前进
        if sel >= opt_count && self.answers[self.q_idx].note.trim().is_empty() {
            self.focus = Focus::Notes;
            return OverlayAction::Continue;
        }
        self.answers[self.q_idx].confirmed = true;
        if self.q_idx + 1 < self.question_count() {
            self.q_idx += 1;
            self.focus = Focus::Options;
            let sel = self.answers[self.q_idx].selected;
            self.list_state.select(Some(sel));
            OverlayAction::Continue
        } else {
            OverlayAction::Submit
        }
    }

    pub fn build_response(&self) -> UserInputResponse {
        let mut answers = std::collections::HashMap::new();
        for (i, q) in self.request.questions.iter().enumerate() {
            let st = &self.answers[i];
            let mut entries = Vec::new();
            if st.selected < q.options.len() {
                entries.push(q.options[st.selected].label.clone());
            } else {
                entries.push(OTHER_OPTION_LABEL.to_string());
            }
            let note = st.note.trim();
            if !note.is_empty() {
                entries.push(format!("{USER_NOTE_PREFIX}{note}"));
            }
            answers.insert(
                q.id.clone(),
                UserInputAnswer {
                    answers: entries,
                },
            );
        }
        UserInputResponse { answers }
    }

    pub fn render(&mut self, f: &mut Frame, area: ratatui::layout::Rect) {
        f.render_widget(Clear, area);
        let q_i = self.q_idx + 1;
        let q_n = self.question_count();
        let title = format!(" 问答卡片  {q_i}/{q_n}  ↑↓选择  Enter确认  Tab备注  Esc取消 ");
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(Color::Cyan));
        let inner = block.inner(area);
        f.render_widget(block, area);

        let Some(q) = self.current_question() else {
            return;
        };

        let chunks = ratatui::layout::Layout::default()
            .direction(ratatui::layout::Direction::Vertical)
            .constraints([
                ratatui::layout::Constraint::Length(1), // header
                ratatui::layout::Constraint::Length(2), // question
                ratatui::layout::Constraint::Min(3),    // options
                ratatui::layout::Constraint::Length(2), // notes
                ratatui::layout::Constraint::Length(1), // help
            ])
            .split(inner);

        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                format!("【{}】", q.header),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        f.render_widget(header, chunks[0]);

        let question = Paragraph::new(q.question.clone()).wrap(Wrap { trim: false });
        f.render_widget(question, chunks[1]);

        let sel = self.answers[self.q_idx].selected;
        let mut items: Vec<ListItem> = q
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let recommended = o.label.contains("(推荐)") || o.label.contains("（推荐）");
                let marker = if i == sel { "▸ " } else { "  " };
                let label_style = if recommended {
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD)
                } else if i == sel {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                let line = Line::from(vec![
                    Span::raw(format!("{marker}{}. ", i + 1)),
                    Span::styled(o.label.clone(), label_style),
                    Span::styled(
                        format!("  — {}", o.description),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]);
                ListItem::new(line)
            })
            .collect();
        // 「其它」
        let other_idx = q.options.len();
        let other_marker = if sel == other_idx { "▸ " } else { "  " };
        let other_style = if sel == other_idx {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        items.push(ListItem::new(Line::from(vec![
            Span::raw(format!("{other_marker}{}. ", other_idx + 1)),
            Span::styled(OTHER_OPTION_LABEL, other_style),
            Span::styled(
                format!("  — {OTHER_OPTION_DESCRIPTION}"),
                Style::default().fg(Color::DarkGray),
            ),
        ])));

        let list = List::new(items).highlight_symbol("");
        self.list_state.select(Some(sel));
        f.render_stateful_widget(list, chunks[2], &mut self.list_state);

        let note = &self.answers[self.q_idx].note;
        let notes_focused = self.focus == Focus::Notes;
        let notes_label = if notes_focused {
            format!("备注▸ {note}█")
        } else {
            format!("备注  {note}")
        };
        let notes_style = if notes_focused {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        f.render_widget(Paragraph::new(Span::styled(notes_label, notes_style)), chunks[3]);

        let help = if self.q_idx + 1 < q_n {
            "Enter 确认本题并前进 · ←上一题 · 选「其它」可填备注"
        } else {
            "Enter 提交全部答案 · ←上一题 · Esc 取消"
        };
        f.render_widget(
            Paragraph::new(Span::styled(help, Style::default().fg(Color::DarkGray))),
            chunks[4],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_agent::{UserQuestionOption, yes_no_request};

    #[test]
    fn yes_no_submit_yes() {
        let req = yes_no_request(
            "dispatch",
            "派修",
            "是否收集草案？",
            "收集草案",
            "开始",
            "合并要求",
            "稍后",
        );
        let mut st = OverlayState::new(req);
        assert_eq!(st.handle_key(KeyCode::Enter), OverlayAction::Submit);
        let resp = st.build_response();
        assert!(resp.is_yes("dispatch"));
    }

    #[test]
    fn multi_question_advance() {
        let req = UserInputRequest {
            questions: vec![
                UserQuestion {
                    id: "a".into(),
                    header: "A".into(),
                    question: "Qa?".into(),
                    options: vec![
                        UserQuestionOption {
                            label: "1".into(),
                            description: "x".into(),
                        },
                        UserQuestionOption {
                            label: "2".into(),
                            description: "y".into(),
                        },
                    ],
                    is_other: true,
                },
                UserQuestion {
                    id: "b".into(),
                    header: "B".into(),
                    question: "Qb?".into(),
                    options: vec![
                        UserQuestionOption {
                            label: "3".into(),
                            description: "x".into(),
                        },
                        UserQuestionOption {
                            label: "4".into(),
                            description: "y".into(),
                        },
                    ],
                    is_other: true,
                },
            ],
        };
        let mut st = OverlayState::new(req);
        assert_eq!(st.handle_key(KeyCode::Enter), OverlayAction::Continue);
        assert_eq!(st.q_idx, 1);
        assert_eq!(st.handle_key(KeyCode::Enter), OverlayAction::Submit);
    }

    #[test]
    fn other_requires_note() {
        let req = yes_no_request("x", "H", "Q?", "是", "y", "否", "n");
        let mut st = OverlayState::new(req);
        // 选「其它」（index 2）
        st.answers[0].selected = 2;
        assert_eq!(st.handle_key(KeyCode::Enter), OverlayAction::Continue);
        assert_eq!(st.focus, Focus::Notes);
        st.handle_key(KeyCode::Char('自'));
        st.handle_key(KeyCode::Char('定'));
        assert_eq!(st.handle_key(KeyCode::Enter), OverlayAction::Submit);
        let resp = st.build_response();
        let a = &resp.answers["x"].answers;
        assert!(a.iter().any(|s| s == OTHER_OPTION_LABEL));
        assert!(a.iter().any(|s| s.starts_with(USER_NOTE_PREFIX)));
    }

    #[test]
    fn esc_cancels() {
        let req = yes_no_request("x", "H", "Q?", "是", "y", "否", "n");
        let mut st = OverlayState::new(req);
        assert_eq!(st.handle_key(KeyCode::Esc), OverlayAction::Cancel);
    }
}
