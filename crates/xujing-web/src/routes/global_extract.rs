//! global_extract
use super::*;

pub(super) async fn api_global_extractor_novels(
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, Response> {
    let cfg = load_config(&state.project_root).unwrap_or_else(|_| AppConfig::default());
    let root = resolve_extractor_root(&state.project_root, &cfg.extractor.dir)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let list = list_extractor_novels(&root).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let novels: Vec<JsonValue> = list
        .iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_string();
            Some(json!({ "name": name, "path": name }))
        })
        .collect();
    Ok(Json(json!({
        "dir": cfg.extractor.dir,
        "novels": novels,
    })))
}

#[derive(Debug, Deserialize)]
pub(super) struct GlobalExtractStartBody {
    file: String,
    #[serde(default)]
    chapters: Option<String>,
    #[serde(default)]
    chunks: Option<String>,
    /// paragraph_effect | chapter_outline | worldview | character_case | shuangdian | volume_outline | writing_style | foreshadowing | plot_loop | all（默认 paragraph_effect）
    #[serde(default)]
    kind: Option<String>,
    /// 人物案例聚焦角色（可选）。
    #[serde(default)]
    character: Option<String>,
    /// `/gc run all --parallel`：域级并行。
    #[serde(default)]
    parallel: Option<bool>,
}

pub(super) fn progress_label(p: &ExtractProgress) -> String {
    match p {
        ExtractProgress::Chunked {
            chapters,
            chunks,
            extract_unit,
        } => match extract_unit {
            Some(xujing_craft::ExtractUnitMode::Chapter) => {
                format!("已按章拆分 {chapters} 章")
            }
            Some(xujing_craft::ExtractUnitMode::TokenChunk) => {
                format!("已按 token 装箱 {chunks} 段")
            }
            None => format!("已切 {chapters} 章 / {chunks} 段"),
        },
        ExtractProgress::Analyzing { index, total } => format!("分析 {index}/{total}"),
        ExtractProgress::Merging => "合并中…".into(),
        ExtractProgress::Stage { label } => label.clone(),
        ExtractProgress::LlmDelta { stage, .. } => format!("{stage} · 生成中…"),
        ExtractProgress::Thinking { stage } | ExtractProgress::ReasoningDelta { stage, .. } => {
            format!("{stage} · 思维中…")
        }
        _ => "进行中…".into(),
    }
}

pub(super) async fn api_global_extract_start(
    State(state): State<AppState>,
    Json(body): Json<GlobalExtractStartBody>,
) -> Result<Json<JsonValue>, Response> {
    let file = body.file.trim().to_string();
    if file.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "请选择参考小说"));
    }
    let chapters_raw = body
        .chapters
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let chunks_raw = body
        .chunks
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if chapters_raw.is_some() && chunks_raw.is_some() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "chapters 与 chunks 互斥：填 chapters=按章；填 chunks=按 token 装箱（同 CLI /gc --chapter / --chunk）",
        ));
    }
    let (extract_unit, max_chapters, max_chunks) = if let Some(s) = chapters_raw {
        if s.eq_ignore_ascii_case("all") || s == "*" {
            (xujing_craft::ExtractUnitMode::Chapter, None, None)
        } else {
            let slice = ExtractSlice::parse(s).ok_or_else(|| {
                err_json(
                    StatusCode::BAD_REQUEST,
                    format!("chapters 无效：`{s}`。支持 N、A-B、A..B、A-、*"),
                )
            })?;
            (xujing_craft::ExtractUnitMode::Chapter, Some(slice), None)
        }
    } else if let Some(s) = chunks_raw {
        if s.eq_ignore_ascii_case("all") || s == "*" {
            (xujing_craft::ExtractUnitMode::TokenChunk, None, None)
        } else {
            let slice = ExtractSlice::parse(s).ok_or_else(|| {
                err_json(
                    StatusCode::BAD_REQUEST,
                    format!("chunks 无效：`{s}`。支持 N、A-B、A..B、A-、*（按 token 装箱）"),
                )
            })?;
            (xujing_craft::ExtractUnitMode::TokenChunk, None, Some(slice))
        }
    } else {
        // 全量默认 chunk；单域默认按章
        let kind_peek = body.kind.as_deref().unwrap_or("").trim().to_lowercase();
        if matches!(kind_peek.as_str(), "all" | "全部" | "全量") {
            (xujing_craft::ExtractUnitMode::TokenChunk, None, None)
        } else {
            (xujing_craft::ExtractUnitMode::Chapter, None, None)
        }
    };

    let cfg = load_config(&state.project_root).unwrap_or_else(|_| AppConfig::default());
    let chunk_tokens = cfg.extractor.clamped_chunk_tokens();
    let prefer_chapter = cfg.extractor.prefer_chapter_boundary;
    let window_tokens = cfg.extractor.clamped_window_tokens();
    let extractor_root = resolve_extractor_root(&state.project_root, &cfg.extractor.dir)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    // Web：只允许 extractor/ 下纯文件名，禁绝对路径与 ../ 穿越。
    let path = xujing_craft::resolve_extractor_file(&extractor_root, &file, false)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let job_id = uuid::Uuid::new_v4().to_string();
    state
        .global_extract
        .try_start(&job_id)
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?;

    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let profile_name = llm.resolve_profile_name("extract_chunk");
    let profile = llm.profile(profile_name).ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            format!("未找到 extract_chunk 路由 profile「{profile_name}」"),
        )
    })?;
    let (_, provider) = build_llm_provider(profile, &llm.http_proxy)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let kind_raw = body
        .kind
        .as_deref()
        .unwrap_or("paragraph_effect")
        .trim()
        .to_lowercase();
    let is_all = matches!(kind_raw.as_str(), "all" | "全部" | "全量");
    let (domain, _kind_label) = if is_all {
        (DOMAIN_PARAGRAPH_EFFECT, "全量")
    } else {
        match kind_raw.as_str() {
            "" | "paragraph_effect" | "pe" | "段效" | "段落效果" => {
                (DOMAIN_PARAGRAPH_EFFECT, "段落效果")
            }
            "chapter_outline" | "co" | "章纲" | "章纲技法" => {
                (DOMAIN_CHAPTER_OUTLINE, "章纲技法")
            }
            "worldview" | "wv" | "世界观" => (DOMAIN_WORLDVIEW, "世界观"),
            "character_case" | "cc" | "人物案例" | "角色案例" => {
                (DOMAIN_CHARACTER_CASE, "人物案例")
            }
            "shuangdian_case" | "sdc" | "sd" | "爽点" | "爽点技法" => {
                (DOMAIN_SHUANGDIAN, "爽点技法")
            }
            "volume_outline" | "vo" | "卷纲" | "卷纲技法" => {
                (DOMAIN_VOLUME_OUTLINE, "卷纲技法")
            }
            "writing_style" | "ws" | "wsg" | "文风" | "文风技法" | "writing_style_case" => {
                (DOMAIN_WRITING_STYLE, "文风技法")
            }
            "foreshadowing" | "fh" | "伏笔" | "伏笔技法" => {
                (DOMAIN_FORESHADOWING, "伏笔技法")
            }
            "plot_loop" | "pl" | "循环" | "剧情循环" | "循环技法" => {
                (DOMAIN_PLOT_LOOP, "剧情循环技法")
            }
            other => {
                return Err(err_json(
                StatusCode::BAD_REQUEST,
                format!("不支持的 extract kind：{other}（paragraph_effect|chapter_outline|worldview|character_case|shuangdian|volume_outline|writing_style|foreshadowing|plot_loop|all）"),
            ));
            }
        }
    };

    let catalog = {
        let conn =
            open_global_crafts_db().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        let repo = GlobalCraftsRepo::new(&conn);
        repo.effects_catalog_summary(domain, GLOBAL_CATALOG_FULL_LIMIT)
            .unwrap_or_else(|_| "（全局技法库为空）".into())
    };

    state.global_extract.insert(GlobalExtractJob {
        id: job_id.clone(),
        status: GlobalExtractStatus::Running,
        file: file.clone(),
        chapters: body.chapters.clone(),
        chunks: body.chunks.clone(),
        progress: "启动中…".into(),
        error: None,
        summary: None,
        pending: None,
    });

    let store = state.global_extract.clone();
    let project_root = state.project_root.clone();
    let project_id = state.project_id.clone();
    let path_str = path.to_string_lossy().into_owned();
    let rid = job_id.clone();
    let stage = StageLlm {
        model: profile.model.clone(),
        temperature: profile.temperature,
        extra_body: profile.extra_body_json(),
    };
    let max_parallel = cfg.extractor.clamped_max_parallel();
    let parallel = body.parallel.unwrap_or(true);
    let focus_override = body.character.clone();
    let catalog_for_single = catalog;

    tokio::spawn(async move {
        let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ExtractProgress>();
        let store_p = store.clone();
        let rid_p = rid.clone();
        let forward = tokio::spawn(async move {
            let mut by_domain: std::collections::BTreeMap<String, String> =
                std::collections::BTreeMap::new();
            while let Some(p) = prog_rx.recv().await {
                let label = progress_label(&p);
                let key = label
                    .split(" · ")
                    .next()
                    .unwrap_or(label.as_str())
                    .trim()
                    .to_string();
                by_domain.insert(key, label.clone());
                let summary = if by_domain.len() > 1 {
                    by_domain.values().cloned().collect::<Vec<_>>().join(" │ ")
                } else {
                    label
                };
                store_p.update(&rid_p, |j| {
                    j.progress = summary;
                });
            }
        });

        if is_all {
            let extractors = GcAllExtractors::from_provider(provider.clone());
            let input = EvolutionInput {
                path: Some(path_str.clone()),
                project_id,
                craft_types: vec![],
                text_excerpt: None,
                model: stage.model.clone(),
                temperature: stage.temperature,
                extra_body: stage.extra_body.clone(),
                merge_llm: Some(stage.clone()),
                audit_llm: None,
                revise_llm: None,
                chunk_tokens: Some(chunk_tokens),
                overlap_tokens: None,
                prefer_chapter_boundary: Some(prefer_chapter),
                extract_unit,
                project_root: Some(project_root.to_string_lossy().into_owned()),
                cancel: Some(Arc::new(AtomicBool::new(false))),
                progress: Some(prog_tx),
                max_chunks,
                max_chapters,
                brief: None,
                existing_global_effects_summary: None,
                focus_character: None,
                unit_indices: None,
                gc_all_prefix_cache: false,
                gc_all_defer_finalize: false,
                window_tokens: Some(window_tokens),
            };
            let opts = GcAllOpts {
                parallel,
                max_parallel,
                focus_override,
            };
            let result = run_global_all(provider, &extractors, input, opts).await;
            let _ = forward.await;
            store.clear_running(&rid);
            match result {
                Ok(full) => {
                    let ok_n = full.domains.iter().filter(|d| d.ok).count();
                    let fail_n = full.domains.len().saturating_sub(ok_n);
                    let effects: usize = full.domains.iter().map(|d| d.effects).sum();
                    let variants: usize = full.domains.iter().map(|d| d.variants).sum();
                    let fail_msg = full
                        .domains
                        .iter()
                        .filter(|d| !d.ok)
                        .map(|d| {
                            format!(
                                "{}：{}",
                                d.kind.label(),
                                d.error.as_deref().unwrap_or("失败")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("；");
                    store.update(&rid, |j| {
                        if full.all_ok() {
                            j.status = GlobalExtractStatus::Committed;
                            j.progress = format!(
                                "全量完成 · 成功 {ok_n}/{} · 效果卡合计 {effects} · variants {variants}",
                                full.domains.len()
                            );
                            j.error = None;
                        } else {
                            j.status = GlobalExtractStatus::Failed;
                            j.progress = format!(
                                "全量部分失败 · 成功 {ok_n}/{} · 失败 {fail_n} · 效果卡合计 {effects} · variants {variants}",
                                full.domains.len()
                            );
                            j.error = Some(if fail_msg.is_empty() {
                                "部分域未完成，可用 /gc resume 续跑失败域".into()
                            } else {
                                fail_msg
                            });
                        }
                        j.summary = Some(GlobalExtractSummary {
                            effects,
                            variants,
                            paragraphs: 0,
                            chapters_analyzed: full
                                .domains
                                .iter()
                                .map(|d| d.units)
                                .max()
                                .unwrap_or(0),
                            source_path: path_str,
                        });
                        j.pending = None;
                    });
                }
                Err(e) => {
                    store.update(&rid, |j| {
                        j.status = GlobalExtractStatus::Failed;
                        j.error = Some(e.to_string());
                        j.progress = format!("失败：{e}");
                    });
                }
            }
            return;
        }

        let pe = ParagraphEffectExtractor::new(provider.clone());
        let co = ChapterOutlineExtractor::new(provider.clone());
        let wv = WorldviewExtractor::new(provider.clone());
        let cc = CharacterCaseExtractor::new(provider.clone());
        let sdc = ShuangdianGcExtractor::new(provider.clone());
        let vo = VolumeOutlineExtractor::new(provider.clone());
        let wsg = WritingStyleGcExtractor::new(provider.clone());
        let fh = ForeshadowingExtractor::new(provider.clone());
        let pl = PlotLoopExtractor::new(provider);
        let input = EvolutionInput {
            path: Some(path_str.clone()),
            project_id,
            craft_types: vec![],
            text_excerpt: None,
            model: stage.model.clone(),
            temperature: stage.temperature,
            extra_body: stage.extra_body.clone(),
            merge_llm: Some(stage.clone()),
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(chunk_tokens),
            overlap_tokens: None,
            prefer_chapter_boundary: Some(prefer_chapter),
            extract_unit,
            project_root: Some(project_root.to_string_lossy().into_owned()),
            cancel: Some(Arc::new(AtomicBool::new(false))),
            progress: Some(prog_tx),
            max_chunks,
            max_chapters,
            brief: None,
            existing_global_effects_summary: Some(catalog_for_single),
            focus_character: focus_override,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(window_tokens),
        };
        let result = match domain {
            DOMAIN_CHAPTER_OUTLINE => co.run_full(input).await,
            DOMAIN_WORLDVIEW => wv.run_full(input).await,
            DOMAIN_CHARACTER_CASE => cc.run_full(input).await,
            DOMAIN_SHUANGDIAN => sdc.run_full(input).await,
            DOMAIN_VOLUME_OUTLINE => vo.run_full(input).await,
            DOMAIN_WRITING_STYLE => wsg.run_full(input).await,
            DOMAIN_FORESHADOWING => fh.run_full(input).await,
            DOMAIN_PLOT_LOOP => pl.run_full(input).await,
            _ => pe.run_full(input).await,
        };

        let _ = forward.await;
        store.clear_running(&rid);

        match result {
            Ok(full) => {
                let v_count: usize = full.pending.effects.iter().map(|e| e.variants.len()).sum();
                let summary = GlobalExtractSummary {
                    effects: full.pending.effects.len(),
                    variants: v_count,
                    paragraphs: full.pending.paragraphs.len(),
                    chapters_analyzed: full.chapters_analyzed,
                    source_path: full.pending.source_path.clone(),
                };
                store.update(&rid, |j| {
                    j.status = GlobalExtractStatus::Committed;
                    let mut progress = format!(
                        "已按章自动写入 · {} 章 · 效果 upsert {} · variants +{}/~{}",
                        full.auto_commit.chapters_committed,
                        full.auto_commit.effects_upserted,
                        full.auto_commit.variants_inserted,
                        full.auto_commit.variants_updated
                    );
                    if has_fallback_degraded(&full.pending.effects) {
                        progress.push_str(" · 警告：存在 LLM 合并失败降级卡（可能含专名），建议人工整理或重跑合并");
                    }
                    j.progress = progress;
                    j.summary = Some(summary);
                    j.pending = None;
                });
            }
            Err(e) => {
                store.update(&rid, |j| {
                    j.status = GlobalExtractStatus::Failed;
                    j.error = Some(e.to_string());
                    j.progress = format!("失败：{e}");
                });
            }
        }
    });

    Ok(Json(json!({ "job_id": job_id })))
}

pub(super) fn job_to_json(job: &GlobalExtractJob) -> JsonValue {
    json!({
        "id": job.id,
        "status": job.status,
        "file": job.file,
        "chapters": job.chapters,
        "chunks": job.chunks,
        "progress": job.progress,
        "error": job.error,
        "summary": job.summary,
    })
}

pub(super) async fn api_global_extract_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let job = state
        .global_extract
        .get(&id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "任务不存在"))?;
    Ok(Json(job_to_json(&job)))
}

pub(super) async fn api_global_extract_confirm(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let mut pending = state.global_extract.take_pending(&id);
    if pending.is_none() {
        pending = extract_state::load_pending(&state.xujing_dir, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    let Some(mut pending) = pending else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "无待确认结果（可能已写入或已丢弃）",
        ));
    };
    let conn =
        open_global_crafts_db().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let stats = repo
        .commit_pending(&pending)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    pending.committed = true;
    extract_state::remove_pending_file(&state.xujing_dir, &id);
    state.global_extract.update(&id, |j| {
        j.status = GlobalExtractStatus::Committed;
        j.progress = format!(
            "已写入：效果 {} · variants +{}/~{}",
            stats.effects_upserted, stats.variants_inserted, stats.variants_updated
        );
        j.pending = None;
    });
    Ok(Json(json!({
        "ok": true,
        "effects_upserted": stats.effects_upserted,
        "variants_inserted": stats.variants_inserted,
        "variants_updated": stats.variants_updated,
    })))
}

pub(super) async fn api_global_extract_discard(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let _ = state.global_extract.take_pending(&id);
    extract_state::remove_pending_file(&state.xujing_dir, &id);
    state.global_extract.update(&id, |j| {
        j.status = GlobalExtractStatus::Discarded;
        j.progress = "已丢弃".into();
        j.pending = None;
    });
    Ok(Json(json!({ "ok": true })))
}
