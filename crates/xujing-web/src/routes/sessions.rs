//! sessions
use super::*;

#[derive(Serialize)]
pub(super) struct SessionListItem {
    id: String,
    title: String,
    turn_count: u32,
    updated_at: String,
    updated_at_fmt: String,
    last_user_preview: String,
    current_snapshot_id: Option<String>,
    agent_thread: String,
}

pub(super) async fn api_sessions_list(
    State(state): State<AppState>,
) -> Result<Json<Vec<SessionListItem>>, Response> {
    let store = JsonlSessionStore::new(&state.xujing_dir)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let list = store
        .list()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let items = list
        .into_iter()
        .map(|m| SessionListItem {
            updated_at_fmt: format_session_time(&m.updated_at),
            id: m.id,
            title: m.title,
            turn_count: m.turn_count,
            updated_at: m.updated_at,
            last_user_preview: m.last_user_preview,
            current_snapshot_id: m.current_snapshot_id,
            agent_thread: m.agent_thread,
        })
        .collect();
    Ok(Json(items))
}

pub(super) async fn api_session_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let store = JsonlSessionStore::new(&state.xujing_dir)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (meta, events) = store
        .load(&id)
        .map_err(|e| err_json(StatusCode::NOT_FOUND, e))?;
    Ok(Json(json!({
        "meta": meta,
        "events": events,
    })))
}
