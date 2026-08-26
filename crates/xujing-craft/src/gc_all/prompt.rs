//! `/gc run all` 分析轮提示词：共享正文前缀 + 域任务后缀（利于前缀缓存）。

use crate::chunk::ChapterSpan;
use crate::EvolutionError;
use serde_json::json;
use xujing_core::CraftExtractKind;
use xujing_llm::ChatMessage;
use xujing_templates::TemplateEngine;

/// 组装三 message：system（九域相同）+ document user（九域相同）+ task user（仅本域）。
pub(crate) fn build_analyze_messages(
    eng: &TemplateEngine,
    kind: CraftExtractKind,
    ch: &ChapterSpan,
    chapter_no: i64,
    unit_index: usize,
    unit_total: usize,
    chapter_text: &str,
    task_ctx: &serde_json::Value,
) -> Result<Vec<ChatMessage>, EvolutionError> {
    let system = eng
        .render("extractor_gc_all_system.jinja", &json!({}))
        .unwrap_or_else(|_| {
            "你是虚静的全局技法提取助手。先阅读上一条用户消息中的【正文】，再严格执行下一条用户消息中的提取任务。\n只输出合法 JSON 对象，不要 markdown 围栏，不要解释。"
                .into()
        });
    let document = render_document(
        eng,
        ch,
        chapter_no,
        unit_index,
        unit_total,
        chapter_text,
    )?;
    let task = render_task(eng, kind, task_ctx)?;
    Ok(vec![
        ChatMessage::system(system),
        ChatMessage::user(document),
        ChatMessage::user(task),
    ])
}

pub(super) fn render_document(
    eng: &TemplateEngine,
    ch: &ChapterSpan,
    chapter_no: i64,
    unit_index: usize,
    unit_total: usize,
    chapter_text: &str,
) -> Result<String, EvolutionError> {
    let ctx = json!({
        "unit_index": unit_index,
        "unit_total": unit_total.max(1),
        "chapter_no": chapter_no,
        "chapter_title": ch.title,
        "chapter_text": chapter_text,
    });
    eng.render("extractor_gc_all_document.jinja", &ctx)
        .or_else(|_| {
            Ok(format!(
                "【分析单元】\n装箱序号：{unit_index} / {}\n章号提示：{chapter_no}\n章标题：{}\n【正文】\n{chapter_text}",
                unit_total.max(1),
                ch.title,
            ))
        })
        .map_err(|e: xujing_templates::TemplateError| EvolutionError::Message(e.to_string()))
}

fn task_template(kind: CraftExtractKind) -> &'static str {
    match kind {
        CraftExtractKind::ParagraphEffect => "extractor_paragraph_effect_task.jinja",
        CraftExtractKind::ChapterOutline => "extractor_chapter_outline_task.jinja",
        CraftExtractKind::Worldview => "extractor_worldview_task.jinja",
        CraftExtractKind::CharacterCase => "extractor_character_case_task.jinja",
        CraftExtractKind::ShuangdianCase => "extractor_shuangdian_case_task.jinja",
        CraftExtractKind::VolumeOutline => "extractor_volume_outline_task.jinja",
        CraftExtractKind::WritingStyleCase => "extractor_writing_style_task.jinja",
        CraftExtractKind::Foreshadowing => "extractor_foreshadowing_task.jinja",
        CraftExtractKind::PlotLoop => "extractor_plot_loop_task.jinja",
        _ => "extractor_worldview_task.jinja",
    }
}

pub(super) fn render_task(
    eng: &TemplateEngine,
    kind: CraftExtractKind,
    ctx: &serde_json::Value,
) -> Result<String, EvolutionError> {
    let name = task_template(kind);
    eng.render(name, ctx)
        .map_err(|e| EvolutionError::Message(format!("渲染 {name} 失败：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn templates() -> TemplateEngine {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("templates");
        TemplateEngine::from_dir(&dir).expect("templates")
    }

    #[test]
    fn same_document_across_domains() {
        let eng = templates();
        let ch = ChapterSpan {
            title: "第1章".into(),
            text: "甲推开门。雾气涌入。".into(),
            start_char: 0,
            end_char: 10,
        };
        let d1 = render_document(&eng, &ch, 1, 1, 4, &ch.text).unwrap();
        let d2 = render_document(&eng, &ch, 1, 1, 4, &ch.text).unwrap();
        assert_eq!(d1, d2);
        assert!(d1.contains("【正文】"));
        assert!(d1.contains("甲推开门"));

        let pe = render_task(
            &eng,
            CraftExtractKind::ParagraphEffect,
            &json!({"factors_block": "- [环] 环境"}),
        )
        .unwrap();
        let wv = render_task(&eng, CraftExtractKind::Worldview, &json!({})).unwrap();
        assert_ne!(pe, wv);
        assert!(pe.contains("段落效果"));
        assert!(wv.contains("世界观"));

        let pl = render_task(&eng, CraftExtractKind::PlotLoop, &json!({})).unwrap();
        assert!(pl.contains("剧情循环"));
        assert!(pl.contains("plot_loop_signals"));
        assert_ne!(pl, wv);

        let msgs = build_analyze_messages(
            &eng,
            CraftExtractKind::Worldview,
            &ch,
            1,
            1,
            4,
            &ch.text,
            &json!({}),
        )
        .unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1].content, d1);
    }
}
