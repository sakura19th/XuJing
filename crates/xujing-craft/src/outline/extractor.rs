//! extractor
use super::*;


/// 参数化大纲技法提取器（三种 kind 各注册一份）。
pub struct OutlineCraftExtractor {
    pub(super) kind: CraftExtractKind,
    pub(super) provider: Arc<dyn LlmProvider>,
    pub(super) templates: Option<TemplateEngine>,
}

impl OutlineCraftExtractor {
    pub fn new(kind: CraftExtractKind, provider: Arc<dyn LlmProvider>) -> Self {
        assert!(
            matches!(
                kind,
                CraftExtractKind::OutlineMaster
                    | CraftExtractKind::OutlineVolumeChapter
                    | CraftExtractKind::OutlineBeats
                    | CraftExtractKind::Character
                    | CraftExtractKind::Shuangdian
            ),
            "OutlineCraftExtractor 支持大纲三 kind、character、shuangdian"
        );
        let templates = default_templates_dir()
            .and_then(|p| TemplateEngine::from_dir(&p).ok());
        Self {
            kind,
            provider,
            templates,
        }
    }

    pub fn kind(&self) -> CraftExtractKind {
        self.kind
    }

    pub(super) fn tpl_prefix(&self) -> &'static str {
        match self.kind {
            CraftExtractKind::OutlineMaster => "extractor_outline_master",
            CraftExtractKind::OutlineVolumeChapter => "extractor_outline_volume_chapter",
            CraftExtractKind::OutlineBeats => "extractor_outline_beats",
            CraftExtractKind::Character => "extractor_character",
            CraftExtractKind::Shuangdian => "extractor_shuangdian",
            _ => unreachable!(),
        }
    }

    pub(super) fn profile_filename(&self) -> &'static str {
        match self.kind {
            CraftExtractKind::OutlineMaster => "outline_master_profile.json",
            CraftExtractKind::OutlineVolumeChapter => "outline_volume_chapter_profile.json",
            CraftExtractKind::OutlineBeats => "outline_beats_profile.json",
            CraftExtractKind::Character => "character_profile.json",
            CraftExtractKind::Shuangdian => "shuangdian_profile.json",
            _ => "outline_profile.json",
        }
    }

    pub(super) fn partial_prefix(&self) -> &'static str {
        self.kind.as_str()
    }
}

#[async_trait]
impl EvolutionStrategy for OutlineCraftExtractor {
    fn name(&self) -> &str {
        self.kind.strategy_name()
    }

    async fn run(&self, input: EvolutionInput) -> Result<PendingCraftUpdate, EvolutionError> {
        Ok(self.run_full(input).await?.pending)
    }
}

impl OutlineCraftExtractor {
    pub async fn run_full(
        &self,
        input: EvolutionInput,
    ) -> Result<WritingStyleExtractResult, EvolutionError> {
        let path_str = input
            .path
            .clone()
            .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
        let run_dir = input
            .project_root
            .as_ref()
            .map(|root| prepare_run_dir(Path::new(root), &path_str, self.kind))
            .transpose()?;
        self.run_pipeline(&input, &path_str, run_dir, true, 0)
            .await
    }

    pub async fn resume_run(
        &self,
        mut input: EvolutionInput,
        run_dir: PathBuf,
    ) -> Result<ExtractResumeResult, EvolutionError> {
        if let Some(restored) = try_restore_extract_ui(&run_dir)? {
            return Ok(restored);
        }
        let stage = infer_stage(&run_dir);
        let cp = load_checkpoint(&run_dir)?.unwrap_or_else(|| {
            ExtractCheckpoint::new(stage, input.path.clone().unwrap_or_default())
                .with_kind(self.kind.as_str())
        });
        let path_str = if cp.source_path.is_empty() {
            input
                .path
                .clone()
                .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?
        } else {
            cp.source_path.clone()
        };
        input.path = Some(path_str.clone());
        let need_analyze = stage == ExtractStage::Analyzing
            || !run_dir.join(self.profile_filename()).is_file();
        let analyze_from = if need_analyze && stage == ExtractStage::Analyzing {
            cp.next_chunk_index
        } else if need_analyze {
            0
        } else {
            usize::MAX
        };
        let result = self
            .run_pipeline(&input, &path_str, Some(run_dir), need_analyze, analyze_from)
            .await?;
        Ok(ExtractResumeResult::Ran(result))
    }

    pub async fn back_and_resume(
        &self,
        input: EvolutionInput,
        run_dir: PathBuf,
        stage: ExtractStage,
    ) -> Result<ExtractResumeResult, EvolutionError> {
        if matches!(stage, ExtractStage::Done) {
            return Err(EvolutionError::Message("不能 back 到 done".into()));
        }
        invalidate_from(&run_dir, stage)?;
        if stage == ExtractStage::Confirm {
            let pending = load_pending_outline(&run_dir).or_else(|_| {
                load_ui_pending(&run_dir).map(|ui| ui.pending)
            })?;
            write_checkpoint(
                &run_dir,
                &ExtractCheckpoint::new(ExtractStage::Confirm, &pending.source_path)
                    .with_kind(self.kind.as_str()),
            )?;
            return Ok(ExtractResumeResult::RestoreConfirm { pending, run_dir });
        }
        self.resume_run(input, run_dir).await
    }

    pub(super) async fn run_pipeline(
        &self,
        input: &EvolutionInput,
        path_str: &str,
        run_dir: Option<PathBuf>,
        do_analyze: bool,
        analyze_from: usize,
    ) -> Result<WritingStyleExtractResult, EvolutionError> {
        let path = PathBuf::from(path_str);
        check_cancel(input.cancel.as_ref())?;

        let text = if let Some(ref excerpt) = input.text_excerpt {
            excerpt.clone()
        } else {
            read_novel_file(&path)?
        };

        let opts = ChunkOptions {
            chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
            overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
            prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
        };
        let (chapters, chunks) =
            chunk_text_with_chapter_limit(&text, &opts, input.max_chapters);
        if chunks.is_empty() {
            return Err(EvolutionError::Message("小说文本为空".into()));
        }
        let chunk_range = input.chunk_range(chunks.len());
        let analyze_count = chunk_range.len().max(1);

        emit_progress(
            &input.progress,
            ExtractProgress::Chunked {
                chapters: if chapters.is_empty() {
                    1
                } else {
                    chapters.len()
                },
                chunks: chunks.len(),
                extract_unit: None,
            },
        );
        if let Some(slice) = input.max_chunks {
            if chunk_range.len() < chunks.len() {
                emit_progress(
                    &input.progress,
                    ExtractProgress::Stage {
                        label: format!(
                            "提取 · 全量 {} 段，限 {} 分析",
                            chunks.len(),
                            slice.display("段")
                        ),
                    },
                );
            }
        }

        if let Some(ref dir) = run_dir {
            if !dir.join("chunks_meta.json").is_file() {
                let meta = json!({
                    "source": path_str,
                    "kind": self.kind.as_str(),
                    "chunk_tokens": opts.chunk_tokens,
                    "chunk_count": chunks.len(),
                    "analyze_range": { "start": chunk_range.start, "end": chunk_range.end },
                    "max_chunks": input.max_chunks,
                    "max_chapters": input.max_chapters,
                });
                write_json(dir.join("chunks_meta.json"), &meta)?;
            }
            let mut cp = ExtractCheckpoint::new(ExtractStage::Analyzing, path_str)
                .with_kind(self.kind.as_str());
            cp.next_chunk_index = analyze_from.max(chunk_range.start).min(chunks.len());
            write_checkpoint(dir, &cp)?;
        }

        let mut partials: Vec<Value> = Vec::with_capacity(analyze_count.min(chunks.len()));
        if do_analyze {
            for chunk in &chunks {
                let idx = chunk.index as usize;
                if idx < chunk_range.start {
                    continue;
                }
                if idx >= chunk_range.end {
                    break;
                }
                let disk = run_dir.as_ref().map(|d| {
                    d.join("partial")
                        .join(format!("{}_{:03}.json", self.partial_prefix(), chunk.index))
                });
                if idx < analyze_from {
                    if let Some(ref p) = disk {
                        if let Ok(t) = std::fs::read_to_string(p) {
                            if let Ok(v) = serde_json::from_str(&t) {
                                partials.push(v);
                                continue;
                            }
                        }
                    }
                }
                check_cancel(input.cancel.as_ref())?;
                emit_progress(
                    &input.progress,
                    ExtractProgress::Analyzing {
                        index: idx + 1,
                        total: chunks.len(),
                    },
                );
                let raw = self
                    .analyze_chunk(
                        chunk,
                        chunks.len(),
                        input.chunk_llm(),
                        &input.progress,
                        input.cancel.as_ref(),
                    )
                    .await?;
                let parsed = parse_json_value(&raw).unwrap_or_else(|| {
                    json!({
                        "chunk_index": chunk.index,
                        "one_liner": "解析失败",
                        "raw": raw.chars().take(500).collect::<String>(),
                    })
                });
                if let Some(ref dir) = run_dir {
                    write_json(
                        dir.join("partial").join(format!(
                            "{}_{:03}.json",
                            self.partial_prefix(),
                            chunk.index
                        )),
                        &parsed,
                    )?;
                    let mut cp = ExtractCheckpoint::new(ExtractStage::Analyzing, path_str)
                        .with_kind(self.kind.as_str());
                    cp.next_chunk_index = idx + 1;
                    write_checkpoint(dir, &cp)?;
                }
                partials.push(parsed);
            }
        } else {
            for chunk in &chunks {
                let idx = chunk.index as usize;
                if idx < chunk_range.start {
                    continue;
                }
                if idx >= chunk_range.end {
                    break;
                }
                if let Some(ref dir) = run_dir {
                    let p = dir.join("partial").join(format!(
                        "{}_{:03}.json",
                        self.partial_prefix(),
                        chunk.index
                    ));
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        if let Ok(v) = serde_json::from_str(&t) {
                            partials.push(v);
                            continue;
                        }
                    }
                }
                partials.push(json!({"chunk_index": chunk.index, "one_liner": "缺失"}));
            }
        }

        check_cancel(input.cancel.as_ref())?;
        let profile_path = run_dir.as_ref().map(|d| d.join(self.profile_filename()));
        let mut profile = if !do_analyze
            && profile_path
                .as_ref()
                .map(|p| p.is_file())
                .unwrap_or(false)
        {
            let t = std::fs::read_to_string(profile_path.as_ref().unwrap())
                .map_err(|e| EvolutionError::Message(e.to_string()))?;
            parse_json_value(&t).unwrap_or_else(|| fallback_profile(self.kind, &partials))
        } else {
            emit_progress(&input.progress, ExtractProgress::Merging);
            let merge_raw = self
                .llm_json(
                    input.llm_for_merge(),
                    &self.build_merge_prompt(&partials)?,
                    &input.progress,
                    input.cancel.as_ref(),
                    &format!("提取 · 汇总{}档案", self.kind.label()),
                )
                .await?;
            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(dir.join("merge_raw.json"), &merge_raw);
            }
            parse_json_value(&merge_raw).unwrap_or_else(|| fallback_profile(self.kind, &partials))
        };

        enrich_missing_keys(self.kind, &mut profile);

        if let Some(ref dir) = run_dir {
            write_json(dir.join(self.profile_filename()), &profile)?;
            write_checkpoint(
                dir,
                &ExtractCheckpoint::new(ExtractStage::Merged, path_str)
                    .with_kind(self.kind.as_str()),
            )?;
        }

        let (sample_title, sample_text) = if let Some(ref dir) = run_dir {
            if dir.join("sample_chapter.json").is_file() {
                load_sample_chapter(dir)?
            } else {
                let s = pick_sample(self.kind, &chapters, &text, path_str);
                write_sample_chapter(dir, &s.0, &s.1)?;
                s
            }
        } else {
            pick_sample(self.kind, &chapters, &text, path_str)
        };

        let audit = self
            .run_outline_audit(input, &mut profile, &sample_title, &sample_text, run_dir.as_deref(), 0)
            .await?;

        let source_key = normalize_extract_source(input.project_root.as_deref(), path_str);
        let craft = profile_to_craft_row(self.kind, &profile, &source_key);
        let pending = PendingCraftUpdate::new(self.kind, craft, source_key.clone());
        if let Some(ref dir) = run_dir {
            write_json(
                dir.join("pending_crafts.json"),
                &serde_json::to_value(&pending).unwrap_or(json!({})),
            )?;
            write_json(dir.join("audit").join("report.json"), &json!(&audit))?;
            let ui = ExtractUiPending {
                profile: profile.clone(),
                audit: audit.clone(),
                pending: pending.clone(),
                round: 0,
                sample_title: sample_title.clone(),
                sample_text: sample_text.clone(),
            };
            write_ui_pending(dir, &ui)?;
            write_checkpoint(
                dir,
                &ExtractCheckpoint::new(ExtractStage::Audit, &pending.source_path)
                    .with_kind(self.kind.as_str()),
            )?;
        }

        Ok(WritingStyleExtractResult {
            pending,
            profile,
            audit,
            run_dir,
            sample_chapter_title: sample_title,
            sample_chapter_text: sample_text,
        })
    }

    pub async fn revise_and_reaudit(
        &self,
        input: &EvolutionInput,
        profile: Value,
        audit: &StyleAuditReport,
        sample_title: &str,
        sample_text: &str,
        run_dir: Option<&Path>,
        round: u32,
    ) -> Result<(Value, StyleAuditReport, PendingCraftUpdate), EvolutionError> {
        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::Revising);

        let revise_prompt = self.build_revise_prompt(&profile, audit)?;
        let revise_raw = self
            .llm_json(
                input.llm_for_revise(),
                &revise_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 按评分修订档案",
            )
            .await?;
        let mut new_profile = parse_json_value(&revise_raw).unwrap_or(profile);
        enrich_missing_keys(self.kind, &mut new_profile);
        if let Some(dir) = run_dir {
            write_json(
                dir.join("audit")
                    .join(format!("profile_r{round}.json")),
                &new_profile,
            )?;
        }

        let new_audit = self
            .run_outline_audit(
                input,
                &mut new_profile,
                sample_title,
                sample_text,
                run_dir,
                round,
            )
            .await?;
        let source_key = normalize_extract_source(
            input.project_root.as_deref(),
            input.path.as_deref().unwrap_or(""),
        );
        let pending = PendingCraftUpdate::new(
            self.kind,
            profile_to_craft_row(self.kind, &new_profile, &source_key),
            source_key,
        );
        if let Some(dir) = run_dir {
            write_json(
                dir.join("audit").join(format!("report_r{round}.json")),
                &json!(&new_audit),
            )?;
            write_json(
                dir.join("pending_crafts.json"),
                &serde_json::to_value(&pending).unwrap_or(json!({})),
            )?;
            write_json(dir.join(self.profile_filename()), &new_profile)?;
            let ui = ExtractUiPending {
                profile: new_profile.clone(),
                audit: new_audit.clone(),
                pending: pending.clone(),
                round,
                sample_title: sample_title.to_string(),
                sample_text: sample_text.to_string(),
            };
            write_ui_pending(dir, &ui)?;
            let mut cp = ExtractCheckpoint::new(ExtractStage::Audit, &pending.source_path)
                .with_kind(self.kind.as_str());
            cp.round = round;
            write_checkpoint(dir, &cp)?;
        }
        Ok((new_profile, new_audit, pending))
    }

    pub(super) async fn run_outline_audit(
        &self,
        input: &EvolutionInput,
        profile: &mut Value,
        sample_title: &str,
        sample_text: &str,
        run_dir: Option<&Path>,
        round: u32,
    ) -> Result<StyleAuditReport, EvolutionError> {
        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::AuditingGenerate);

        let sample_prompt = self.build_sample_generate_prompt(profile, sample_text)?;
        let card_raw = self
            .llm_json(
                input.llm_for_audit(),
                &sample_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 生成匿名结构卡",
            )
            .await?;
        let card = parse_json_value(&card_raw).unwrap_or_else(|| {
            json!({
                "title": sample_title,
                "summary": "抽样卡解析失败",
            })
        });
        if let Some(dir) = run_dir {
            let _ = std::fs::create_dir_all(dir.join("audit"));
            write_json(
                dir.join("audit").join(format!("sample_card_r{round}.json")),
                &card,
            )?;
        }

        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::AuditingScore);

        let score_prompt = self.build_score_prompt(profile, &card)?;
        let score_raw = self
            .llm_json(
                input.llm_for_audit(),
                &score_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 结构评分",
            )
            .await?;
        let mut score_val = parse_json_value(&score_raw).unwrap_or_else(|| {
            json!({
                "overall": 5,
                "suggest_pass": false,
                "scores": {},
                "hard_fails": ["评分解析失败"],
                "strengths": [],
                "fix_actions": ["补齐 Profile 必填键"],
                "comment": "解析失败"
            })
        });

        let missing = missing_required_keys(self.kind, profile);
        if !missing.is_empty() {
            let fails = score_val
                .get_mut("hard_fails")
                .and_then(|v| v.as_array_mut());
            if let Some(arr) = fails {
                arr.push(json!(format!("缺必填键：{}", missing.join("、"))));
            }
            let fixes = score_val
                .get_mut("fix_actions")
                .and_then(|v| v.as_array_mut());
            if let Some(arr) = fixes {
                arr.push(json!(format!("补齐：{}", missing.join("、"))));
            }
            if let Some(obj) = score_val.as_object_mut() {
                obj.insert("suggest_pass".into(), json!(false));
            }
        }

        let source_path = input.path.as_deref().unwrap_or("");
        // 人物/爽点：只严排 Profile 原文；抽样卡专名不参与程序化污染否决。
        let card_for_pollution = if self.kind.is_pure_technique_profile() {
            json!({})
        } else {
            card.clone()
        };
        let pollution = outline_pollution_hits(
            profile,
            &card_for_pollution,
            sample_title,
            sample_text,
            source_path,
        );
        if !pollution.is_empty() {
            let fails = score_val
                .get_mut("hard_fails")
                .and_then(|v| v.as_array_mut());
            if let Some(arr) = fails {
                for hit in &pollution {
                    arr.push(json!(format!("专名污染：{hit}")));
                }
            }
            let fixes = score_val
                .get_mut("fix_actions")
                .and_then(|v| v.as_array_mut());
            if let Some(arr) = fixes {
                arr.push(json!(format!(
                    "清洗专名/剧情梗为甲乙某处：{}",
                    pollution.join("、")
                )));
            }
            if let Some(obj) = score_val.as_object_mut() {
                obj.insert("suggest_pass".into(), json!(false));
            }
        }

        if self.kind.is_pure_technique_profile() {
            strip_sample_origin_audit_items(&mut score_val);
            // 若硬伤仅来自抽样卡/原作信息且已滤尽，且 Profile 无污染/缺键，则允许通过。
            let remains = json_string_list(score_val.get("hard_fails"));
            if remains.is_empty() && pollution.is_empty() && missing.is_empty() {
                if let Some(obj) = score_val.as_object_mut() {
                    obj.insert("suggest_pass".into(), json!(true));
                    obj.insert("pass".into(), json!(true));
                }
            }
        }

        if let Some(dir) = run_dir {
            write_json(
                dir.join("audit").join(format!("score_r{round}.json")),
                &score_val,
            )?;
        }

        let (generated_preview, outline_summary) = if self.kind.is_pure_technique_profile() {
            (String::new(), String::new())
        } else {
            (
                format_sample_card_preview(&card),
                card.get("sample_summary")
                    .or_else(|| card.get("summary"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            )
        };

        let mut hard_fails = json_string_list(score_val.get("hard_fails"));
        let mut fix_actions = {
            let mut fixes = json_string_list(score_val.get("fix_actions"));
            if fixes.is_empty() {
                fixes = json_string_list(score_val.get("revise_hints"));
            }
            fixes
        };
        if self.kind.is_pure_technique_profile() {
            hard_fails.retain(|s| !is_sample_origin_audit_item(s));
            fix_actions.retain(|s| !is_sample_origin_audit_item(s));
        }

        Ok(StyleAuditReport {
            chapter_title: sample_title.to_string(),
            overall: score_val
                .get("overall")
                .or_else(|| score_val.get("score_total"))
                .and_then(|v| v.as_f64().or_else(|| v.as_u64().map(|u| u as f64)))
                .unwrap_or(5.0),
            suggest_pass: score_val
                .get("suggest_pass")
                .or_else(|| score_val.get("pass"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                && missing.is_empty()
                && pollution.is_empty(),
            scores: normalize_audit_scores(&score_val),
            hard_fails,
            strengths: json_string_list(score_val.get("strengths")),
            fix_actions,
            comment: score_val
                .get("comment")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            generated_preview,
            outline_summary,
        })
    }

    pub(super) async fn analyze_chunk(
        &self,
        chunk: &TextChunk,
        total: usize,
        llm: crate::StageLlm,
        progress: &Option<tokio::sync::mpsc::UnboundedSender<ExtractProgress>>,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<String, EvolutionError> {
        let prompt = self.build_chunk_prompt(chunk, total)?;
        self.llm_json(
            llm,
            &prompt,
            progress,
            cancel,
            &format!("提取 · 分析结构 {}/{}", chunk.index + 1, total),
        )
        .await
    }

    pub(super) fn tpl_name(&self, stage: &str) -> String {
        format!("{}_{}.jinja", self.tpl_prefix(), stage)
    }

    pub(super) fn build_chunk_prompt(&self, chunk: &TextChunk, total: usize) -> Result<String, EvolutionError> {
        let name = self.tpl_name("chunk");
        let ctx = json!({
            "chunk_index": chunk.index,
            "chunk_total": total,
            "approx_tokens": chunk.approx_tokens,
            "chunk_text": &chunk.text,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render(&name, &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "提取{}结构参数（去专名）。段 {}/{}：\n{}",
            self.kind.label(),
            chunk.index + 1,
            total,
            chunk.text
        ))
    }

    pub(super) fn build_merge_prompt(&self, partials: &[Value]) -> Result<String, EvolutionError> {
        let name = self.tpl_name("merge");
        let partials_json = serde_json::to_string_pretty(partials).unwrap_or_else(|_| "[]".into());
        let ctx = json!({ "partials_json": partials_json });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render(&name, &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "合并为完整{} Profile JSON（含 prompt_block）：\n{partials_json}",
            self.kind.label()
        ))
    }

    pub(super) fn build_sample_generate_prompt(
        &self,
        profile: &Value,
        sample_text: &str,
    ) -> Result<String, EvolutionError> {
        let name = self.tpl_name("sample_generate");
        let profile_json = serde_json::to_string_pretty(profile).unwrap_or_else(|_| "{}".into());
        // 总纲二十章窗 / 卷章十章窗 / 细纲三章窗。
        let sample_cap = match self.kind {
            CraftExtractKind::OutlineMaster => 60_000,
            CraftExtractKind::OutlineVolumeChapter => 36_000,
            CraftExtractKind::OutlineBeats => 24_000,
            _ => 12_000,
        };
        let ctx = json!({
            "profile_json": profile_json,
            "sample_text": truncate_chars(sample_text, sample_cap),
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render(&name, &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "按 Profile 生成匿名抽样卡 JSON。\n档案：{profile_json}\n样本：{}",
            truncate_chars(sample_text, sample_cap)
        ))
    }

    pub(super) fn build_score_prompt(
        &self,
        profile: &Value,
        card: &Value,
    ) -> Result<String, EvolutionError> {
        let name = self.tpl_name("audit_score");
        let profile_json = serde_json::to_string_pretty(profile).unwrap_or_else(|_| "{}".into());
        let sample_card_json = serde_json::to_string_pretty(card).unwrap_or_else(|_| "{}".into());
        let ctx = json!({
            "profile_json": profile_json,
            "sample_card_json": sample_card_json,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render(&name, &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "审计{} Profile（suggest_pass/hard_fails/scores JSON）。\n档案：{profile_json}\n抽样卡：{sample_card_json}",
            self.kind.label()
        ))
    }

    pub(super) fn build_revise_prompt(
        &self,
        profile: &Value,
        audit: &StyleAuditReport,
    ) -> Result<String, EvolutionError> {
        let name = self.tpl_name("revise");
        let profile_json = serde_json::to_string_pretty(profile).unwrap_or_else(|_| "{}".into());
        let audit_json = serde_json::to_string_pretty(audit).unwrap_or_else(|_| "{}".into());
        let ctx = json!({
            "profile_json": profile_json,
            "audit_json": audit_json,
        });
        if let Some(ref eng) = self.templates {
            if let Ok(s) = eng.render(&name, &ctx) {
                return Ok(s);
            }
        }
        Ok(format!(
            "修订{} Profile，补齐缺项。\n档案：{profile_json}\n审计：{audit_json}",
            self.kind.label()
        ))
    }

    pub(super) async fn llm_json(
        &self,
        llm: crate::StageLlm,
        user: &str,
        progress: &Option<tokio::sync::mpsc::UnboundedSender<ExtractProgress>>,
        cancel: Option<&Arc<AtomicBool>>,
        stage: &str,
    ) -> Result<String, EvolutionError> {
        stream_collect(
            self.provider.as_ref(),
            llm,
            "你只输出合法 JSON 对象，不要解释，不要代码围栏。",
            user,
            progress,
            cancel,
            stage,
        )
        .await
    }
}
