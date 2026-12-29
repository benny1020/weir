//! The window in a browser, for this computer only.
//!
//! Every request needs the token printed at the start, and has to name this
//! address, so that a web page open in the same browser cannot reach it.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use weir_core::engine::Core;

#[derive(Clone)]
struct App {
    core: Arc<Core>,
    token: Arc<str>,
    port: u16,
    ui: Option<Arc<PathBuf>>,
}

pub async fn run(core: Arc<Core>, port: u16, ui: Option<PathBuf>) -> Result<()> {
    if !core.leads() {
        anyhow::bail!("Weir is already running on this computer. Close it first")
    }
    let token = std::env::var("WEIR_TOKEN")
        .ok()
        .filter(|t| fits(t))
        .unwrap_or_else(|| format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()));
    let listen = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listen.local_addr()?.port();
    // After the #, so the browser keeps it to itself.
    println!("Weir is at http://127.0.0.1:{port}/#{token}");
    let app = App { core, token: token.into(), port, ui: ui.map(Arc::new) };
    let api = Router::new()
        .route("/call", post(call))
        .route("/events", get(events))
        .route_layer(from_fn_with_state(app.clone(), guard));
    let router = Router::new().nest("/api", api).fallback(file).layer(DefaultBodyLimit::max(30 << 20)).with_state(app);
    axum::serve(listen, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// Whether the window takes this token from the address. One that it would leave there is never used.
fn fits(token: &str) -> bool {
    token.len() >= 16 && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn here(app: &App, h: &HeaderMap) -> bool {
    let own = [format!("127.0.0.1:{}", app.port), format!("localhost:{}", app.port)];
    let text = |k| h.get(k).and_then(|v: &axum::http::HeaderValue| v.to_str().ok());
    text(header::HOST).is_some_and(|v| own.iter().any(|o| o == v))
        && text(header::ORIGIN).is_none_or(|v| own.iter().any(|o| v == format!("http://{o}")))
}
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

async fn guard(State(app): State<App>, req: Request, next: Next) -> Response {
    let ok = req.headers().get("x-weir-token").and_then(|t| t.to_str().ok()).is_some_and(|t| same(t, &app.token));
    if !here(&app, req.headers()) || !ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

async fn call(State(app): State<App>, body: Bytes) -> Response {
    let Ok(v) = serde_json::from_slice::<Value>(&body) else { return StatusCode::BAD_REQUEST.into_response() };
    let r = app.core.call(v["method"].as_str().unwrap_or(""), v["params"].clone()).await;
    let out = match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": format!("{e:#}")}),
    };
    ([(header::CONTENT_TYPE, "application/json")], out.to_string()).into_response()
}

async fn events(State(app): State<App>) -> Response {
    let mut rx = app.core.bus.subscribe();
    let (tx, out) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(64);
    tokio::spawn(async move {
        loop {
            let line = tokio::select! {
                e = rx.recv() => match e {
                    Ok(v) => v.to_string(),
                    // Too many at once: tell the window to look at everything again.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => r#"{"type":"all"}"#.into(),
                    Err(_) => return,
                },
                _ = tokio::time::sleep(std::time::Duration::from_secs(20)) => String::new(),
            };
            if tx.send(Ok(format!("{line}\n").into())).await.is_err() {
                return;
            }
        }
    });
    let stream = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(out));
    ([(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-store")], stream).into_response()
}

async fn file(State(app): State<App>, req: Request) -> Response {
    if !here(&app, req.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(ui) = &app.ui else {
        return "Weir is running. Start it with --ui <folder> to open the window here.".into_response();
    };
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(body) = weir_core::git::inside(ui, path).and_then(|p| std::fs::read(p).ok()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'self'; style-src 'self' 'unsafe-inline'; \
                 img-src 'self' data:; connect-src 'self'; object-src 'none'; \
                 base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
            ),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_token_is_one_that_the_window_takes() {
        assert!(super::fits("0123456789abcdef") && super::fits("a-b-c-d-e-f-g-h-i"));
        for bad in ["short", "with_underscores_in_it", "with/a/slash/in/it", "with spaces in it now"] {
            assert!(!super::fits(bad), "{bad}");
        }
    }
}
