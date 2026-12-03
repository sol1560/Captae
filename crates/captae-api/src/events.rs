//! `GET /events`：WebSocket，把核心库的事件原样推给页面（等于桌面端的 `captae://event`）。

use crate::{table, Api, Fail};
use axum::body::Bytes;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

pub(crate) async fn serve(State(api): State<Api>, ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> Response {
    // 先看能不能连，再看是不是 WebSocket 握手：不能连的入口不管发来什么都是 403
    if !table::full_access(api.entry()) {
        return Fail::not_allowed("events").into_response();
    }
    match ws {
        Ok(ws) => ws.on_upgrade(move |sock| ws_loop(sock, api)),
        Err(e) => e.into_response(),
    }
}

/// 落下了（页面收得太慢，广播通道里的旧事件被挤掉）：告诉页面重新取一次快照
const RESYNC: &str = r#"{"type":"resync"}"#;

/// 不先发快照（页面自己调 `boot`），连上以后一条条推；每 20 秒发一个 ping，断了的连接早点收掉
async fn ws_loop(mut ws: WebSocket, api: Api) {
    let mut core = api.core().subscribe();
    let mut extra = api.0.extra.subscribe();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    ping.tick().await;
    loop {
        let text = tokio::select! {
            ev = core.recv() => match ev {
                Ok(e) => match crate::guard::shape_event(&api, &e).map(Ok).unwrap_or_else(|| serde_json::to_string(&e)) {
                    Ok(s) => s,
                    Err(_) => continue,
                },
                Err(RecvError::Lagged(_)) => RESYNC.to_string(),
                Err(RecvError::Closed) => break,
            },
            ev = extra.recv() => match ev {
                Ok(v) => v.to_string(),
                Err(RecvError::Lagged(_)) => RESYNC.to_string(),
                Err(RecvError::Closed) => break,
            },
            m = ws.recv() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => continue,
            },
            _ = ping.tick() => {
                if ws.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
                continue;
            }
        };
        if ws.send(Message::Text(text.into())).await.is_err() {
            break;
        }
    }
}
