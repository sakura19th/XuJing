//! db_edit
use super::*;

#[derive(Debug, Deserialize, Default)]
pub(super) struct PageQuery {
    offset: Option<usize>,
    limit: Option<usize>,
}

pub(super) async fn api_db_table_page(
    State(state): State<AppState>,
    Path(table): Path<String>,
    Query(pq): Query<PageQuery>,
) -> Result<Json<JsonValue>, Response> {
    let offset = pq.offset.unwrap_or(0);
    let limit = pq.limit.unwrap_or(100).clamp(1, 100);
    let (page, id_column) = {
        let conn = state.conn.lock().unwrap();
        let page = query_table_page(&conn, &table, offset, limit)
            .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        let id_column = table_row_key_column(&conn, &table)
            .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        (page, id_column)
    };
    let rows: Vec<JsonValue> = page
        .rows
        .iter()
        .map(|row| {
            let mut obj = Map::new();
            for (i, col) in page.columns.iter().enumerate() {
                obj.insert(
                    col.clone(),
                    JsonValue::String(row.get(i).cloned().unwrap_or_default()),
                );
            }
            JsonValue::Object(obj)
        })
        .collect();
    Ok(Json(json!({
        "table": table,
        "columns": page.columns,
        "rows": rows,
        "total": page.total,
        "offset": offset,
        "limit": limit,
        "editable": is_editable_table(&table),
        "editable_columns": editable_columns(&table).unwrap_or(&[]),
        "id_column": id_column,
    })))
}

pub(super) async fn api_db_row(
    State(state): State<AppState>,
    Path((table, id)): Path<(String, String)>,
) -> Result<Json<JsonValue>, Response> {
    let row = {
        let conn = state.conn.lock().unwrap();
        get_row_as_json(&conn, &table, &id).map_err(|e| err_json(StatusCode::NOT_FOUND, e))?
    };
    Ok(Json(json!({
        "table": table,
        "id": id,
        "row": row,
        "editable": is_editable_table(&table),
        "editable_columns": editable_columns(&table).unwrap_or(&[]),
    })))
}

pub(super) async fn api_db_update(
    State(state): State<AppState>,
    Path((table, id)): Path<(String, String)>,
    Json(body): Json<Map<String, JsonValue>>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    {
        let conn = state.conn.lock().unwrap();
        update_row(&conn, &table, &id, &body).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    }
    let row = {
        let conn = state.conn.lock().unwrap();
        get_row_as_json(&conn, &table, &id).map_err(|e| err_json(StatusCode::NOT_FOUND, e))?
    };
    Ok(Json(json!({"ok": true, "row": row})))
}

pub(super) async fn api_db_insert(
    State(state): State<AppState>,
    Path(table): Path<String>,
    Json(mut body): Json<Map<String, JsonValue>>,
) -> Result<(StatusCode, Json<JsonValue>), Response> {
    require_unlocked(&state)?;
    if !body.contains_key("project_id")
        && editable_columns(&table)
            .map(|c| c.contains(&"project_id"))
            .unwrap_or(false)
    {
        body.insert(
            "project_id".into(),
            JsonValue::String(state.project_id.clone()),
        );
    }
    let id = {
        let conn = state.conn.lock().unwrap();
        insert_row(&conn, &table, &body).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?
    };
    Ok((StatusCode::CREATED, Json(json!({"ok": true, "id": id}))))
}

pub(super) async fn api_db_delete(
    State(state): State<AppState>,
    Path((table, id)): Path<(String, String)>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    {
        let conn = state.conn.lock().unwrap();
        delete_row(&conn, &table, &id).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    }
    Ok(Json(json!({"ok": true})))
}
