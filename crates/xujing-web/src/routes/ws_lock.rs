//! ws_lock
use super::*;

pub(super) async fn edit_forbidden(State(state): State<AppState>) -> impl IntoResponse {
    let lock = read_lock(&state);
    let msg = if lock.held {
        "CLI 占用中，拒绝写操作"
    } else {
        "请使用 /api/db JSON 接口编辑"
    };
    (StatusCode::FORBIDDEN, Json(json!({"error": msg})))
}

pub(super) async fn ws_lock(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| lock_ws_loop(socket, state))
}

pub(super) async fn lock_ws_loop(socket: WebSocket, state: AppState) {
    let (mut tx, mut rx) = socket.split();
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    let mut last = String::new();
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let j = read_lock(&state);
                let payload = serde_json::to_string(&j).unwrap_or_else(|_| "{}".into());
                if payload != last {
                    last = payload.clone();
                    if tx.send(Message::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
            }
            msg = rx.next() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(p))) => {
                        let _ = tx.send(Message::Pong(p)).await;
                    }
                    _ => {}
                }
            }
        }
    }
}
