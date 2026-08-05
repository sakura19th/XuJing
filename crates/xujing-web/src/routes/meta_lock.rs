//! meta_lock
use super::*;


pub(super) async fn api_meta(State(state): State<AppState>) -> Json<JsonValue> {
    let lock = read_lock(&state);
    Json(json!({
        "project_name": state.project_name,
        "project_id": state.project_id,
        "db_path": state.db_path.display().to_string(),
        "lock": lock,
    }))
}

pub(super) async fn api_lock(State(state): State<AppState>) -> Json<LockJson> {
    Json(read_lock(&state))
}
