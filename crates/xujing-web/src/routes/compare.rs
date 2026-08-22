//! compare
use super::*;

pub(super) fn templates_dir() -> PathBuf {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return from_manifest;
    }
    xujing_assets::templates_dir().unwrap_or(from_manifest)
}

pub(super) fn render_compare_system(optional_user_system: Option<&str>) -> String {
    if let Some(s) = optional_user_system
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return s.to_string();
    }
    TemplateEngine::from_dir(&templates_dir())
        .ok()
        .and_then(|eng| eng.render("model_compare_generate.jinja", &json!({})).ok())
        .unwrap_or_else(|| fallback_generate_system().to_string())
}

pub(super) fn render_compare_audit_system() -> String {
    TemplateEngine::from_dir(&templates_dir())
        .ok()
        .and_then(|eng| {
            eng.render("model_compare_audit_score.jinja", &json!({}))
                .ok()
        })
        .unwrap_or_else(|| fallback_audit_system().to_string())
}

pub(super) async fn api_compare_profiles(
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, Response> {
    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let default_auditor = llm.resolve_profile_name("model_compare_audit").to_string();
    let mut profiles: Vec<JsonValue> = llm
        .profiles
        .iter()
        .map(|(name, p)| {
            json!({
                "name": name,
                "provider": p.provider,
                "model": p.model,
                "has_api_key": !p.api_key.is_empty() || p.provider == "stub",
            })
        })
        .collect();
    profiles.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    let writing_chapter = {
        let conn = state
            .conn
            .lock()
            .map_err(|_| err_json(StatusCode::INTERNAL_SERVER_ERROR, "数据库锁失败"))?;
        let repo = ProjectRepo::new(&conn);
        repo.ensure_writing_state(&state.project_id)
            .ok()
            .map(|st| st.current_chapter_no.max(1) as u32)
            .unwrap_or(1)
    };
    Ok(Json(json!({
        "default": llm.default,
        "default_auditor": default_auditor,
        "profiles": profiles,
        "min_generators": MIN_GENERATORS,
        "max_generators": MAX_GENERATORS,
        "default_chapter_no": writing_chapter,
        "mode_default": "body",
        "modes": xujing_agent::compare_mode_catalog(),
    })))
}

#[derive(Debug, Deserialize)]
pub(super) struct CompareCreateBody {
    /// 自由模式=完整提示词；body/polish=可选补充；其它域 Agent=本轮任务。
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    system: Option<String>,
    generators: Vec<String>,
    auditor: String,
    /// 域 Agent id 或 `free`；默认 `body`。
    #[serde(default)]
    mode: Option<String>,
    /// body/polish 必填（可缺省写指针）；其它域可选。
    #[serde(default)]
    chapter_no: Option<u32>,
    /// 缺省：域 Agent 模式开、自由模式关。
    #[serde(default)]
    enable_tools: Option<bool>,
}

pub(super) async fn api_compare_runs_create(
    State(state): State<AppState>,
    Json(body): Json<CompareCreateBody>,
) -> Result<Json<JsonValue>, Response> {
    let mode = body
        .mode
        .as_deref()
        .unwrap_or("body")
        .trim()
        .to_ascii_lowercase();
    let n = body.generators.len();
    if !(MIN_GENERATORS..=MAX_GENERATORS).contains(&n) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("生成模型数量须在 {MIN_GENERATORS}..={MAX_GENERATORS}"),
        ));
    }
    let auditor_name = body.auditor.trim().to_string();
    if auditor_name.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "须指定审计 profile"));
    }
    let enable_tools = body.enable_tools.unwrap_or(mode != "free");

    let (mut system, prompt, chapter_no_used) = if mode == "free" {
        let prompt = body.prompt.trim().to_string();
        if prompt.is_empty() {
            return Err(err_json(StatusCode::BAD_REQUEST, "自由模式提示词不能为空"));
        }
        (render_compare_system(body.system.as_deref()), prompt, None)
    } else if xujing_agent::is_compare_agent(&mode) {
        let writing_default = {
            let conn = state
                .conn
                .lock()
                .map_err(|_| err_json(StatusCode::INTERNAL_SERVER_ERROR, "数据库锁失败"))?;
            let repo = ProjectRepo::new(&conn);
            repo.ensure_writing_state(&state.project_id)
                .map(|st| st.current_chapter_no.max(1) as u32)
                .unwrap_or(1)
        };
        let chapter_no = if mode == "body" || mode == "polish" {
            Some(
                body.chapter_no
                    .filter(|c| *c >= 1)
                    .unwrap_or(writing_default),
            )
        } else {
            body.chapter_no.filter(|c| *c >= 1)
        };
        let built = xujing_agent::build_agent_compare_prompt(
            state.conn.clone(),
            &state.project_root,
            &state.project_id,
            &mode,
            chapter_no,
            Some(body.prompt.trim()).filter(|s| !s.is_empty()),
            enable_tools,
        )
        .await
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        let system = body
            .system
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or(built.system);
        (system, built.user, built.chapter_no)
    } else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("未知对照模式「{mode}」"),
        ));
    };
    if enable_tools && mode == "free" {
        system = xujing_agent::with_compare_view_tools_guidance(system);
    }

    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let mut generators = Vec::with_capacity(n);
    for name in &body.generators {
        let name = name.trim();
        if name.is_empty() {
            return Err(err_json(StatusCode::BAD_REQUEST, "生成 profile 名不能为空"));
        }
        let profile = llm.profile(name).ok_or_else(|| {
            err_json(
                StatusCode::BAD_REQUEST,
                format!("未知生成 profile「{name}」"),
            )
        })?;
        let (_, provider) = build_llm_provider(profile, &llm.http_proxy)
            .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        generators.push(CompareGenerator {
            profile_name: name.to_string(),
            model: profile.model.clone(),
            temperature: profile.temperature,
            extra_body: profile.extra_body_json(),
            provider,
        });
    }

    let auditor_profile = llm.profile(&auditor_name).ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            format!("未知审计 profile「{auditor_name}」"),
        )
    })?;
    let (_, auditor_provider) = build_llm_provider(auditor_profile, &llm.http_proxy)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let audit_system = render_compare_audit_system();
    let run_id = uuid::Uuid::new_v4().to_string();
    let (tx, _) = tokio::sync::broadcast::channel::<CompareEvent>(256);

    let candidates: Vec<CandidateSnapshot> = generators
        .iter()
        .enumerate()
        .map(|(i, g)| CandidateSnapshot {
            index: i,
            profile: g.profile_name.clone(),
            model: g.model.clone(),
            ..Default::default()
        })
        .collect();

    let snapshot = CompareRunSnapshot {
        id: run_id.clone(),
        status: CompareRunStatus::Running,
        prompt: prompt.clone(),
        system: system.clone(),
        auditor: auditor_name.clone(),
        generators: body.generators.clone(),
        candidates,
        ranking: vec![],
        best_index: None,
        verdict: String::new(),
        auditing: false,
        error: None,
        mode: mode.clone(),
        chapter_no: chapter_no_used,
        enable_tools,
        created_at: compare_persist::now_created_at(),
    };

    state.compare.insert(
        run_id.clone(),
        CompareRunLive {
            snapshot,
            tx: tx.clone(),
        },
    );

    let engine = if enable_tools {
        let agent_for_tools = if mode == "free" {
            "main"
        } else {
            mode.as_str()
        };
        let max_rounds = load_config(&state.project_root)
            .map(|c| c.agent.clamped_max_tool_rounds())
            .unwrap_or(12);
        Some(xujing_agent::compare_view_engine(
            state.conn.clone(),
            state.project_id.clone(),
            agent_for_tools,
            max_rounds,
        ))
    } else {
        None
    };

    let input = CompareInput {
        prompt,
        system,
        audit_system,
        generators,
        auditor: CompareAuditor {
            profile_name: auditor_name,
            model: auditor_profile.model.clone(),
            temperature: auditor_profile.temperature,
            extra_body: auditor_profile.extra_body_json(),
            provider: auditor_provider,
        },
        engine,
    };

    let store = state.compare.clone();
    let rid = run_id.clone();
    let xujing_dir = state.xujing_dir.clone();
    tokio::spawn(async move {
        let tx_for_cb = tx.clone();
        let store_cb = store.clone();
        let rid_cb = rid.clone();
        let result = run_compare(input, move |ev| {
            store_cb.update(&rid_cb, |live| {
                apply_event_to_snapshot(&mut live.snapshot, &ev);
            });
            let _ = tx_for_cb.send(ev);
        })
        .await;

        match result {
            Ok(snaps) => {
                store.update(&rid, |live| {
                    live.snapshot.candidates = snaps;
                    live.snapshot.status = CompareRunStatus::Done;
                });
            }
            Err(e) => {
                store.update(&rid, |live| {
                    live.snapshot.status = CompareRunStatus::Failed;
                    live.snapshot.error = Some(e.to_string());
                });
                let _ = tx.send(CompareEvent::RunDone { ranking: vec![] });
            }
        }

        if let Some(snap) = store.get_snapshot(&rid) {
            if let Err(e) = compare_persist::save_run(&xujing_dir, &snap) {
                tracing::warn!("对照快照落盘失败 run={rid}: {e}");
            }
        }
    });

    Ok(Json(json!({
        "run_id": run_id,
        "mode": mode,
        "chapter_no": chapter_no_used,
    })))
}

pub(super) fn apply_event_to_snapshot(snap: &mut CompareRunSnapshot, ev: &CompareEvent) {
    match ev {
        CompareEvent::CandidateDelta { index, text } => {
            if let Some(c) = snap.candidates.get_mut(*index) {
                c.text.push_str(text);
            }
        }
        CompareEvent::CandidateDone { index, text, error } => {
            if let Some(c) = snap.candidates.get_mut(*index) {
                if !text.is_empty() {
                    c.text = text.clone();
                }
                c.error = error.clone();
                c.done = true;
            }
        }
        CompareEvent::CandidateTool { index, summary } => {
            if let Some(c) = snap.candidates.get_mut(*index) {
                if !summary.is_empty() {
                    c.tool_summaries.push(summary.clone());
                }
            }
        }
        CompareEvent::AuditStarted {} => {
            snap.auditing = true;
        }
        CompareEvent::AuditDone {
            best_index,
            ranking,
            verdict,
            candidates,
            error,
        } => {
            snap.auditing = false;
            snap.best_index = *best_index;
            snap.verdict = verdict.clone();
            if !ranking.is_empty() {
                snap.ranking = ranking.clone();
            }
            if let Some(err) = error {
                for c in &mut snap.candidates {
                    if c.error.is_none() && !c.text.trim().is_empty() {
                        c.audit_error = Some(err.clone());
                    }
                }
            } else {
                for c in candidates {
                    if let Some(slot) = snap.candidates.get_mut(c.index) {
                        slot.score = Some(c.score.clone());
                        slot.audit_error = None;
                    }
                }
            }
        }
        CompareEvent::RunDone { ranking } => {
            snap.ranking = ranking.clone();
            snap.auditing = false;
            if snap.status == CompareRunStatus::Running {
                snap.status = CompareRunStatus::Done;
            }
        }
        CompareEvent::CandidateStarted { .. } => {}
    }
}

pub(super) async fn api_compare_runs_list(
    State(state): State<AppState>,
) -> Result<Json<Vec<CompareRunListItem>>, Response> {
    compare_persist::list_runs(&state.xujing_dir)
        .map(Json)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))
}

pub(super) async fn api_compare_run_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CompareRunSnapshot>, Response> {
    if let Some(snap) = state.compare.get_snapshot(&id) {
        return Ok(Json(snap));
    }
    match compare_persist::load_run(&state.xujing_dir, &id) {
        Ok(Some(snap)) => Ok(Json(snap)),
        Ok(None) => Err(err_json(StatusCode::NOT_FOUND, "对照运行不存在")),
        Err(e) => Err(err_json(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

pub(super) async fn api_compare_run_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, Response> {
    let (snap, mut rx) = state
        .compare
        .subscribe(&id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "对照运行不存在"))?;

    let (sse_tx, sse_rx) = tokio::sync::mpsc::channel::<Event>(64);
    tokio::spawn(async move {
        let bootstrap = Event::default()
            .event("snapshot")
            .data(serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into()));
        if sse_tx.send(bootstrap).await.is_err() {
            return;
        }
        // 若已结束，不再等广播
        if snap.status != CompareRunStatus::Running {
            return;
        }
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let done = matches!(ev, CompareEvent::RunDone { .. });
                    let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
                    if sse_tx
                        .send(Event::default().event("compare").data(data))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if done {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let stream = futures::stream::unfold(sse_rx, |mut rx| async move {
        rx.recv().await.map(|ev| (Ok::<Event, Infallible>(ev), rx))
    });

    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

pub(super) async fn api_compare_run_save(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    let snap = if let Some(s) = state.compare.get_snapshot(&id) {
        s
    } else {
        compare_persist::load_run(&state.xujing_dir, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "对照运行不存在"))?
    };
    if snap.candidates.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "尚无候选结果可保存"));
    }

    let mut parts = Vec::new();
    parts.push(format!(
        "# 模型对照\n提示词：{}\n审计：{}\n",
        snap.prompt, snap.auditor
    ));
    for c in &snap.candidates {
        let score_line = c
            .score
            .as_ref()
            .map(|s| format!("overall={:.1}", s.overall))
            .unwrap_or_else(|| "未评分".into());
        parts.push(format!(
            "## {} ({}) · {}\n\n{}\n",
            c.profile,
            c.model,
            score_line,
            if c.text.is_empty() {
                c.error.as_deref().unwrap_or("（空）")
            } else {
                &c.text
            }
        ));
    }
    let narrative = parts.join("\n---\n\n");

    let conn = state
        .conn
        .lock()
        .map_err(|_| err_json(StatusCode::INTERNAL_SERVER_ERROR, "数据库锁失败"))?;
    let repo = ProjectRepo::new(&conn);
    let out_id = repo
        .insert_output(&state.project_id, None, &narrative)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "ok": true, "output_id": out_id })))
}
