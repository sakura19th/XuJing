//! 大纲三技法提取：master / volume_chapter / beats（独立审计 + 独立表）。

use crate::checkpoint::{
    infer_stage, invalidate_from, load_checkpoint, load_sample_chapter, write_checkpoint,
    write_sample_chapter, ExtractCheckpoint, ExtractStage,
};
use crate::chunk::{chunk_text_with_chapter_limit, ChunkOptions, TextChunk};
use crate::writing_style::{
    load_ui_pending, normalize_extract_source, read_novel_file, try_restore_extract_ui,
    write_ui_pending, ExtractResumeResult, ExtractUiPending, StyleAuditReport,
    WritingStyleExtractResult,
};
use crate::{
    emit_progress, stream_collect, EvolutionError, EvolutionInput, EvolutionStrategy,
    ExtractProgress,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use xujing_core::{CraftExtractKind, CraftProfileRow, PendingCraftUpdate};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;
mod extractor;
pub use extractor::*;
mod profile;
pub use profile::*;
mod sample;
use sample::*;
mod pollution;
pub use pollution::*;
mod io;
pub use io::*;
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolve_kind_pe_prefix() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_pe_kind_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pe = dir.join("pe_123_abc");
        fs::create_dir_all(&pe).unwrap();
        assert_eq!(
            resolve_extract_kind_from_run(&pe),
            CraftExtractKind::ParagraphEffect
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_kind_from_checkpoint_paragraph_effect() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_pe_cp_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 故意用非 pe_ 目录名，靠 checkpoint.kind
        let run = dir.join("run_misc");
        fs::create_dir_all(&run).unwrap();
        write_checkpoint(
            &run,
            &ExtractCheckpoint::new(ExtractStage::Analyzing, "/tmp/a.txt")
                .with_kind("paragraph_effect"),
        )
        .unwrap();
        assert_eq!(
            resolve_extract_kind_from_run(&run),
            CraftExtractKind::ParagraphEffect
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn beats_pick_sample_uses_three_chapters() {
        let chapters: Vec<crate::chunk::ChapterSpan> = (0..=5)
            .map(|n| {
                let title = if n == 0 {
                    "开篇".into()
                } else {
                    format!("第{n}章")
                };
                crate::chunk::ChapterSpan {
                    title,
                    text: format!("正文{n}"),
                    start_char: 0,
                    end_char: 10,
                }
            })
            .collect();
        let (title, text) = pick_sample(
            CraftExtractKind::OutlineBeats,
            &chapters,
            "full",
            "seed-beats",
        );
        assert!(title.starts_with("细纲抽样"), "{title}");
        let headers = text.matches("【第").count();
        assert_eq!(headers, 3, "expected 3 chapter headers in {text}");
        assert!(!text.contains("【开篇】"), "{text}");
    }

    #[test]
    fn vc_pick_sample_uses_ten_chapter_window() {
        let chapters: Vec<crate::chunk::ChapterSpan> = (0..=15)
            .map(|n| {
                let title = if n == 0 {
                    "开篇".into()
                } else {
                    format!("第{n}章")
                };
                crate::chunk::ChapterSpan {
                    title,
                    text: format!("正文{n}"),
                    start_char: 0,
                    end_char: 10,
                }
            })
            .collect();
        let (title, text) = pick_sample(
            CraftExtractKind::OutlineVolumeChapter,
            &chapters,
            "full",
            "seed-vc",
        );
        assert!(title.starts_with("十章单元抽样"), "{title}");
        let headers = text.matches("【第").count();
        assert_eq!(headers, 10, "expected 10 chapter headers in {text}");
        assert!(!text.contains("【开篇】"), "{text}");
    }

    #[test]
    fn outline_chunk_prompt_keeps_full_text() {
        use xujing_llm::StubProvider;
        let strategy = OutlineCraftExtractor::new(
            CraftExtractKind::OutlineMaster,
            Arc::new(StubProvider::new()),
        );
        let marker = "【CHUNK_TAIL_MARKER_XYZ】";
        let mut body = "甲".repeat(80_010);
        body.push_str(marker);
        let chunk = TextChunk {
            index: 0,
            text: body,
            start_char: 0,
            end_char: 80_010 + marker.chars().count(),
            approx_tokens: 20_100,
        };
        let prompt = strategy.build_chunk_prompt(&chunk, 1).unwrap();
        assert!(
            prompt.contains(marker),
            "chunk prompt must keep full text beyond 80k chars"
        );
    }

    #[test]
    fn master_keys_detected() {
        let v = json!({"one_liner": "x", "prompt_block": "y"});
        let miss = missing_required_keys(CraftExtractKind::OutlineMaster, &v);
        assert!(miss.contains(&"core".into()));
        assert!(miss.contains(&"cast_distribution".into()));
    }

    #[test]
    fn pollution_hits_when_marker_in_profile() {
        let profile = json!({
            "one_liner": "银面传说式高压生存",
            "prompt_block": "按银面传说结构写",
        });
        let card = json!({"title": "匿名总纲卡", "summary": "甲乙对立"});
        let hits = outline_pollution_hits(
            &profile,
            &card,
            "第一章 开场",
            "甲走进某处。书名见《银面传说》。",
            "extractor/无关文件.txt",
        );
        assert!(
            hits.iter().any(|h| h.contains("银面")),
            "expected 银面 from 《书名》, got {hits:?}"
        );
    }

    #[test]
    fn pollution_ignores_kaipian_meta_header() {
        let profile = json!({
            "plot_type_mix": {
                "world": "世界观展示自然融入剧情，不单独开篇，占比约10%"
            },
            "prompt_block": "先定结局；甲乙配额",
        });
        let card = json!({"title": "匿名总纲卡", "summary": "起承转合职责"});
        let hits = outline_pollution_hits(
            &profile,
            &card,
            "二十章连续抽样",
            "【开篇】\n甲走进某处。\n\n---\n\n【第33章 某处】\n乙加压。",
            "extractor/sample.txt",
        );
        assert!(
            !hits.iter().any(|h| h == "开篇"),
            "开篇 must not be pollution, got {hits:?}"
        );
        assert!(hits.is_empty(), "unexpected hits: {hits:?}");
    }

    #[test]
    fn pollution_clean_when_anonymous() {
        let profile = json!({
            "one_liner": "三幕清晰",
            "prompt_block": "先定结局；甲乙配额 3-6",
        });
        let card = json!({"title": "匿名总纲卡", "summary": "起承转合职责"});
        let hits = outline_pollution_hits(
            &profile,
            &card,
            "第一章 起",
            "甲走进某处。",
            "extractor/sample.txt",
        );
        assert!(hits.is_empty(), "unexpected hits: {hits:?}");
    }

    #[test]
    fn character_pollution_ignores_sample_card_only() {
        let profile = json!({
            "one_liner": "可复用人物技法",
            "prompt_block": "按角色类型写；甲乙配额",
        });
        // 人物审计：空 card = 只扫 Profile；抽样正文/书名标记不会因卡上「银面」而否决
        let hits = outline_pollution_hits(
            &profile,
            &json!({}),
            "第57章 无光之海",
            "隗辛说银面来了。《银面传说》",
            "extractor/穿进赛博游戏后干掉BOSS成功上位1.txt",
        );
        assert!(
            hits.is_empty(),
            "clean profile + empty card must not fail on sample markers alone, got {hits:?}"
        );
    }

    #[test]
    fn character_pollution_still_hits_dirty_profile() {
        let profile = json!({
            "one_liner": "银面传说式高压生存",
            "prompt_block": "按银面结构写",
        });
        let hits = outline_pollution_hits(
            &profile,
            &json!({}),
            "第一章",
            "甲走进某处。书名见《银面传说》。",
            "extractor/无关文件.txt",
        );
        assert!(
            hits.iter().any(|h| h.contains("银面")),
            "dirty profile must still hit, got {hits:?}"
        );
    }

    #[test]
    fn strip_sample_origin_items_keeps_profile_fails() {
        let mut score = json!({
            "hard_fails": [
                "抽样卡含疑似角色专名'银面'",
                "缺必填键：prompt_block",
                "专名污染：银面"
            ],
            "revise_hints": ["将抽样卡中银面替换为甲", "补齐 Profile 键"],
            "tracks": {
                "de_proper": {
                    "score": 3,
                    "notes": ["抽样卡回写专名", "Profile 无专名"]
                }
            }
        });
        strip_sample_origin_audit_items(&mut score);
        let fails = json_string_list(score.get("hard_fails"));
        assert!(fails.iter().any(|s| s.contains("缺必填键")));
        assert!(fails.iter().any(|s| s.contains("专名污染")));
        assert!(!fails.iter().any(|s| s.contains("抽样卡")));
        let hints = json_string_list(score.get("revise_hints"));
        assert!(hints.iter().any(|s| s.contains("补齐 Profile")));
        assert!(!hints.iter().any(|s| s.contains("抽样卡")));
        let notes = score["tracks"]["de_proper"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0], "Profile 无专名");
    }

    #[test]
    fn master_pick_sample_uses_twenty_chapter_window() {
        let chapters: Vec<crate::chunk::ChapterSpan> = (1..=25)
            .map(|n| crate::chunk::ChapterSpan {
                title: format!("第{n}章"),
                text: format!("正文{n}"),
                start_char: 0,
                end_char: 10,
            })
            .collect();
        let (title, text) = pick_sample(
            CraftExtractKind::OutlineMaster,
            &chapters,
            "full",
            "seed",
        );
        assert!(
            title.starts_with("二十章连续抽样"),
            "unexpected title: {title}"
        );
        // seed 哈希决定起点；窗长固定 20，应覆盖连续 20 章且不含窗外章。
        let mut present = 0usize;
        for n in 1..=25 {
            if text.contains(&format!("第{n}章")) {
                present += 1;
            }
        }
        assert_eq!(present, 20, "expected exactly 20 chapters in sample, got {present}; text={text}");
        // 标题区间与正文一致：抽出起止章号
        assert!(title.contains('-'), "{title}");
    }

    #[test]
    fn profile_row_has_prompt() {
        let p = json!({
            "one_liner": "三幕清晰",
            "style_path": "总纲",
            "prompt_block": "先定结局",
            "core": {},
        });
        let row = profile_to_craft_row(CraftExtractKind::OutlineMaster, &p, "extractor/a.txt");
        assert!(row.title.contains("总纲"));
        assert_eq!(row.prompt_block, "先定结局");
    }

    #[tokio::test]
    async fn outline_master_stub_pipeline() {
        use xujing_llm::StubProvider;
        let strategy = OutlineCraftExtractor::new(
            CraftExtractKind::OutlineMaster,
            Arc::new(StubProvider::new()),
        );
        let dir = tempfile::tempdir().unwrap();
        let novel = dir.path().join("sample.txt");
        std::fs::write(
            &novel,
            "第一章 起\n甲走进某处。\n\n第二章 承\n乙加压。\n\n第三章 转\n中点伪胜。\n\n第四章 合\n回扣。\n",
        )
        .unwrap();
        let result = strategy
            .run_full(EvolutionInput {
                path: Some(novel.to_string_lossy().into()),
                project_id: "p".into(),
                craft_types: vec![],
                text_excerpt: None,
                model: "stub".into(),
                temperature: None,
                extra_body: None,
                merge_llm: None,
                audit_llm: None,
                revise_llm: None,
                chunk_tokens: Some(50_000),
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
        assert_eq!(result.pending.kind, CraftExtractKind::OutlineMaster);
        assert!(result.pending.row.is_some());
        for k in required_profile_keys(CraftExtractKind::OutlineMaster) {
            assert!(result.profile.get(*k).is_some(), "missing key {k}");
        }
    }
}
