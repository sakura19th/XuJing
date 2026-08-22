//! db_tables
use super::*;

pub(super) async fn api_db_tables(
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, Response> {
    let lock = read_lock(&state);
    let tables = {
        let conn = state.conn.lock().unwrap();
        list_user_tables(&conn).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    };
    let items: Vec<_> = tables
        .into_iter()
        .map(|name| {
            json!({
                "name": name,
                "editable": is_editable_table(&name),
            })
        })
        .collect();
    Ok(Json(json!({
        "tables": items,
        "editable_tables": EDITABLE_TABLES,
        "lock": lock,
    })))
}
