use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use ticklite_core::{mcp::handle_jsonrpc_message, Database, McpPrefsDto, McpStatusDto};
use tokio::sync::oneshot;

use crate::diag;

#[derive(Clone)]
struct HttpMcpState {
    db: Arc<Mutex<Database>>,
    app: AppHandle,
    allow_write: bool,
    bearer_token: String,
}

pub struct McpHttpRuntime {
    inner: Mutex<RuntimeInner>,
}

struct RuntimeInner {
    shutdown: Option<oneshot::Sender<()>>,
    status: McpStatusDto,
}

impl McpHttpRuntime {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(RuntimeInner {
                shutdown: None,
                status: McpStatusDto::default(),
            }),
        }
    }

    pub fn status(&self) -> McpStatusDto {
        self.inner
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn apply_config(
        &self,
        app: &AppHandle,
        db: Arc<Mutex<Database>>,
        cfg: &McpPrefsDto,
    ) -> McpStatusDto {
        // Stop any existing server first
        {
            if let Ok(mut g) = self.inner.lock() {
                if let Some(tx) = g.shutdown.take() {
                    let _ = tx.send(());
                }
                if !cfg.enabled {
                    g.status = McpStatusDto {
                        running: false,
                        endpoint_url: format!("http://127.0.0.1:{}/mcp", cfg.port.max(1024)),
                        allow_write: cfg.allow_write,
                        require_auth: !cfg.bearer_token.trim().is_empty(),
                        last_error: None,
                    };
                    return g.status.clone();
                }
            }
        }

        let port = if cfg.port < 1024 { 38451 } else { cfg.port };
        let addr = format!("127.0.0.1:{port}");
        let endpoint_url = format!("http://{addr}/mcp");
        let allow_write = cfg.allow_write;
        let token = cfg.bearer_token.trim().to_string();
        let require_auth = !token.is_empty();

        let std_listener = match std::net::TcpListener::bind(&addr) {
            Ok(l) => {
                let _ = l.set_nonblocking(true);
                l
            }
            Err(e) => {
                let msg = format!("Не удалось занять порт {addr}: {e}");
                diag::log_err("mcp_http.bind", &msg);
                let err_status = McpStatusDto {
                    running: false,
                    endpoint_url,
                    allow_write,
                    require_auth,
                    last_error: Some(msg),
                };
                if let Ok(mut g) = self.inner.lock() {
                    g.status = err_status.clone();
                }
                return err_status;
            }
        };

        let (tx, rx) = oneshot::channel::<()>();
        let shared = HttpMcpState {
            db,
            app: app.clone(),
            allow_write,
            bearer_token: token,
        };

        let app_router = Router::new()
            .route("/mcp", get(mcp_info_handler).post(mcp_post_handler))
            .route("/health", get(health_handler))
            .with_state(shared);

        tauri::async_runtime::spawn(async move {
            match tokio::net::TcpListener::from_std(std_listener) {
                Ok(listener) => {
                    let server = axum::serve(listener, app_router).with_graceful_shutdown(async move {
                        let _ = rx.await;
                    });
                    if let Err(e) = server.await {
                        diag::log_err("mcp_http.serve", &e);
                    }
                }
                Err(e) => {
                    diag::log_err("mcp_http.from_std", &e);
                }
            }
        });

        let ok_status = McpStatusDto {
            running: true,
            endpoint_url,
            allow_write,
            require_auth,
            last_error: None,
        };
        if let Ok(mut g) = self.inner.lock() {
            g.shutdown = Some(tx);
            g.status = ok_status.clone();
        }
        ok_status
    }
}

async fn health_handler() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "server": "ticklite-mcp" }))
}

async fn mcp_info_handler(State(st): State<HttpMcpState>) -> impl IntoResponse {
    Json(serde_json::json!({
        "name": "ticklite-mcp",
        "transport": "streamable-http-jsonrpc",
        "allow_write": st.allow_write,
        "auth_required": !st.bearer_token.is_empty(),
        "usage": "POST JSON-RPC 2.0 payloads to /mcp"
    }))
}

fn check_auth(headers: &HeaderMap, expected: &str) -> bool {
    if expected.is_empty() {
        return true;
    }
    let Some(val) = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    let supplied = val.strip_prefix("Bearer ").unwrap_or(val).trim();
    supplied == expected
}

async fn mcp_post_handler(
    State(st): State<HttpMcpState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.bearer_token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": payload.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32000, "message": "Unauthorized: valid Bearer token required" }
            })),
        )
            .into_response();
    }

    let db_arc = Arc::clone(&st.db);
    let allow_write = st.allow_write;
    let res = tokio::task::spawn_blocking(move || {
        let mut db = db_arc.lock().unwrap_or_else(|e| e.into_inner());
        handle_jsonrpc_message(&mut db, allow_write, payload)
    })
    .await;

    match res {
        Ok(dispatch) => {
            if dispatch.mutated {
                let _ = st.app.emit("items:changed", "mcp");
            }
            if let Some(resp) = dispatch.response {
                (StatusCode::OK, Json(resp)).into_response()
            } else {
                StatusCode::ACCEPTED.into_response()
            }
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32603, "message": e.to_string() }
            })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;

    #[test]
    fn bearer_auth_verification() {
        let mut headers = HeaderMap::new();
        assert!(check_auth(&headers, ""));
        assert!(!check_auth(&headers, "secret123"));
        headers.insert(header::AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert!(!check_auth(&headers, "secret123"));
        headers.insert(header::AUTHORIZATION, "Bearer secret123".parse().unwrap());
        assert!(check_auth(&headers, "secret123"));
        let _ = Body::empty();
        let _ = Request::builder();
    }
}
