//! pe/co 优秀案例单元挑选。

use crate::writing_style::parse_json_value;
use crate::{emit_progress, stream_collect, EvolutionError, EvolutionInput, ExtractProgress, StageLlm};
use serde_json::json;
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

#[derive(Debug, Clone, Default)]
pub struct BestCasePicks {
    /// 0-based 单元下标。
    pub paragraph_effect: Vec<usize>,
    pub chapter_outline: Vec<usize>,
}

fn fallback_picks(unit_count: usize) -> BestCasePicks {
    let n = unit_count.min(8);
    let idxs: Vec<usize> = (0..n).collect();
    BestCasePicks {
        paragraph_effect: idxs.clone(),
        chapter_outline: idxs,
    }
}

fn parse_1based_list(v: &serde_json::Value, key: &str, unit_count: usize) -> Vec<usize> {
    let Some(arr) = v.get(key).and_then(|x| x.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let n = item.as_u64().or_else(|| {
            item.as_i64().map(|i| i as u64)
        }).or_else(|| item.as_str().and_then(|s| s.trim().parse().ok()));
        let Some(one) = n else { continue };
        if one == 0 {
            continue;
        }
        let idx = (one as usize).saturating_sub(1);
        if idx >= unit_count {
            continue;
        }
        if !out.contains(&idx) {
            out.push(idx);
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}

fn parse_picks(raw: &str, unit_count: usize) -> BestCasePicks {
    let Some(v) = parse_json_value(raw) else {
        return fallback_picks(unit_count);
    };
    let mut pe = parse_1based_list(&v, "paragraph_effect", unit_count);
    let mut co = parse_1based_list(&v, "chapter_outline", unit_count);
    if pe.is_empty() && co.is_empty() {
        return fallback_picks(unit_count);
    }
    if pe.is_empty() {
        pe = fallback_picks(unit_count).paragraph_effect;
    }
    if co.is_empty() {
        co = fallback_picks(unit_count).chapter_outline;
    }
    BestCasePicks {
        paragraph_effect: pe,
        chapter_outline: co,
    }
}

pub async fn pick_best_case_indices(
    provider: &dyn LlmProvider,
    input: &EvolutionInput,
    templates: Option<&TemplateEngine>,
    unit_count: usize,
    unit_previews: &[String],
) -> Result<BestCasePicks, EvolutionError> {
    if unit_count == 0 {
        return Ok(BestCasePicks::default());
    }
    let joined = unit_previews.join("\n\n");
    let user = if let Some(engine) = templates {
        engine
            .render(
                "extractor_gc_best_cases.jinja",
                &json!({
                    "unit_count": unit_count,
                    "unit_previews": joined,
                }),
            )
            .unwrap_or_else(|_| {
                format!("共 {unit_count} 单元\n{joined}\n输出 JSON paragraph_effect/chapter_outline 1-based 下标")
            })
    } else {
        format!("共 {unit_count} 单元\n{joined}\n输出 JSON")
    };

    emit_progress(
        &input.progress,
        ExtractProgress::Stage {
            label: "挑选 · pe/co 优秀案例".into(),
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
        "优秀案例",
    )
    .await
    {
        Ok(s) => s,
        Err(_) => return Ok(fallback_picks(unit_count)),
    };
    Ok(parse_picks(&raw, unit_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_picks_1based() {
        let p = parse_picks(
            r#"{"paragraph_effect":[1,3,99],"chapter_outline":[2]}"#,
            5,
        );
        assert_eq!(p.paragraph_effect, vec![0, 2]);
        assert_eq!(p.chapter_outline, vec![1]);
    }
}
