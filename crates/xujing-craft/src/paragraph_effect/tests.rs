use super::*;
use crate::chunk::ExtractSlice;

#[test]
fn parse_analysis_json() {
    let raw = r#"{"paragraphs":[{"seq":1,"factors":["话","环"],"purpose":"开场","effect":"代入","technique":"对话抛景","usage":"章首","text_anon":"甲：雾好大。"}]}"#;
    let out = parse_paragraph_analysis(raw, 1, "甲：雾好大。乙走开。").unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].factors, vec!["话", "环"]);
}

#[test]
fn parse_analysis_fallback_on_bad_json() {
    let window = "第一段文字。\n\n第二段更长一些的内容。";
    let out = parse_paragraph_analysis("not json", 3, window).unwrap();
    assert!(out.len() >= 2);
    assert_eq!(out[0].chapter_no, 3);
    assert_eq!(out[0].purpose, "（解析失败占位）");
}

#[test]
fn renumber_seq_across_windows() {
    let mut paras = vec![
        GcParagraphInput {
            chapter_no: 1,
            seq: 1,
            purpose: "a".into(),
            ..Default::default()
        },
        GcParagraphInput {
            chapter_no: 1,
            seq: 1,
            purpose: "b".into(),
            ..Default::default()
        },
        GcParagraphInput {
            chapter_no: 1,
            seq: 2,
            purpose: "c".into(),
            ..Default::default()
        },
    ];
    for (i, p) in paras.iter_mut().enumerate() {
        p.seq = (i + 1) as i64;
    }
    assert_eq!(paras.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![1, 2, 3]);
}

#[test]
fn parse_merge_json() {
    let raw = r#"{"effects":[{"name":"零叙述开篇","slug":"cold-open","when_to_use":"章首","prompt_block":"先对话","domain":"paragraph_effect","variants":[{"label":"五句对话","factors":["话"],"structure":"[话]x5","example_anon":"…","fit":"悬疑","avoid":"说明开场","source_refs":"ch1"}]}]}"#;
    let e = parse_effects_merge(raw).unwrap();
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].variants.len(), 1);
}

#[test]
fn merge_lists_dedup_by_name() {
    let mut dst = vec![GcEffectInput {
        name: "零叙述开篇".into(),
        slug: "cold-open".into(),
        variants: vec![GcVariantInput {
            label: "a".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    merge_effect_lists(
        &mut dst,
        vec![GcEffectInput {
            name: "零叙述开篇".into(),
            slug: "cold-open".into(),
            variants: vec![GcVariantInput {
                label: "b".into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
    );
    assert_eq!(dst.len(), 1);
    assert_eq!(dst[0].variants.len(), 2);
}

#[test]
fn load_completed_skips_merge_ch002() {
    let dir = std::env::temp_dir().join(format!(
        "xujing_pe_resume_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let effects = vec![GcEffectInput {
        name: "已完成效果".into(),
        slug: "done".into(),
        ..Default::default()
    }];
    let paras = vec![GcParagraphInput {
        chapter_no: 2,
        seq: 1,
        purpose: "t".into(),
        ..Default::default()
    }];
    std::fs::write(
        dir.join("paragraph_effect_merge_ch002.json"),
        serde_json::to_string_pretty(&effects).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("paragraph_effect_ch002.json"),
        serde_json::to_string_pretty(&paras).unwrap(),
    )
    .unwrap();
    let (done, loaded_paras, loaded_effects) =
        load_completed_chapter_artifacts(&dir).unwrap();
    assert!(done.contains(&2));
    assert!(!done.contains(&3));
    assert_eq!(loaded_paras.len(), 1);
    assert_eq!(loaded_effects.len(), 1);
    assert_eq!(loaded_effects[0].name, "已完成效果");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn strip_pe_unit_artifacts_removes_merge_and_ch() {
    let dir = std::env::temp_dir().join(format!(
        "xujing_pe_strip_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("paragraph_effect_ch004.json"), "[]").unwrap();
    std::fs::write(dir.join("paragraph_effect_merge_ch004.json"), "[]").unwrap();
    std::fs::write(dir.join("paragraph_effect_merge_ch001.json"), "[]").unwrap();
    let units: HashSet<i64> = [4].into_iter().collect();
    strip_pe_unit_artifacts(&dir, &units);
    assert!(!dir.join("paragraph_effect_ch004.json").is_file());
    assert!(!dir.join("paragraph_effect_merge_ch004.json").is_file());
    assert!(dir.join("paragraph_effect_merge_ch001.json").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pe_checkpoint_and_run_meta_roundtrip() {
    let dir = std::env::temp_dir().join(format!(
        "xujing_pe_meta_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_pe_checkpoint(
        &dir,
        r"G:\_project\book.txt",
        ExtractStage::Analyzing,
        3,
    )
    .unwrap();
    write_gc_run_meta(
        &dir,
        &GcRunMeta {
            source_path: r"G:\_project\book.txt".into(),
            max_chapters: Some(ExtractSlice::range(2, 10)),
            max_chunks: None,
            extract_unit: crate::ExtractUnitMode::Chapter,
            chunk_tokens: None,
            focus_character: None,
            unit_indices: None,
            window_tokens: None,
        },
    )
    .unwrap();
    let cp = load_checkpoint(&dir).unwrap().unwrap();
    assert_eq!(cp.kind, "paragraph_effect");
    assert_eq!(cp.next_chunk_index, 3);
    assert_eq!(cp.source_path, r"G:\_project\book.txt");
    let meta = load_gc_run_meta(&dir).unwrap();
    assert_eq!(meta.max_chapters.unwrap().from, 2);
    assert_eq!(meta.max_chapters.unwrap().to, Some(10));
    assert_eq!(meta.extract_unit, crate::ExtractUnitMode::Chapter);
    let _ = std::fs::remove_dir_all(&dir);
}
