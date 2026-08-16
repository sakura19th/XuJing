//! 人物点名：主角 + 最多 4 名重要人物。

use crate::chunk::ChapterSpan;
use crate::writing_style::parse_json_value;
use crate::{emit_progress, stream_collect, EvolutionError, EvolutionInput, ExtractProgress, StageLlm};
use serde_json::json;
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

#[derive(Debug, Clone, Default)]
pub struct CharacterRoster {
    pub protagonist: String,
    pub others: Vec<String>,
}

impl CharacterRoster {
    pub fn all_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        let p = self.protagonist.trim();
        if !p.is_empty() {
            out.push(p.to_string());
        }
        for o in &self.others {
            let t = o.trim();
            if t.is_empty() {
                continue;
            }
            if out.iter().any(|x| x == t) {
                continue;
            }
            if out.len() >= 5 {
                break;
            }
            out.push(t.to_string());
        }
        if out.is_empty() {
            out.push("主角".into());
        }
        out
    }
}

pub fn roster_focus_string(names: &[String]) -> Option<String> {
    let joined = names
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("，");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn sample_units_text(units: &[ChapterSpan]) -> String {
    if units.is_empty() {
        return String::new();
    }
    let n = units.len();
    let idxs = if n == 1 {
        vec![0]
    } else if n == 2 {
        vec![0, 1]
    } else {
        vec![0, n / 2, n - 1]
    };
    let mut parts = Vec::new();
    for i in idxs {
        let u = &units[i];
        let title = if u.title.trim().is_empty() {
            format!("单元{}", i + 1)
        } else {
            u.title.clone()
        };
        let chars: Vec<char> = u.text.chars().collect();
        let take = chars.len().min(2500);
        let body: String = chars.into_iter().take(take).collect();
        parts.push(format!("【{title}】\n{body}"));
    }
    parts.join("\n\n")
}

fn parse_roster(raw: &str) -> CharacterRoster {
    let Some(v) = parse_json_value(raw) else {
        return CharacterRoster {
            protagonist: "主角".into(),
            others: Vec::new(),
        };
    };
    let protagonist = v
        .get("protagonist")
        .and_then(|x| x.as_str())
        .unwrap_or("主角")
        .trim()
        .to_string();
    let others = v
        .get("others")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(4)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    CharacterRoster {
        protagonist: if protagonist.is_empty() {
            "主角".into()
        } else {
            protagonist
        },
        others,
    }
}

pub async fn pick_character_roster(
    provider: &dyn LlmProvider,
    input: &EvolutionInput,
    templates: Option<&TemplateEngine>,
    units: &[ChapterSpan],
) -> Result<CharacterRoster, EvolutionError> {
    let sample = sample_units_text(units);
    if sample.trim().is_empty() {
        return Ok(CharacterRoster {
            protagonist: "主角".into(),
            others: Vec::new(),
        });
    }
    let user = if let Some(engine) = templates {
        engine
            .render(
                "extractor_character_roster.jinja",
                &json!({ "sample_text": sample }),
            )
            .unwrap_or_else(|_| format!("【抽样正文】\n{sample}"))
    } else {
        format!("【抽样正文】\n{sample}\n\n只输出 JSON：{{\"protagonist\":\"…\",\"others\":[…]}}")
    };

    emit_progress(
        &input.progress,
        ExtractProgress::Stage {
            label: "点名 · 主角+重要人物".into(),
        },
    );

    let llm = StageLlm {
        model: input.model.clone(),
        temperature: input.temperature,
        extra_body: input.extra_body.clone(),
    };
    let raw = match stream_collect(
        provider,
        llm,
        "你只输出合法 JSON 对象，不要 markdown 围栏。",
        &user,
        &input.progress,
        input.cancel.as_ref(),
        "点名",
    )
    .await
    {
        Ok(s) => s,
        Err(_) => {
            // stub / 失败回退
            return Ok(CharacterRoster {
                protagonist: "主角".into(),
                others: Vec::new(),
            });
        }
    };
    Ok(parse_roster(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_roster_caps_others() {
        let r = parse_roster(
            r#"{"protagonist":"甲","others":["乙","丙","丁","戊","己"]}"#,
        );
        assert_eq!(r.protagonist, "甲");
        assert_eq!(r.others.len(), 4);
        let names = r.all_names();
        assert_eq!(names.len(), 5);
    }
}
