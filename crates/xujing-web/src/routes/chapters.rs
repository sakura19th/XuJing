//! chapters
use super::*;


#[derive(Serialize)]
pub(super) struct ChapterListItem {
    id: String,
    chapter_no: i64,
    title: String,
    display_title: String,
    word_count: i64,
    status: String,
}

pub(super) async fn api_chapters_list(
    State(state): State<AppState>,
) -> Result<Json<Vec<ChapterListItem>>, Response> {
    let rows = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.list_chapters_for_reader(&state.project_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let items = rows
        .into_iter()
        .map(|c| ChapterListItem {
            display_title: display_chapter_heading(c.chapter_no, &c.title),
            id: c.id,
            chapter_no: c.chapter_no,
            title: c.title,
            word_count: c.word_count,
            status: c.status,
        })
        .collect();
    Ok(Json(items))
}

pub(super) async fn api_chapter_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let row = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.get_chapter_by_id(&state.project_id, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "章节不存在"))?
    };
    Ok(Json(json!({
        "id": row.id,
        "project_id": row.project_id,
        "doc_id": row.doc_id,
        "outline_chapter_id": row.outline_chapter_id,
        "chapter_no": row.chapter_no,
        "title": row.title,
        "display_title": display_chapter_heading(row.chapter_no, &row.title),
        "body": row.body,
        "word_count": row.word_count,
        "status": row.status,
        "version": row.version,
    })))
}

pub(super) async fn api_chapter_revisions_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let items = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        let _ = repo
            .get_chapter_by_id(&state.project_id, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "章节不存在"))?;
        repo.list_chapter_revisions(&id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let list: Vec<JsonValue> = items
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "chapter_id": r.chapter_id,
                "rev_no": r.rev_no,
                "title": r.title,
                "word_count": r.word_count,
                "source": r.source,
                "note": r.note,
                "created_at": r.created_at,
                "is_current": r.is_current,
            })
        })
        .collect();
    Ok(Json(json!(list)))
}

pub(super) async fn api_chapter_revision_detail(
    State(state): State<AppState>,
    Path((id, rev_id)): Path<(String, String)>,
) -> Result<Json<JsonValue>, Response> {
    let rev = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        let _ = repo
            .get_chapter_by_id(&state.project_id, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "章节不存在"))?;
        let rev = repo
            .get_chapter_revision(&rev_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "修订不存在"))?;
        if rev.chapter_id != id {
            return Err(err_json(StatusCode::NOT_FOUND, "修订不属于该章"));
        }
        rev
    };
    Ok(Json(json!({
        "id": rev.id,
        "chapter_id": rev.chapter_id,
        "project_id": rev.project_id,
        "rev_no": rev.rev_no,
        "title": rev.title,
        "body": rev.body,
        "word_count": rev.word_count,
        "source": rev.source,
        "note": rev.note,
        "created_at": rev.created_at,
    })))
}

pub(super) async fn api_chapter_revision_restore(
    State(state): State<AppState>,
    Path((id, rev_id)): Path<(String, String)>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    let (chapter, new_rev_id) = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        let _ = repo
            .get_chapter_by_id(&state.project_id, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "章节不存在"))?;
        let rev = repo
            .get_chapter_revision(&rev_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "修订不存在"))?;
        if rev.chapter_id != id {
            return Err(err_json(StatusCode::BAD_REQUEST, "修订不属于该章"));
        }
        repo.restore_chapter_revision(&rev_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    Ok(Json(json!({
        "chapter": {
            "id": chapter.id,
            "project_id": chapter.project_id,
            "doc_id": chapter.doc_id,
            "outline_chapter_id": chapter.outline_chapter_id,
            "chapter_no": chapter.chapter_no,
            "title": chapter.title,
            "display_title": display_chapter_heading(chapter.chapter_no, &chapter.title),
            "body": chapter.body,
            "word_count": chapter.word_count,
            "status": chapter.status,
            "version": chapter.version,
        },
        "new_revision_id": new_rev_id,
    })))
}

pub(super) async fn api_chapters_export_txt(State(state): State<AppState>) -> Result<Response, Response> {
    let txt = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.export_chapters_txt(&state.project_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let filename = format!("{}.txt", sanitize_filename(&state.project_name));
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(v) = HeaderValue::from_str(&disp) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok((headers, txt).into_response())
}

#[derive(Deserialize)]
pub(super) struct ReviseSelectionBody {
    selected_text: String,
    #[serde(default)]
    before: String,
    #[serde(default)]
    after: String,
    instruction: String,
}

pub(super) async fn api_chapter_revise_selection(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ReviseSelectionBody>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, Response> {
    let selected = body.selected_text.trim().to_string();
    let instruction = body.instruction.trim().to_string();
    if selected.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "选中内容不能为空"));
    }
    if instruction.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "修改意见不能为空"));
    }
    if selected.chars().count() < 8 {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "选区过短（至少 8 字），请扩大选区",
        ));
    }

    let (chapter_no, chapter_body) = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        let row = repo
            .get_chapter_by_id(&state.project_id, &id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "章节不存在"))?;
        (row.chapter_no.max(1) as u32, row.body)
    };

    xujing_agent::locate_selection_in_body(
        &chapter_body,
        &selected,
        &body.before,
        &body.after,
    )
    .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let routed_agent = xujing_agent::route_selection_agent(&instruction);
    let built = xujing_agent::build_agent_compare_prompt(
        state.conn.clone(),
        &state.project_root,
        &state.project_id,
        routed_agent,
        Some(chapter_no),
        None,
    )
    .await
    .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let user = render_selection_revise(
        &selected,
        &body.before,
        &body.after,
        &instruction,
        chapter_no,
        routed_agent,
    );

    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let profile = llm
        .resolve_profile(routed_agent)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let (_, provider) = build_llm_provider(profile, &llm.http_proxy)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let mut req = LlmRequest::simple(
        vec![
            ChatMessage::system(built.system),
            ChatMessage::user(user),
        ],
        profile.model.clone(),
        true,
    );
    req.temperature = profile.temperature;
    req.extra_body = profile.extra_body_json();

    let (sse_tx, sse_rx) = tokio::sync::mpsc::channel::<Event>(64);
    let routed = routed_agent.to_string();
    tokio::spawn(async move {
        let meta = json!({ "routed_agent": routed });
        if sse_tx
            .send(
                Event::default()
                    .event("meta")
                    .data(meta.to_string()),
            )
            .await
            .is_err()
        {
            return;
        }

        let mut stream = match provider.stream(&req).await {
            Ok(s) => s,
            Err(e) => {
                let _ = sse_tx
                    .send(
                        Event::default()
                            .event("error")
                            .data(json!({ "error": e.to_string() }).to_string()),
                    )
                    .await;
                return;
            }
        };

        let mut acc = String::new();
        while let Some(ev) = stream.next().await {
            match ev {
                Ok(LlmStreamEvent::ContentDelta { text }) => {
                    if text.is_empty() {
                        continue;
                    }
                    acc.push_str(&text);
                    if sse_tx
                        .send(
                            Event::default()
                                .event("delta")
                                .data(json!({ "text": text }).to_string()),
                        )
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(LlmStreamEvent::Finished { .. }) => break,
                Ok(LlmStreamEvent::ReasoningDelta { .. })
                | Ok(LlmStreamEvent::ToolCallDelta { .. }) => {}
                Err(e) => {
                    let _ = sse_tx
                        .send(
                            Event::default()
                                .event("error")
                                .data(json!({ "error": e.to_string() }).to_string()),
                        )
                        .await;
                    return;
                }
            }
        }

        if acc.trim().is_empty() {
            let _ = sse_tx
                .send(
                    Event::default()
                        .event("error")
                        .data(json!({ "error": "模型返回空正文" }).to_string()),
                )
                .await;
            return;
        }

        let parsed = xujing_agent::parse_selection_revise_output(&acc);
        let done = json!({
            "routed_agent": routed,
            "revised_fragment": parsed.revised_fragment,
            "modify_summary": parsed.modify_summary,
            "craft_block": parsed.craft_block,
            "raw": acc,
        });
        let _ = sse_tx
            .send(Event::default().event("done").data(done.to_string()))
            .await;
    });

    let stream = futures::stream::unfold(sse_rx, |mut rx| async move {
        rx.recv().await.map(|ev| (Ok::<Event, Infallible>(ev), rx))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

pub(super) fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "novel".into()
    } else {
        s
    }
}
