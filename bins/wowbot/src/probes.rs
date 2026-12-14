//! Kubernetes liveness and readiness endpoints.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;

/// Answers whether the bot is ready to serve.
pub type ReadyCheck = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

async fn readyz(State(ready): State<ReadyCheck>) -> (StatusCode, &'static str) {
    if ready().await {
        (StatusCode::OK, "ready")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "not ready")
    }
}

/// `GET /livez` → 200 `ok`; `GET /readyz` → 200 `ready` or 503 `not ready`.
pub fn router(ready: ReadyCheck) -> Router {
    Router::new()
        .route("/livez", get(|| async { "ok" }))
        .route("/readyz", get(readyz))
        .with_state(ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt as _;

    fn check(answer: bool) -> ReadyCheck {
        Arc::new(move || Box::pin(async move { answer }))
    }

    async fn get(router: axum::Router, path: &str) -> (StatusCode, String) {
        let res = router
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn livez_is_always_ok() {
        for answer in [true, false] {
            assert_eq!(
                get(router(check(answer)), "/livez").await,
                (StatusCode::OK, "ok".to_owned())
            );
        }
    }

    #[tokio::test]
    async fn readyz_follows_the_check() {
        assert_eq!(
            get(router(check(true)), "/readyz").await,
            (StatusCode::OK, "ready".to_owned())
        );
        assert_eq!(
            get(router(check(false)), "/readyz").await,
            (StatusCode::SERVICE_UNAVAILABLE, "not ready".to_owned())
        );
    }
}
