//! project_crafts
use super::*;

pub(super) async fn api_crafts_export(State(state): State<AppState>) -> Result<Response, Response> {
    let bundle = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.export_project_crafts(&state.project_id)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let body = serde_json::to_string_pretty(&bundle)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let filename = format!("{}-crafts.json", sanitize_filename(&state.project_name));
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(v) = HeaderValue::from_str(&disp) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok((headers, body).into_response())
}

pub(super) async fn api_crafts_import(
    State(state): State<AppState>,
    Json(bundle): Json<CraftsBundle>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    if !bundle.format.is_empty() && bundle.format != "xujing.crafts.v1" {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!(
                "不支持的 format：{}（需要 xujing.crafts.v1）",
                bundle.format
            ),
        ));
    }
    let n = {
        let conn = state.conn.lock().unwrap();
        let repo = ProjectRepo::new(&conn);
        repo.import_crafts_bundle(&state.project_id, &bundle)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    Ok(Json(json!({ "ok": true, "upserted": n })))
}
