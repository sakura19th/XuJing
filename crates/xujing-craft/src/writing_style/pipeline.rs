//! pipeline
use super::*;


#[async_trait]
impl EvolutionStrategy for WritingStyleExtractor {
    fn name(&self) -> &str {
        "extractor_writing_style"
    }

    async fn run(&self, input: EvolutionInput) -> Result<PendingCraftUpdate, EvolutionError> {
        Ok(self.run_full(input).await?.pending)
    }
}

impl WritingStyleExtractor {
    /// 分段 → 汇总 StyleProfile → 抽章审计 → 候选技法。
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
            .map(|root| prepare_run_dir(Path::new(root), &path_str))
            .transpose()?;
        self.run_pipeline(&input, &path_str, run_dir, true, 0)
            .await
    }

    /// 从已有 run 目录续跑或恢复确认态。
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
            || !run_dir.join("style_profile.json").is_file();
        let analyze_from = if need_analyze && stage == ExtractStage::Analyzing {
            cp.next_chunk_index
        } else if need_analyze {
            0
        } else {
            usize::MAX
        };
        let result = self
            .run_pipeline(
                &input,
                &path_str,
                Some(run_dir),
                need_analyze,
                analyze_from,
            )
            .await?;
        Ok(ExtractResumeResult::Ran(result))
    }

    /// 退回阶段后重跑 / 恢复。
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
            let pending = load_pending_crafts(&run_dir).or_else(|_| {
                load_ui_pending(&run_dir).map(|ui| ui.pending)
            })?;
            write_checkpoint(
                &run_dir,
                &ExtractCheckpoint::new(ExtractStage::Confirm, &pending.source_path),
            )?;
            return Ok(ExtractResumeResult::RestoreConfirm { pending, run_dir });
        }
        self.resume_run(input, run_dir).await
    }

    /// `analyze_from`: 从该 chunk 下标开始跑 LLM（之前的从磁盘加载）；`usize::MAX` 表示跳过分析（要求已有 profile 或 partials）。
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
                    "chunk_tokens": opts.chunk_tokens,
                    "overlap_tokens": opts.overlap_tokens,
                    "prefer_chapter_boundary": opts.prefer_chapter_boundary,
                    "chapter_count": if chapters.is_empty() { 1 } else { chapters.len() },
                    "chunk_count": chunks.len(),
                    "analyze_range": { "start": chunk_range.start, "end": chunk_range.end },
                    "max_chunks": input.max_chunks,
                    "max_chapters": input.max_chapters,
                    "chunk_tokens_list": chunks.iter().map(|c| c.approx_tokens).collect::<Vec<_>>(),
                });
                write_json(dir.join("chunks_meta.json"), &meta)?;
                for c in &chunks {
                    write_json(
                        dir.join("chunks").join(format!("chunk_{:03}.json", c.index)),
                        &json!({
                            "index": c.index,
                            "start_char": c.start_char,
                            "end_char": c.end_char,
                            "approx_tokens": c.approx_tokens,
                            "text_preview": c.text.chars().take(200).collect::<String>(),
                        }),
                    )?;
                }
            }
            let mut cp = ExtractCheckpoint::new(ExtractStage::Analyzing, path_str);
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
                        .join(format!("writing_style_{:03}.json", chunk.index))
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
                        input.project_root.as_deref(),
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
                        dir.join("partial")
                            .join(format!("writing_style_{:03}.json", chunk.index)),
                        &parsed,
                    )?;
                    let mut cp = ExtractCheckpoint::new(ExtractStage::Analyzing, path_str);
                    cp.next_chunk_index = idx + 1;
                    write_checkpoint(dir, &cp)?;
                }
                partials.push(parsed);
            }
        } else {
            // 跳过分析：从磁盘装 partial（merge 备用）或直接用已有 profile
            for chunk in &chunks {
                let idx = chunk.index as usize;
                if idx < chunk_range.start {
                    continue;
                }
                if idx >= chunk_range.end {
                    break;
                }
                if let Some(ref dir) = run_dir {
                    let p = dir
                        .join("partial")
                        .join(format!("writing_style_{:03}.json", chunk.index));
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
        let profile_path = run_dir.as_ref().map(|d| d.join("style_profile.json"));
        let mut profile = if !do_analyze
            && profile_path
                .as_ref()
                .map(|p| p.is_file())
                .unwrap_or(false)
        {
            let t = std::fs::read_to_string(profile_path.as_ref().unwrap())
                .map_err(|e| EvolutionError::Message(e.to_string()))?;
            parse_style_profile(&t).unwrap_or_else(|| fallback_style_profile(&partials))
        } else {
            emit_progress(&input.progress, ExtractProgress::Merging);
            let merge_raw = self
                .llm_json(
                    input.llm_for_merge(),
                    &build_merge_prompt(
                        self.templates.as_ref(),
                        &input.craft_types,
                        &partials,
                        input.project_root.as_deref(),
                    )?,
                    &input.progress,
                    input.cancel.as_ref(),
                    "提取 · 汇总 StyleProfile",
                )
                .await?;
            if let Some(ref dir) = run_dir {
                let _ = std::fs::write(dir.join("merge_raw.json"), &merge_raw);
            }
            parse_style_profile(&merge_raw).unwrap_or_else(|| fallback_style_profile(&partials))
        };
        apply_resolved_style_path(&mut profile, &partials);

        if let Some(ref dir) = run_dir {
            write_json(dir.join("style_profile.json"), &profile)?;
            write_checkpoint(
                dir,
                &ExtractCheckpoint::new(ExtractStage::Merged, path_str),
            )?;
        }

        let (sample_title, sample_text) = if let Some(ref dir) = run_dir {
            if dir.join("sample_chapter.json").is_file() {
                load_sample_chapter(dir)?
            } else {
                let s = pick_sample_chapter(&chapters, path_str);
                write_sample_chapter(dir, &s.0, &s.1)?;
                s
            }
        } else {
            pick_sample_chapter(&chapters, path_str)
        };

        let audit = self
            .run_style_audit(
                input,
                &mut profile,
                &sample_title,
                &sample_text,
                run_dir.as_deref(),
                0,
            )
            .await?;

        let source_key = normalize_extract_source(input.project_root.as_deref(), path_str);
        let craft = profile_to_writing_style_row(&profile, &source_key);
        let pending = PendingCraftUpdate::writing_style(craft, source_key.clone());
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
                    .with_kind(CraftExtractKind::WritingStyle.as_str()),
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

    /// 按评分修订档案并重跑「细纲→仿写→评分」（不重新分段）。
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

        let revise_prompt = build_revise_prompt(
            self.templates.as_ref(),
            &profile,
            audit,
            input.project_root.as_deref(),
        )?;
        let revise_raw = self
            .llm_json(
                input.llm_for_revise(),
                &revise_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 按评分修订档案",
            )
            .await?;
        let mut new_profile = parse_style_profile(&revise_raw).unwrap_or(profile);
        if let Some(dir) = run_dir {
            write_json(
                dir.join("audit")
                    .join(format!("style_profile_r{round}.json")),
                &new_profile,
            )?;
        }

        let new_audit = self
            .run_style_audit(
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
        let pending = PendingCraftUpdate::writing_style(
            profile_to_writing_style_row(&new_profile, &source_key),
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
            write_json(dir.join("style_profile.json"), &new_profile)?;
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
                .with_kind(CraftExtractKind::WritingStyle.as_str());
            cp.round = round;
            write_checkpoint(dir, &cp)?;
        }
        Ok((new_profile, new_audit, pending))
    }

    pub(super) async fn run_style_audit(
        &self,
        input: &EvolutionInput,
        profile: &mut Value,
        sample_title: &str,
        sample_text: &str,
        run_dir: Option<&Path>,
        round: u32,
    ) -> Result<StyleAuditReport, EvolutionError> {
        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::AuditingOutline);

        let outline_prompt =
            build_outline_prompt(self.templates.as_ref(), sample_title, sample_text)?;
        let outline_raw = self
            .llm_json(
                input.llm_for_audit(),
                &outline_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 抽取细纲",
            )
            .await?;
        let outline = parse_json_value(&outline_raw).unwrap_or_else(|| {
            json!({
                "title": sample_title,
                "summary": "细纲解析失败",
                "beats": [],
                "emotion_arc": [],
                "hook": "",
                "approx_chars": sample_text.chars().count()
            })
        });
        if let Some(dir) = run_dir {
            let _ = std::fs::create_dir_all(dir.join("audit"));
            write_json(
                dir.join("audit").join(format!("outline_r{round}.json")),
                &outline,
            )?;
        }

        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::AuditingGenerate);

        let gen_prompt = build_generate_prompt(
            self.templates.as_ref(),
            &outline,
            profile,
            input.project_root.as_deref(),
        )?;
        let generated = self
            .llm_text(
                input.llm_for_audit(),
                &gen_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 按文风仿写",
            )
            .await
            .unwrap_or_else(|_| "（仿写失败）".into());
        if let Some(dir) = run_dir {
            let _ = std::fs::write(
                dir.join("audit").join(format!("generated_r{round}.txt")),
                &generated,
            );
        }

        check_cancel(input.cancel.as_ref())?;
        emit_progress(&input.progress, ExtractProgress::AuditingScore);

        // 原文章过长则截断送审，避免爆窗
        let original_for_score = truncate_chars(sample_text, 12_000);
        let generated_for_score = truncate_chars(&generated, 12_000);
        let score_prompt = build_score_prompt(
            self.templates.as_ref(),
            profile,
            &original_for_score,
            &generated_for_score,
            input.project_root.as_deref(),
        )?;
        let score_raw = self
            .llm_json(
                input.llm_for_audit(),
                &score_prompt,
                &input.progress,
                input.cancel.as_ref(),
                "审计 · 文风评分",
            )
            .await?;
        let score_val = parse_json_value(&score_raw).unwrap_or_else(|| {
            json!({
                "overall": 5,
                "suggest_pass": false,
                "scores": {},
                "hard_fails": ["评分解析失败"],
                "strengths": [],
                "fix_actions": ["补充文风量化与 do/dont"],
                "comment": "stub/解析失败"
            })
        });
        if let Some(dir) = run_dir {
            write_json(
                dir.join("audit").join(format!("score_r{round}.json")),
                &score_val,
            )?;
        }

        Ok(StyleAuditReport {
            chapter_title: sample_title.to_string(),
            overall: score_val
                .get("overall")
                .and_then(|v| v.as_f64().or_else(|| v.as_u64().map(|u| u as f64)))
                .unwrap_or(5.0),
            suggest_pass: score_val
                .get("suggest_pass")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            scores: score_val.get("scores").cloned().unwrap_or(json!({})),
            hard_fails: json_string_list(score_val.get("hard_fails")),
            strengths: json_string_list(score_val.get("strengths")),
            fix_actions: json_string_list(score_val.get("fix_actions")),
            comment: score_val
                .get("comment")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            generated_preview: generated.chars().take(400).collect(),
            outline_summary: outline
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }

    pub(super) async fn analyze_chunk(
        &self,
        chunk: &TextChunk,
        total: usize,
        llm: crate::StageLlm,
        project_root: Option<&str>,
        progress: &Option<tokio::sync::mpsc::UnboundedSender<ExtractProgress>>,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<String, EvolutionError> {
        let prompt = build_chunk_prompt(self.templates.as_ref(), chunk, total, project_root, None, None)?;
        self.llm_json(
            llm,
            &prompt,
            progress,
            cancel,
            &format!("提取 · 分析文风 {}/{}", chunk.index + 1, total),
        )
        .await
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

    pub(super) async fn llm_text(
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
            "你只输出章节正文，不要分析，不要代码围栏。",
            user,
            progress,
            cancel,
            stage,
        )
        .await
    }
}
