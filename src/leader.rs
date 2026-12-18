//! Axum-based leader: WebSocket bridge to the plugin plus HTTP /ping and /rpc
//! endpoints used by follower processes.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, State, WebSocketUpgrade};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::bridge::Bridge;
use crate::schema::validate_rpc;
use crate::types::{RpcRequest, RpcResponse};

#[derive(Clone)]
struct AppState {
    bridge: Bridge,
    version: String,
}

pub struct Leader {
    pub bridge: Bridge,
    addr: SocketAddr,
    version: String,
    handle: Option<JoinHandle<()>>,
    cancel: CancellationToken,
}

impl Leader {
    pub fn new(addr: SocketAddr, version: String) -> Self {
        Self {
            bridge: Bridge::new(),
            addr,
            version,
            handle: None,
            cancel: CancellationToken::new(),
        }
    }

    /// Bind the port and serve. Returns immediately after the listener is up.
    pub async fn start(&mut self) -> std::io::Result<()> {
        let listener = TcpListener::bind(self.addr).await?;

        let state = AppState {
            bridge: self.bridge.clone(),
            version: self.version.clone(),
        };
        let app = router(state.bridge.clone(), state.version.clone());

        let cancel = self.cancel.clone();
        let addr = self.addr;
        let handle = tokio::spawn(async move {
            info!(target: "leader", "listening on {addr}");
            let server = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { cancel.cancelled().await });
            if let Err(e) = server.await {
                warn!(target: "leader", "serve error: {e}");
            }
        });
        self.handle = Some(handle);
        Ok(())
    }

    /// Stop the leader and close the bridge.
    pub async fn stop(&mut self) {
        self.cancel.cancel();
        if let Some(h) = self.handle.take() {
            let _ = h.await;
        }
        self.bridge.close().await;
    }
}

#[derive(Serialize)]
struct PingResponse {
    status: &'static str,
    version: String,
}

async fn handle_ping(State(state): State<AppState>) -> impl IntoResponse {
    Json(PingResponse {
        status: "ok",
        version: state.version.clone(),
    })
}

/// Local patch: the Figma plugin iframe has an opaque origin ("null"); native
/// clients send no Origin. Anything else is a web page trying to reach us.
pub fn ws_origin_allowed(headers: &HeaderMap) -> bool {
    match headers.get(header::ORIGIN) {
        None => true,
        Some(v) => matches!(v.to_str(), Ok("") | Ok("null")),
    }
}

/// Largest `/rpc` request body. axum's 2 MiB default would reject a follower's
/// base64-encoded image (a 10 MiB image is about 13.4 MB of JSON) with a 413.
const RPC_BODY_LIMIT: usize = 32 * 1024 * 1024;

/// Local patch: internal RPC is only used by follower processes (no Origin).
pub fn rpc_origin_allowed(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::ORIGIN)
}

pub fn router(state_bridge: Bridge, version: String) -> Router {
    Router::new()
        .route("/ping", get(handle_ping))
        .route(
            "/rpc",
            post(handle_rpc).layer(axum::extract::DefaultBodyLimit::max(RPC_BODY_LIMIT)),
        )
        .route("/ws", get(handle_ws))
        .with_state(AppState {
            bridge: state_bridge,
            version,
        })
}

async fn handle_ws(
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    ConnectInfo(remote): ConnectInfo<SocketAddr>,
    State(state): State<AppState>,
) -> axum::response::Response {
    if !ws_origin_allowed(&headers) {
        warn!(target: "leader", "rejected websocket from origin {:?}", headers.get(header::ORIGIN));
        return StatusCode::FORBIDDEN.into_response();
    }
    // Cap inbound payloads at 100 MB to match the Go server's read-limit bump
    // for large Figma documents.
    let ws = ws
        .max_message_size(100 * 1024 * 1024)
        .max_frame_size(100 * 1024 * 1024);
    ws.on_upgrade(move |socket| async move {
        state.bridge.handle_socket(socket, remote.to_string()).await;
    })
    .into_response()
}

async fn handle_rpc(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RpcRequest>,
) -> axum::response::Response {
    if !rpc_origin_allowed(&headers) {
        warn!(target: "leader", "rejected rpc with Origin header");
        return StatusCode::FORBIDDEN.into_response();
    }
    handle_rpc_inner(state, req).await.into_response()
}

async fn handle_rpc_inner(state: AppState, req: RpcRequest) -> impl IntoResponse {
    info!(
        target: "leader",
        "rpc {} nodeIDs={:?}",
        req.tool, req.node_ids
    );

    if let Some(err) = validate_rpc(&req.tool, &req.node_ids, &req.params) {
        warn!(target: "leader", "rpc {} validation error: {}", req.tool, err);
        return (
            StatusCode::BAD_REQUEST,
            Json(RpcResponse {
                data: None,
                error: err,
            }),
        );
    }

    match state
        .bridge
        .send(&req.tool, req.node_ids.clone(), req.params)
        .await
    {
        Ok(resp) => {
            if !resp.error.is_empty() {
                warn!(target: "leader", "rpc {} plugin error: {}", req.tool, resp.error);
                (
                    StatusCode::OK,
                    Json(RpcResponse {
                        data: None,
                        error: resp.error,
                    }),
                )
            } else {
                (
                    StatusCode::OK,
                    Json(RpcResponse {
                        data: resp.data,
                        error: String::new(),
                    }),
                )
            }
        }
        Err(e) => {
            warn!(target: "leader", "rpc {} bridge error: {}", req.tool, e);
            (
                StatusCode::OK,
                Json(RpcResponse {
                    data: None,
                    error: e.to_string(),
                }),
            )
        }
    }
}

/// Helper for callers that want raw shared `Arc<Bridge>`. (Currently unused but useful for tests.)
pub fn shared(b: &Bridge) -> Arc<Bridge> {
    Arc::new(b.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn h(o: Option<&str>) -> HeaderMap {
        let mut m = HeaderMap::new();
        if let Some(o) = o {
            m.insert(header::ORIGIN, HeaderValue::from_str(o).unwrap());
        }
        m
    }

    #[test]
    fn ws_origin_policy() {
        assert!(ws_origin_allowed(&h(None)));
        assert!(ws_origin_allowed(&h(Some("null"))));
        assert!(!ws_origin_allowed(&h(Some("https://evil.example"))));
        assert!(!ws_origin_allowed(&h(Some("http://localhost:1994"))));
    }

    #[test]
    fn rpc_origin_policy() {
        assert!(rpc_origin_allowed(&h(None)));
        assert!(!rpc_origin_allowed(&h(Some("null"))));
        assert!(!rpc_origin_allowed(&h(Some("https://evil.example"))));
    }

    #[tokio::test]
    async fn rpc_accepts_a_body_larger_than_the_axum_default() {
        let app = router(Bridge::new(), "test".into());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .ok();
        });
        // 4 MiB of imageData is over the 2 MiB axum default. The call fails
        // validation (bad scaleMode), which proves the body was parsed: a
        // too-large body would be a 413 with no JSON.
        let body = serde_json::json!({
            "tool": "set_image_fill",
            "nodeIds": ["1:1"],
            "params": { "imageData": "A".repeat(4 * 1024 * 1024), "scaleMode": "STRETCH" }
        });
        let resp = reqwest::Client::new()
            .post(format!("http://{addr}/rpc"))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let rpc: RpcResponse = resp.json().await.unwrap();
        assert!(rpc.error.contains("scaleMode"), "{}", rpc.error);
    }
}
