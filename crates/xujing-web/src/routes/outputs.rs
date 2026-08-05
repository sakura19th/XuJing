//! outputs
use super::*;


#[derive(Debug, Deserialize, Default)]
pub(super) struct OutputsQuery {
    q: Option<String>,
    scene: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
}

pub(super) fn default_limit() -> usize {
    100
}

#[derive(Serialize)]
pub(super) struct OutputListItem {
    id: String,
    project_id: String,
    scene_id: Option<String>,
    preview: String,
    created_at: String,
}

pub(super) async fn api_outputs_list(
    State(state): State<AppState>,
    Query(query): Query<OutputsQuery>,
) -> Result<Json<Vec<OutputListItem>>, Response> {
    let limit = query.limit.clamp(1, 500);
    let rows = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.list_outputs_filtered(
            &state.project_id,
            limit,
            query.q.as_deref(),
            query.scene.as_deref(),
        )
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let items = rows
        .into_iter()
        .map(|o| {
            let preview: String = o.narrative.chars().take(120).collect();
            OutputListItem {
                id: o.id,
                project_id: o.project_id,
                scene_id: o.scene_id,
                preview,
                created_at: o.created_at,
            }
        })
        .collect();
    Ok(Json(items))
}

pub(super) async fn api_output_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let row = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.get_output(&id)
            .map_err(|e| err_json(StatusCode::NOT_FOUND, e))?
    };
    Ok(Json(json!({
        "id": row.id,
        "project_id": row.project_id,
        "scene_id": row.scene_id,
        "narrative": row.narrative,
        "created_at": row.created_at,
    })))
}
