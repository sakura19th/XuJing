//! Goal 主模型计划 / 验收 JSON 解析与校验。

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use xujing_core::{GoalItemStatus, GoalPlanItem};

use crate::goal::capability::CapabilityId;
use crate::goal::planner::parse_chapter_nos_from_text;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedGoalPlan {
    pub items: Vec<GoalPlanItem>,
    /// 审计严格度：`"strict"` | `"minimal"`；None=strict（兼容旧计划）。
    #[serde(default)]
    pub audit_mode: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalVerifyDecision {
    Complete,
    Continue,
    Blocked,
}

impl GoalVerifyDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Continue => "continue",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedGoalVerify {
    pub decision: GoalVerifyDecision,
    #[serde(default)]
    pub gap: String,
    #[serde(default)]
    pub new_items: Vec<GoalPlanItem>,
}

/// LLM 常把 `id` 写成数字；统一收成字符串。
fn deserialize_opt_stringish<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Option::<Value>::deserialize(deserializer)?;
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(Value::Number(n)) => Ok(Some(n.to_string())),
        Some(other) => Err(D::Error::custom(format!(
            "expected string or number, got {other}"
        ))),
    }
}

#[derive(Debug, Deserialize)]
struct RawPlanItem {
    #[serde(default, deserialize_with = "deserialize_opt_stringish")]
    id: Option<String>,
    title: Option<String>,
    capability: Option<String>,
    thread: Option<String>,
    chapter_no: Option<i64>,
    extract_kind: Option<String>,
    extract_source: Option<String>,
    max_chapters: Option<usize>,
    brief: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawPlan {
    /// 先吃 Value，再逐项校验（拒绝纯字符串元素）。
    items: Option<Vec<Value>>,
    /// 审计严格度（主模型按用户输入意图给出）；缺省 None。
    audit_mode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawVerify {
    decision: Option<String>,
    gap: Option<String>,
    new_items: Option<Vec<Value>>,
}

pub fn extract_json_slice(s: &str) -> &str {
    let trimmed = s.trim();
    let body = if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_start()
            .trim_end_matches("```")
            .trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_start()
            .trim_end_matches("```")
            .trim()
    } else {
        trimmed
    };
    if let Some(start) = body.find('{') {
        if let Some(end) = body.rfind('}') {
            return &body[start..=end];
        }
    }
    body
}

fn value_to_raw_item(v: Value, field: &str, index: usize) -> Result<RawPlanItem, String> {
    match v {
        Value::Object(_) => serde_json::from_value(v)
            .map_err(|e| format!("{field}[{index}] 对象字段无效：{e}")),
        Value::String(_) => Err(format!(
            "{field}[{index}] 须为对象（含 title、capability），不能写纯字符串"
        )),
        other => Err(format!(
            "{field}[{index}] 须为对象（含 title、capability），收到：{other}"
        )),
    }
}

fn values_to_raw_items(values: Vec<Value>, field: &str) -> Result<Vec<RawPlanItem>, String> {
    let mut out = Vec::with_capacity(values.len());
    for (i, v) in values.into_iter().enumerate() {
        out.push(value_to_raw_item(v, field, i)?);
    }
    Ok(out)
}

fn normalize_item(raw: RawPlanItem, field: &str, index: usize) -> Result<GoalPlanItem, String> {
    let capability = raw
        .capability
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    if capability.is_empty() {
        return Err(format!("{field}[{index}] 缺少 capability"));
    }
    if CapabilityId::parse(&capability).is_none() {
        return Err(format!(
            "{field}[{index}] 未知 capability：{capability}（须在 Capability 目录内）"
        ));
    }
    let title = raw
        .title
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Err(format!("{field}[{index}] 缺少 title"));
    }
    let id = raw
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}", index + 1));
    Ok(GoalPlanItem {
        id,
        title,
        capability,
        thread: raw
            .thread
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
        chapter_no: raw.chapter_no.filter(|&n| n > 0),
        extract_kind: raw
            .extract_kind
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
        extract_source: raw
            .extract_source
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
        max_chapters: raw.max_chapters.filter(|&n| n > 0),
        brief: raw
            .brief
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
        status: GoalItemStatus::Pending,
        evidence: String::new(),
        judge_rounds: 0,
    })
}

fn expand_body_chapter_items(item: GoalPlanItem) -> Vec<GoalPlanItem> {
    let cap = item.capability.as_str();
    if cap != "body.audit" && cap != "body.set_chapter" {
        return vec![item];
    }
    if item.chapter_no.filter(|n| *n > 0).is_some() {
        return vec![item];
    }
    let nos = parse_chapter_nos_from_text(&item.title);
    if nos.is_empty() {
        return vec![item];
    }
    if nos.len() == 1 {
        let mut one = item;
        one.chapter_no = Some(nos[0]);
        return vec![one];
    }
    let base_id = item.id.clone();
    let base_title = item.title.clone();
    nos.into_iter()
        .map(|n| {
            let mut cloned = item.clone();
            cloned.id = format!("{base_id}-{n}");
            cloned.chapter_no = Some(n);
            cloned.title = if base_title.contains(&format!("第{n}章")) {
                base_title.clone()
            } else {
                format!("{base_title}（第{n}章）")
            };
            cloned
        })
        .collect()
}

fn normalize_items(
    raws: Vec<RawPlanItem>,
    field: &str,
    max_items: usize,
) -> Result<Vec<GoalPlanItem>, String> {
    if raws.is_empty() {
        return Err(format!("{field} 不能为空"));
    }
    if raws.len() > max_items {
        return Err(format!("{field} 超过上限 {max_items}"));
    }
    let mut out = Vec::with_capacity(raws.len());
    let mut seen = std::collections::HashSet::new();
    for (i, raw) in raws.into_iter().enumerate() {
        let item = normalize_item(raw, field, i)?;
        for mut expanded in expand_body_chapter_items(item) {
            if out.len() >= max_items {
                break;
            }
            if !seen.insert(expanded.id.clone()) {
                expanded.id = format!("{}-{}", expanded.id, out.len() + 1);
                seen.insert(expanded.id.clone());
            }
            out.push(expanded);
        }
        if out.len() >= max_items {
            break;
        }
    }
    if out.is_empty() {
        return Err(format!("{field} 展开后为空"));
    }
    Ok(out)
}

pub fn parse_goal_plan_json(raw: &str, max_items: usize) -> Result<ParsedGoalPlan, String> {
    let slice = extract_json_slice(raw);
    let parsed: RawPlan =
        serde_json::from_str(slice).map_err(|e| format!("计划 JSON 解析失败：{e}"))?;
    let values = parsed.items.unwrap_or_default();
    let raws = values_to_raw_items(values, "items")?;
    let items = normalize_items(raws, "items", max_items)?;
    let audit_mode = parsed
        .audit_mode
        .map(|m| m.trim().to_string())
        .filter(|m| m == "strict" || m == "minimal");
    Ok(ParsedGoalPlan { items, audit_mode })
}

pub fn parse_goal_verify_json(raw: &str, max_items: usize) -> Result<ParsedGoalVerify, String> {
    let slice = extract_json_slice(raw);
    let parsed: RawVerify =
        serde_json::from_str(slice).map_err(|e| format!("验收 JSON 解析失败：{e}"))?;
    let decision = match parsed.decision.as_deref().unwrap_or("").trim() {
        "complete" => GoalVerifyDecision::Complete,
        "continue" => GoalVerifyDecision::Continue,
        "blocked" => GoalVerifyDecision::Blocked,
        other => {
            return Err(format!(
                "decision 须为 complete|continue|blocked，收到：{other}"
            ));
        }
    };
    let gap = parsed.gap.unwrap_or_default().trim().to_string();
    if matches!(decision, GoalVerifyDecision::Blocked) && gap.is_empty() {
        return Err("decision=blocked 时必须提供 gap".into());
    }
    let new_items = if matches!(decision, GoalVerifyDecision::Continue) {
        let values = parsed.new_items.unwrap_or_default();
        if values.is_empty() {
            Vec::new()
        } else {
            let raws = values_to_raw_items(values, "new_items")?;
            normalize_items(raws, "new_items", max_items)?
        }
    } else {
        Vec::new()
    };
    Ok(ParsedGoalVerify {
        decision,
        gap,
        new_items,
    })
}

/// 计划项完成裁判结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGoalItemDone {
    pub done: bool,
    pub evidence: String,
    pub reason: String,
    /// done=false 时是否再执行本项。
    pub retry: bool,
}

#[derive(Debug, Deserialize)]
struct RawItemDone {
    done: Option<bool>,
    evidence: Option<String>,
    reason: Option<String>,
    retry: Option<bool>,
}

/// 解析项完成裁判 JSON：`{"done":bool,"evidence":"...","reason":"...","retry":bool}`。
pub fn parse_goal_item_done_json(raw: &str) -> Result<ParsedGoalItemDone, String> {
    let slice = extract_json_slice(raw);
    let parsed: RawItemDone =
        serde_json::from_str(slice).map_err(|e| format!("项完成裁判 JSON 无效：{e}"))?;
    let done = parsed.done.ok_or_else(|| "缺少 done 字段".to_string())?;
    let clip = |s: String| s.trim().chars().take(120).collect::<String>();
    let evidence = clip(parsed.evidence.unwrap_or_default());
    let reason = clip(parsed.reason.unwrap_or_default());
    let retry = parsed.retry.unwrap_or(!done);
    if done && evidence.is_empty() {
        return Err("done=true 时 evidence 不能为空".into());
    }
    Ok(ParsedGoalItemDone {
        done,
        evidence: if evidence.is_empty() {
            reason.clone()
        } else {
            evidence
        },
        reason,
        retry,
    })
}

/// `/goal-auto` 门闩 LLM 裁决结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGoalGate {
    /// 0-based 选项下标。
    pub choice_index: usize,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
struct RawGate {
    choice: Option<String>,
    reason: Option<String>,
}

/// 解析代确认 JSON：`{"choice":"a"|"b"|"c"|0|1|2,"reason":"..."}`。
pub fn parse_goal_gate_json(raw: &str, option_count: usize) -> Result<ParsedGoalGate, String> {
    if option_count == 0 {
        return Err("门闩无选项".into());
    }
    let slice = extract_json_slice(raw);
    let parsed: RawGate =
        serde_json::from_str(slice).map_err(|e| format!("代确认 JSON 无效：{e}"))?;
    let choice_raw = parsed
        .choice
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let choice_index = match choice_raw.as_str() {
        "a" | "0" => 0,
        "b" | "1" => 1,
        "c" | "2" => 2,
        other => {
            if let Ok(n) = other.parse::<usize>() {
                n
            } else {
                return Err(format!("choice 无效：{other}（须 a/b/c）"));
            }
        }
    };
    if choice_index >= option_count {
        return Err(format!(
            "choice 越界：{choice_index}（仅 {option_count} 项）"
        ));
    }
    let reason = parsed
        .reason
        .unwrap_or_default()
        .trim()
        .chars()
        .take(120)
        .collect::<String>();
    Ok(ParsedGoalGate {
        choice_index,
        reason,
    })
}

/// 库摘要一行，供模板注入。
pub fn format_snapshot_summary_value(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_plan_ok() {
        let raw = r#"{"items":[{"id":"a","title":"写第1章","capability":"body.set_chapter","chapter_no":1}]}"#;
        let p = parse_goal_plan_json(raw, 12).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].capability, "body.set_chapter");
    }

    #[test]
    fn reject_unknown_capability() {
        let raw = r#"{"items":[{"title":"x","capability":"nope.thing"}]}"#;
        assert!(parse_goal_plan_json(raw, 12).is_err());
    }

    #[test]
    fn parse_verify_continue() {
        let raw = r#"{"decision":"continue","gap":"第3章未改","new_items":[{"title":"回改第3章","capability":"body.set_chapter","chapter_no":3}]}"#;
        let v = parse_goal_verify_json(raw, 12).unwrap();
        assert_eq!(v.decision, GoalVerifyDecision::Continue);
        assert_eq!(v.new_items.len(), 1);
    }

    #[test]
    fn parse_plan_numeric_id() {
        let raw = r#"{"items":[{"id":1,"title":"写第1章","capability":"body.set_chapter","chapter_no":1}]}"#;
        let p = parse_goal_plan_json(raw, 12).unwrap();
        assert_eq!(p.items[0].id, "1");
    }

    #[test]
    fn parse_verify_numeric_id() {
        let raw = r#"{"decision":"continue","gap":"缺奖励","new_items":[{"id":1,"title":"补写奖励","capability":"body.set_chapter","chapter_no":3}]}"#;
        let v = parse_goal_verify_json(raw, 12).unwrap();
        assert_eq!(v.new_items[0].id, "1");
    }

    #[test]
    fn reject_new_items_plain_string() {
        let raw = r#"{"decision":"continue","gap":"缺","new_items":["在第三章细纲补全任务奖励节点"]}"#;
        let err = parse_goal_verify_json(raw, 12).unwrap_err();
        assert!(
            err.contains("不能写纯字符串"),
            "unexpected err: {err}"
        );
    }

    #[test]
    fn reject_new_items_missing_capability() {
        let raw = r#"{"decision":"continue","gap":"缺","new_items":[{"title":"补写奖励"}]}"#;
        let err = parse_goal_verify_json(raw, 12).unwrap_err();
        assert!(
            err.contains("缺少 capability"),
            "unexpected err: {err}"
        );
        assert!(err.contains("new_items[0]"), "unexpected err: {err}");
    }

    #[test]
    fn parse_gate_abc() {
        let g = parse_goal_gate_json(r#"{"choice":"b","reason":"跳过本批"}"#, 3).unwrap();
        assert_eq!(g.choice_index, 1);
        assert!(g.reason.contains("跳过"));
        assert!(parse_goal_gate_json(r#"{"choice":"c"}"#, 2).is_err());
    }

    #[test]
    fn parse_item_done_ok() {
        let p = parse_goal_item_done_json(
            r#"{"done":true,"evidence":"黄灯建议级已够该项","reason":"无红灯","retry":false}"#,
        )
        .unwrap();
        assert!(p.done);
        assert!(p.evidence.contains("黄灯"));
    }

    #[test]
    fn parse_item_done_retry() {
        let p = parse_goal_item_done_json(r#"{"done":false,"reason":"尚需修订","retry":true}"#)
            .unwrap();
        assert!(!p.done);
        assert!(p.retry);
    }

    #[test]
    fn expand_body_audit_range_into_per_chapter_items() {
        let raw = r#"{"items":[{"id":"1","title":"审计第4-6章爽点与文风","capability":"body.audit","brief":"爽点与文风"}]}"#;
        let p = parse_goal_plan_json(raw, 12).unwrap();
        assert_eq!(p.items.len(), 3);
        assert_eq!(p.items[0].chapter_no, Some(4));
        assert_eq!(p.items[1].chapter_no, Some(5));
        assert_eq!(p.items[2].chapter_no, Some(6));
        assert_eq!(p.items[0].id, "1-4");
        assert!(p.items[0].title.contains("第4章"));
        assert_eq!(p.items[0].capability, "body.audit");
    }

    #[test]
    fn backfill_single_chapter_no_from_title() {
        let raw = r#"{"items":[{"id":"a","title":"修订第四章正文并入库","capability":"body.set_chapter"}]}"#;
        let p = parse_goal_plan_json(raw, 12).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].chapter_no, Some(4));
        assert_eq!(p.items[0].id, "a");
    }
}
