//! The om backend: an HTTP service in front of the log of facts.

pub mod auth;
pub mod db;

use std::future::Future;

use axum::{
    Json, Router,
    extract::{FromRequestParts, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::net::TcpListener;
use uuid::Uuid;

use auth::SignIn;

/// What every request handler can reach.
#[derive(Clone)]
struct App {
    db: PgPool,
}

/// Builds the HTTP routes. Kept separate from `serve` so tests can call the
/// routes directly, without opening a network port.
///
/// | Request | Needs a session | Does |
/// |---|---|---|
/// | `GET /health` | no | says the service is up |
/// | `POST /session` | no | signs in with a code, returns a session token |
/// | `GET /session` | yes | confirms the token still works |
/// | `DELETE /session` | yes | signs out |
///
/// A session token travels in the `Authorization: Bearer <token>` header.
pub fn router(db: PgPool) -> Router {
    Router::new()
        .route("/health", get(health))
        .route(
            "/session",
            post(create_session)
                .get(check_session)
                .delete(delete_session),
        )
        .with_state(App { db })
}

/// Answers "is the service up?". Used by the deploy and by the Mac app.
async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// A refusal, as a status and a short machine-readable reason.
fn refusal(status: StatusCode, reason: &str) -> Response {
    (status, Json(json!({ "error": reason }))).into_response()
}

/// Something went wrong on our side. The detail goes to the server's log, not
/// to whoever sent the request.
struct Failure(sqlx::Error);

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Failure(error)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        eprintln!("request failed: {}", self.0);
        refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    }
}

#[derive(Deserialize)]
struct SignInRequest {
    /// The six digits shown by the authenticator app.
    code: String,
}

async fn create_session(
    State(app): State<App>,
    Json(request): Json<SignInRequest>,
) -> Result<Response, Failure> {
    let now = OffsetDateTime::now_utc();
    Ok(match auth::sign_in(&app.db, now, &request.code).await? {
        SignIn::SignedIn { token } => {
            (StatusCode::CREATED, Json(json!({ "token": token }))).into_response()
        }
        SignIn::WrongCode => refusal(StatusCode::UNAUTHORIZED, "wrong_code"),
        SignIn::Locked { until } => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": "locked",
                "retry_after_seconds": (until - now).whole_seconds(),
            })),
        )
            .into_response(),
    })
}

/// The token of the `Authorization: Bearer <token>` header, if there is one.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// A request that came with a working session. A handler that takes this as
/// an argument cannot be reached without signing in.
struct SignedIn {
    #[allow(dead_code)] // Used from the next step on, to scope entries.
    owner_id: Uuid,
    token: String,
}

impl FromRequestParts<App> for SignedIn {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Response> {
        let Some(token) = bearer_token(&parts.headers) else {
            return Err(refusal(StatusCode::UNAUTHORIZED, "not_signed_in"));
        };
        match auth::authenticate(&app.db, OffsetDateTime::now_utc(), token).await {
            Ok(Some(owner_id)) => Ok(SignedIn {
                owner_id,
                token: token.to_string(),
            }),
            Ok(None) => Err(refusal(StatusCode::UNAUTHORIZED, "not_signed_in")),
            Err(error) => Err(Failure(error).into_response()),
        }
    }
}

async fn check_session(_session: SignedIn) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn delete_session(State(app): State<App>, session: SignedIn) -> Result<StatusCode, Failure> {
    auth::sign_out(&app.db, OffsetDateTime::now_utc(), &session.token).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Serves requests on `listener` until `shutdown` completes, then lets
/// requests already in progress finish before returning.
pub async fn serve(
    listener: TcpListener,
    db: PgPool,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(db))
        .with_graceful_shutdown(shutdown)
        .await
}
