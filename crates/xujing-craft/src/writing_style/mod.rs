//! extractor_writing_style：切段文风 → StyleProfile 汇总 → 章级审计 → PendingCraftUpdate。

use crate::checkpoint::{
    infer_stage, invalidate_from, load_checkpoint, load_sample_chapter, write_checkpoint,
    write_sample_chapter, ExtractCheckpoint, ExtractStage,
};
use crate::chunk::{chunk_text_with_chapter_limit, ChapterSpan, ChunkOptions, TextChunk};
use crate::{
    emit_progress, stream_collect, CraftTypeDef, EvolutionError, EvolutionInput, EvolutionStrategy,
    ExtractProgress,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use xujing_core::{CraftExtractKind, PendingCraftUpdate, WritingStyleCraft};
use xujing_llm::LlmProvider;
use xujing_templates::{banned_words_seed_text, TemplateEngine};
mod types;
pub use types::*;
mod pipeline;
mod profile;
pub use profile::*;
mod audit_summary;
pub use audit_summary::*;
mod ui_pending;
pub use ui_pending::*;
mod novel_io;
pub use novel_io::*;
mod prompts;
pub use prompts::*;
mod craft_types;
pub use craft_types::*;
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tempfile::tempdir;
    use xujing_llm::StubProvider;

    #[test]
    fn audit_summary_is_scannable() {
        let audit = StyleAuditReport {
            chapter_title: "第2章 中段".into(),
            overall: 7.0,
            suggest_pass: false,
            scores: json!({"语言质感": 7, "叙事节奏": 6}),
            hard_fails: vec!["节奏偏慢".into()],
            strengths: vec!["短句贴合".into()],
            fix_actions: vec!["压缩过渡段".into()],
            comment: "写法接近，节奏需压".into(),
            generated_preview: "甲走进雨里。乙没有说话。".into(),
            outline_summary: "雨夜对峙".into(),
        };
        let s = audit_report_summary(&audit);
        assert!(s.contains("══ 文风审计 ══"));
        assert!(s.contains("【分项】"));
        assert!(s.contains("语言质感"));
        assert!(s.contains("【硬伤】"));
        assert!(s.contains("【仿写预览】"));
        assert!(s.contains("y 通过入库确认"));

        let s2 = audit_report_summary_for(&audit, "人物", false);
        assert!(s2.contains("══ 人物审计 ══"));
        assert!(s2.contains("【抽样卡摘要】"));
        assert!(!s2.contains("【仿写预览】"));
    }

    #[test]
    fn profile_to_writing_style_row_rich() {
        let profile = json!({
            "one_liner": "克制短句",
            "style_path": "克制留白型",
            "prompt_block": "用短句。",
            "do": ["感官细节"],
            "dont": ["空泛抒情"],
            "taboos": ["禁止专名", "仿佛", "宛如"],
            "anti_ai_markers": ["拒绝段末升华"],
            "human_signatures": [{
                "trait": "物件代情绪",
                "examples": ["甲拧戒指。", "乙掐杯沿。", "烟灰落在鞋面。"]
            }],
            "dimensions": [{
                "name": "语言质感",
                "summary": "短句为主",
                "metrics": {"avg_sentence_chars": 12},
                "examples": ["甲停住。", "灯灭了。", "雨停了。"],
                "do": ["短句"],
                "dont": ["长修饰"],
                "tags": ["克制"],
                "confidence": "高"
            }]
        });
        let c = profile_to_writing_style_row(&profile, "extractor/sample.txt");
        assert!(c.title.contains("克制短句"));
        assert_eq!(c.style_path, "克制留白型");
        assert_eq!(c.source_path, "extractor/sample.txt");
        assert!(c.prompt_block.contains("用短句"));
        assert!(c.profile_json.contains("人类指纹") || c.profile_json.contains("human_signatures"));
        assert!(c.profile_json.contains("仿佛"));
    }

    #[test]
    fn resolve_style_path_prefers_majority_over_mixed() {
        let merged = json!({
            "one_liner": "市井口语、密集吐槽的快节奏中国网文风格",
            "style_path": "混合型",
        });
        let partials = vec![
            json!({"style_path": "中国网文型", "one_liner": "a"}),
            json!({"style_path": "中国网文型", "one_liner": "b"}),
            json!({"style_path": "节奏驱动型", "one_liner": "c"}),
            json!({"style_path": "混合型", "one_liner": "d"}),
        ];
        assert_eq!(resolve_style_path(&merged, &partials), "中国网文型");
    }

    #[test]
    fn normalize_rejects_pipe_enum_copy() {
        assert!(normalize_style_path("修辞密集型|克制留白型|节奏驱动型|混合型|中国网文型").is_none());
        assert_eq!(
            normalize_style_path("克制留白型").as_deref(),
            Some("克制留白型")
        );
    }

    #[test]
    fn resolve_falls_back_to_one_liner_hint() {
        let merged = json!({
            "one_liner": "轻松幽默、克制留白的稳健布局流",
            "style_path": "混合型",
        });
        assert_eq!(resolve_style_path(&merged, &[]), "克制留白型");
    }

    #[test]
    fn parse_profile_from_legacy_crafts_shape() {
        let raw = r#"{"crafts":[{"craft_type":"文风","title":"短句","content":"冲突用短句。","source_hint":""}]}"#;
        let p = parse_style_profile(raw).unwrap();
        let c = profile_to_candidates(&p);
        assert!(!c.prompt_block.is_empty() || !c.profile_json.is_empty());
    }

    #[tokio::test]
    async fn run_full_stub_produces_audit() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("sample.md");
        std::fs::write(
            &p,
            "第1章 开端\n甲走进雨里。\n第2章 中段\n乙没有说话，只把灯拧亮。走廊很长。\n第3章 收束\n门外有脚步声。\n",
        )
        .unwrap();
        let strategy = WritingStyleExtractor::new(Arc::new(StubProvider::new()));
        let result = strategy
            .run_full(EvolutionInput {
                path: Some(p.to_string_lossy().into()),
                project_id: "p1".into(),
                craft_types: default_craft_types(),
                text_excerpt: None,
                model: "stub".into(),
                temperature: None,
                extra_body: None,
                merge_llm: None,
                audit_llm: None,
                revise_llm: None,
                chunk_tokens: Some(10_000),
                overlap_tokens: Some(0),
                prefer_chapter_boundary: Some(true),
                extract_unit: crate::ExtractUnitMode::Chapter,
                project_root: Some(dir.path().to_string_lossy().into()),
                cancel: None,
                progress: None,
                max_chunks: None,
                max_chapters: None,
                brief: None,
                existing_global_effects_summary: None,
                focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
                window_tokens: None,
            })
            .await
            .unwrap();
        assert!(result.pending.row.is_some());
        assert!(!result.audit.chapter_title.is_empty());
        assert!(result.run_dir.is_some());
    }

    #[test]
    fn decode_utf8_passthrough() {
        let s = "甲走进雨里";
        assert_eq!(decode_novel_bytes(s.as_bytes()).unwrap(), s);
        let with_bom = {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(s.as_bytes());
            v
        };
        assert_eq!(decode_novel_bytes(&with_bom).unwrap(), s);
    }

    #[test]
    fn decode_gbk_fallback() {
        let (gbk, _, _) = encoding_rs::GBK.encode("中文小说");
        let out = decode_novel_bytes(&gbk).unwrap();
        assert_eq!(out, "中文小说");
    }

    #[test]
    fn list_skips_readme() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("README.txt"), "x").unwrap();
        std::fs::write(dir.path().join("a.txt"), "正文").unwrap();
        let list = list_extractor_novels(dir.path()).unwrap();
        assert_eq!(list.len(), 1);
    }
}
