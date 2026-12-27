//! The om backend: an HTTP service in front of the log of facts.

pub mod db;

use std::future::Future;

use axum::{Json, Router, routing::get};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Builds the HTTP routes. Kept separate from `serve` so tests can call the
/// routes directly, without opening a network port.
pub fn router() -> Router {
    Router::new().route("/health", get(health))
}

/// Answers "is the service up?". Used by the deploy and by the Mac app.
async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// Serves requests on `listener` until `shutdown` completes, then lets
/// requests already in progress finish before returning.
pub async fn serve(
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router())
        .with_graceful_shutdown(shutdown)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn get(path: &str) -> (StatusCode, Vec<u8>) {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        let response = router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, body.to_vec())
    }

    #[tokio::test]
    async fn health_reports_ok() {
        let (status, body) = get("/health").await;

        assert_eq!(status, StatusCode::OK);
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body, json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn unknown_path_is_not_found() {
        let (status, _) = get("/nope").await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn serve_stops_when_asked() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve(listener, async {
            stopped.await.ok();
        }));

        stop.send(()).unwrap();

        server.await.unwrap().unwrap();
    }
}
