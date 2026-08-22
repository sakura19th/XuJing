//! 用户问答协议 + `request_user_input` 工具（对齐 Codex，题数上限 8）。

use crate::tool::{Tool, ToolError, ToolKind, ToolResult};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const REQUEST_USER_INPUT_TOOL_NAME: &str = "request_user_input";
pub const MAX_QUESTIONS: usize = 8;
pub const OTHER_OPTION_LABEL: &str = "其它";
pub const OTHER_OPTION_DESCRIPTION: &str = "自由输入你的选择或补充说明";
pub const USER_NOTE_PREFIX: &str = "user_note: ";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserQuestionOption {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<UserQuestionOption>,
    /// 客户端是否提供「其它」自由输入（normalize 后恒为 true）。
    #[serde(default = "default_true")]
    pub is_other: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserInputRequest {
    pub questions: Vec<UserQuestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct UserInputAnswer {
    /// 选项 label；若有自由说明则另含 `user_note: …`。
    pub answers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct UserInputResponse {
    pub answers: HashMap<String, UserInputAnswer>,
}

impl UserInputResponse {
    pub fn to_tool_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn cancelled_json() -> String {
        json!({
            "cancelled": true,
            "message": "用户取消了问答，未作选择。请勿假装已拍板；可改用已有信息继续，或再次调用 request_user_input。"
        })
        .to_string()
    }

    /// 取某题首选选项 label（忽略 user_note）。
    pub fn selected_label(&self, question_id: &str) -> Option<&str> {
        let a = self.answers.get(question_id)?;
        a.answers
            .iter()
            .find(|s| !s.starts_with(USER_NOTE_PREFIX))
            .map(|s| s.as_str())
    }

    /// 取某题的备注（去掉 `user_note: ` 前缀，trim 后非空才返回）。
    /// 供无头 dsh 门闩把「修改」选项附带的 note 直接当作改稿意见使用。
    pub fn selected_note(&self, question_id: &str) -> Option<&str> {
        let a = self.answers.get(question_id)?;
        a.answers
            .iter()
            .find_map(|s| s.strip_prefix(USER_NOTE_PREFIX))
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn is_yes(&self, question_id: &str) -> bool {
        let Some(label) = self.selected_label(question_id) else {
            return false;
        };
        let base = label
            .trim()
            .trim_end_matches("(推荐)")
            .trim_end_matches("（推荐）")
            .trim();
        matches!(
            base,
            "是" | "确认"
                | "接受"
                | "覆盖"
                | "覆盖继续"
                | "提交"
                | "收集草案"
                | "统一写库"
                | "按计划执行"
                | "按缺口重计划"
        )
    }

    pub fn is_no(&self, question_id: &str) -> bool {
        let Some(label) = self.selected_label(question_id) else {
            return false;
        };
        let base = label
            .trim()
            .trim_end_matches("(推荐)")
            .trim_end_matches("（推荐）")
            .trim();
        matches!(
            base,
            "否" | "取消"
                | "丢弃"
                | "不通过"
                | "再改一版"
                | "合并要求"
                | "丢弃并暂停"
                | "取消 Goal"
                | "结束 Goal"
                | "暂停 Goal"
                | "跳过本批继续"
                | "跳过此项"
                | "重新制定计划"
                | "丢弃候选"
        )
    }
}

/// 校验并规范化：1..=8 题；每题至少 2 选项；自动确保 is_other；超限截断。
pub fn normalize_user_input_request(
    mut req: UserInputRequest,
) -> Result<(UserInputRequest, Option<String>), String> {
    if req.questions.is_empty() {
        return Err("request_user_input 至少需要 1 道题".into());
    }
    let mut warn = None;
    if req.questions.len() > MAX_QUESTIONS {
        warn = Some(format!(
            "题目数 {} 超过上限 {MAX_QUESTIONS}，已截断",
            req.questions.len()
        ));
        req.questions.truncate(MAX_QUESTIONS);
    }
    for q in &mut req.questions {
        if q.id.trim().is_empty() {
            return Err("每道题必须有非空 id".into());
        }
        if q.question.trim().is_empty() {
            return Err(format!("题目 {} 的 question 不能为空", q.id));
        }
        if q.header.trim().is_empty() {
            q.header = q.id.clone();
        }
        // 去掉模型误加的「其它」
        q.options.retain(|o| o.label.trim() != OTHER_OPTION_LABEL);
        if q.options.len() < 2 {
            return Err(format!(
                "题目 {} 至少需要 2 个互斥选项（不含「其它」）",
                q.id
            ));
        }
        if q.options.len() > 3 {
            q.options.truncate(3);
        }
        q.is_other = true;
    }
    Ok((req, warn))
}

/// 从 tool call arguments JSON 解析请求。
pub fn parse_user_input_args(args: &Value) -> Result<UserInputRequest, String> {
    serde_json::from_value(args.clone()).map_err(|e| format!("request_user_input 参数无效：{e}"))
}

/// 构造是/否二选一卡片（系统门闩用）。
pub fn yes_no_request(
    id: &str,
    header: &str,
    question: &str,
    yes_label: &str,
    yes_desc: &str,
    no_label: &str,
    no_desc: &str,
) -> UserInputRequest {
    UserInputRequest {
        questions: vec![UserQuestion {
            id: id.into(),
            header: header.into(),
            question: question.into(),
            options: vec![
                UserQuestionOption {
                    label: yes_label.into(),
                    description: yes_desc.into(),
                },
                UserQuestionOption {
                    label: no_label.into(),
                    description: no_desc.into(),
                },
            ],
            is_other: true,
        }],
    }
}

/// 构造三选一卡片（系统门闩用；客户端仍自动加「其它」）。
pub fn choice3_request(
    id: &str,
    header: &str,
    question: &str,
    a_label: &str,
    a_desc: &str,
    b_label: &str,
    b_desc: &str,
    c_label: &str,
    c_desc: &str,
) -> UserInputRequest {
    UserInputRequest {
        questions: vec![UserQuestion {
            id: id.into(),
            header: header.into(),
            question: question.into(),
            options: vec![
                UserQuestionOption {
                    label: a_label.into(),
                    description: a_desc.into(),
                },
                UserQuestionOption {
                    label: b_label.into(),
                    description: b_desc.into(),
                },
                UserQuestionOption {
                    label: c_label.into(),
                    description: c_desc.into(),
                },
            ],
            is_other: true,
        }],
    }
}

/// 注册用的 schema（给 LLM）。
pub fn request_user_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "questions": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_QUESTIONS,
                "description": "一次最多 8 题。优先阻塞项；推荐项 label 后缀「(推荐)」并放第一位。不要在 options 里放「其它」，客户端会自动加。",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {
                            "type": "string",
                            "description": "稳定 id（snake_case），用于映射答案"
                        },
                        "header": {
                            "type": "string",
                            "description": "短标题，建议不超过 12 字"
                        },
                        "question": {
                            "type": "string",
                            "description": "一句问句"
                        },
                        "options": {
                            "type": "array",
                            "minItems": 2,
                            "maxItems": 3,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "label": {
                                        "type": "string",
                                        "description": "1–8 字选项名；推荐项加「(推荐)」"
                                    },
                                    "description": {
                                        "type": "string",
                                        "description": "一句说明取舍/后果"
                                    }
                                },
                                "required": ["label", "description"]
                            }
                        }
                    },
                    "required": ["id", "header", "question", "options"]
                }
            }
        },
        "required": ["questions"]
    })
}

/// 占位 Tool：实际由 tool_loop 特判 elicitation；直接 invoke 会报错。
pub struct RequestUserInputTool;

#[async_trait]
impl Tool for RequestUserInputTool {
    fn name(&self) -> &str {
        REQUEST_USER_INPUT_TOOL_NAME
    }

    fn description(&self) -> &str {
        "向用户弹出可点击问答卡片（一次最多 8 题，每题 2–3 选项 +「其它」自由输入）。\
用于编辑汇总时拍板互斥方案/不确定项。阻塞项必须调用本工具，禁止只在正文里列 A/B。\
用户取消时会返回 cancelled，勿假装已确认。"
    }

    fn schema(&self) -> Value {
        request_user_input_schema()
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Elicit
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        Err(ToolError::Message(
            "request_user_input 须由 Tool Loop 弹出卡片处理，不能直接 invoke".into(),
        ))
    }
}

/// 人类可读摘要（写入聊天区）。
pub fn format_response_summary(req: &UserInputRequest, resp: &UserInputResponse) -> String {
    let total = req.questions.len();
    let answered = req
        .questions
        .iter()
        .filter(|q| {
            resp.answers
                .get(&q.id)
                .is_some_and(|a| !a.answers.is_empty())
        })
        .count();
    let mut lines = vec![format!("问答完成：{answered}/{total} 题已答")];
    for q in &req.questions {
        let Some(ans) = resp.answers.get(&q.id) else {
            lines.push(format!("· {}: （未答）", q.header));
            continue;
        };
        let labels: Vec<&str> = ans
            .answers
            .iter()
            .filter(|s| !s.starts_with(USER_NOTE_PREFIX))
            .map(|s| s.as_str())
            .collect();
        let note = ans
            .answers
            .iter()
            .find_map(|s| s.strip_prefix(USER_NOTE_PREFIX));
        let mut line = format!("· {}: {}", q.header, labels.join(" / "));
        if let Some(n) = note {
            if !n.is_empty() {
                line.push_str(&format!("（备注：{n}）"));
            }
        }
        lines.push(line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_ok_and_adds_is_other() {
        let req = UserInputRequest {
            questions: vec![UserQuestion {
                id: "q1".into(),
                header: "宝箱".into(),
                question: "Ch4 给什么？".into(),
                options: vec![
                    UserQuestionOption {
                        label: "A(推荐)".into(),
                        description: "范围微扩".into(),
                    },
                    UserQuestionOption {
                        label: "B".into(),
                        description: "方向判断".into(),
                    },
                ],
                is_other: false,
            }],
        };
        let (n, w) = normalize_user_input_request(req).unwrap();
        assert!(w.is_none());
        assert!(n.questions[0].is_other);
    }

    #[test]
    fn truncate_over_max() {
        let qs: Vec<_> = (0..10)
            .map(|i| UserQuestion {
                id: format!("q{i}"),
                header: format!("H{i}"),
                question: format!("Q{i}?"),
                options: vec![
                    UserQuestionOption {
                        label: "A".into(),
                        description: "a".into(),
                    },
                    UserQuestionOption {
                        label: "B".into(),
                        description: "b".into(),
                    },
                ],
                is_other: true,
            })
            .collect();
        let (n, w) = normalize_user_input_request(UserInputRequest { questions: qs }).unwrap();
        assert_eq!(n.questions.len(), MAX_QUESTIONS);
        assert!(w.unwrap().contains("截断"));
    }

    #[test]
    fn reject_empty_and_single_option() {
        assert!(normalize_user_input_request(UserInputRequest { questions: vec![] }).is_err());
        let bad = UserInputRequest {
            questions: vec![UserQuestion {
                id: "q".into(),
                header: "h".into(),
                question: "q?".into(),
                options: vec![UserQuestionOption {
                    label: "A".into(),
                    description: "a".into(),
                }],
                is_other: true,
            }],
        };
        assert!(normalize_user_input_request(bad).is_err());
    }

    #[test]
    fn yes_no_helpers() {
        let mut resp = UserInputResponse::default();
        resp.answers.insert(
            "commit".into(),
            UserInputAnswer {
                answers: vec!["统一写库".into()],
            },
        );
        assert!(resp.is_yes("commit"));
        assert!(!resp.is_no("commit"));
    }

    #[test]
    fn selected_note_extracts_user_note() {
        let mut resp = UserInputResponse::default();
        resp.answers.insert(
            "drive_prose".into(),
            UserInputAnswer {
                answers: vec!["修改".into(), "user_note: 定点改稿".into()],
            },
        );
        assert_eq!(resp.selected_note("drive_prose"), Some("定点改稿"));
        assert_eq!(resp.selected_note("missing"), None);
        // 空备注返回 None
        resp.answers.insert(
            "q2".into(),
            UserInputAnswer {
                answers: vec!["修改".into(), "user_note:   ".into()],
            },
        );
        assert_eq!(resp.selected_note("q2"), None);
    }
}
