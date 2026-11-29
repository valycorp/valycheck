//! HTTP server: routes, server-rendered views, SSE, auth and metrics.
//!
//! [`router`] builds the axum [`Router`] over an [`AppState`]; [`serve`] runs it on
//! a bound listener until a [`CancellationToken`] is cancelled.
#![forbid(unsafe_code)]

mod assets;
pub mod views;

use std::io;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tower_http::trace::TraceLayer;

/// What every handler can reach.
///
/// Empty for now: the store pool, the scheduler's command sender and the beat
/// broadcast join it as those parts land. It is cloned per request, so each
/// field is a cheap handle (a pool, a sender, an `Arc`).
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct AppState {}

/// Builds the application router: every route, with request tracing.
///
/// Embedded assets are under `/assets/`; any unknown path gets the HTML
/// `404` page.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/assets/{*path}", get(assets::serve))
        .fallback(views::not_found)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Serves [`router`] on `listener` until `shutdown` is cancelled.
///
/// On cancellation the server stops accepting connections and returns once the
/// in-flight requests have finished.
///
/// # Errors
///
/// Returns the I/O error that stopped the server, if any.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: CancellationToken,
) -> io::Result<()> {
    axum::serve(listener, router(state)).with_graceful_shutdown(shutdown.cancelled_owned()).await
}

/// Liveness probe: the process is up and serving HTTP.
async fn healthz() -> (StatusCode, &'static str) {
    (StatusCode::OK, "ok")
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_util::sync::CancellationToken;
    use tower::ServiceExt;

    use super::{AppState, router, serve};

    async fn get(uri: &str) -> (StatusCode, String) {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = router(AppState::default()).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn healthz_is_ok() {
        assert_eq!(get("/healthz").await, (StatusCode::OK, "ok".to_owned()));
    }

    #[tokio::test]
    async fn unknown_route_is_not_found() {
        assert_eq!(get("/nope").await.0, StatusCode::NOT_FOUND);
    }

    async fn http_get(addr: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    #[tokio::test]
    async fn serve_exits_when_token_is_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token = CancellationToken::new();
        let server = tokio::spawn(serve(listener, AppState::default(), token.clone()));

        let response = http_get(addr, "/healthz").await;
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");

        token.cancel();
        // An upper bound only: the server returns as soon as it sees the token.
        let result = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("server did not stop after cancellation");
        result.unwrap().unwrap();
        assert!(TcpStream::connect(addr).await.is_err(), "listener still open");
    }
}
