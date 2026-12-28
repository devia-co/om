//! The om backend: an HTTP service in front of the log of facts.

pub mod auth;
pub mod blobs;
pub mod db;
pub mod entries;
pub mod flac;

use std::{future::Future, sync::Arc};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequestParts, Path, Query, State},
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
        request::Parts,
    },
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::net::TcpListener;
use uuid::Uuid;

use auth::SignIn;
use blobs::{BlobError, BlobStore};
use entries::{Created, Cursor, NewEntry};

/// The largest file accepted: 64 MiB, about an hour of speech as FLAC.
/// A file is held in memory while it is checked, so this is also a bound on
/// memory per upload.
pub const MAX_BLOB_BYTES: usize = 64 * 1024 * 1024;

/// The only media type accepted for now (ADR 0012).
const FLAC: &str = "audio/flac";

/// How many timeline entries come back when the client does not say, and the
/// most it may ask for.
const DEFAULT_PAGE: i64 = 50;
const LARGEST_PAGE: i64 = 200;

/// What every request handler can reach.
#[derive(Clone)]
struct App {
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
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
/// | `PUT /blobs/{hash}` | yes | stores a file under the SHA-256 of its contents |
/// | `GET /blobs/{hash}` | yes | returns a file one of the owner's entries uses |
/// | `POST /entries` | yes | creates an entry that refers to a stored file |
/// | `GET /entries` | yes | the timeline, newest first, in pages |
///
/// A session token travels in the `Authorization: Bearer <token>` header.
pub fn router(db: PgPool, blobs: Arc<dyn BlobStore>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route(
            "/session",
            post(create_session)
                .get(check_session)
                .delete(delete_session),
        )
        .route(
            "/blobs/{hash}",
            put(put_blob)
                .get(get_blob)
                .layer(DefaultBodyLimit::max(MAX_BLOB_BYTES)),
        )
        .route("/entries", post(create_entry).get(list_entries))
        .with_state(App { db, blobs })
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
struct Failure(String);

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Failure(format!("database: {error}"))
    }
}

impl From<BlobError> for Failure {
    fn from(error: BlobError) -> Self {
        Failure(format!("file store: {error}"))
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
            Err(error) => Err(Failure::from(error).into_response()),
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

/// Bytes as lowercase hexadecimal text.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// Stores a file. The path names the SHA-256 of the body, which is checked:
/// a file damaged on the way is refused rather than stored.
async fn put_blob(
    State(app): State<App>,
    _session: SignedIn,
    Path(hash): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Failure> {
    if headers.get(CONTENT_TYPE).map(|value| value.as_bytes()) != Some(FLAC.as_bytes()) {
        return Ok(refusal(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_type",
        ));
    }
    if hex(&Sha256::digest(&body)) != hash {
        return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "hash_mismatch"));
    }
    let Some(flac) = flac::read(&body) else {
        return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "not_flac"));
    };
    // Sent before, by a request whose answer got lost? Then there is nothing
    // left to do.
    if entries::blob_is_known(&app.db, &hash).await? {
        return Ok(StatusCode::OK.into_response());
    }
    let size = body.len() as i64;
    // The file first, the record after: a record always has its file.
    app.blobs.put(&hash, body).await?;
    entries::record_blob(&app.db, &hash, FLAC, size, flac.duration_ms).await?;
    Ok(StatusCode::CREATED.into_response())
}

async fn get_blob(
    State(app): State<App>,
    session: SignedIn,
    Path(hash): Path<String>,
) -> Result<Response, Failure> {
    let Some(mime) = entries::blob_mime_for(&app.db, session.owner_id, &hash).await? else {
        return Ok(refusal(StatusCode::NOT_FOUND, "not_found"));
    };
    let bytes = app.blobs.get(&hash).await?;
    Ok(([(CONTENT_TYPE, mime)], bytes).into_response())
}

async fn create_entry(
    State(app): State<App>,
    session: SignedIn,
    Json(new): Json<NewEntry>,
) -> Result<Response, Failure> {
    Ok(
        match entries::create(&app.db, session.owner_id, &new).await? {
            Created::New(entry) => (StatusCode::CREATED, Json(entry)).into_response(),
            Created::AlreadyThere(entry) => (StatusCode::OK, Json(entry)).into_response(),
            Created::IdTaken => refusal(StatusCode::CONFLICT, "id_taken"),
            Created::UnknownBlob => refusal(StatusCode::UNPROCESSABLE_ENTITY, "unknown_blob"),
            Created::UnsupportedKind => {
                refusal(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_kind")
            }
        },
    )
}

#[derive(Deserialize)]
struct TimelineQuery {
    /// The `next` of the previous page.
    before: Option<String>,
    limit: Option<i64>,
}

async fn list_entries(
    State(app): State<App>,
    session: SignedIn,
    Query(query): Query<TimelineQuery>,
) -> Result<Response, Failure> {
    let before = match query.before.as_deref() {
        None => None,
        Some(text) => match Cursor::from_text(text) {
            Some(cursor) => Some(cursor),
            None => return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_cursor")),
        },
    };
    let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, LARGEST_PAGE);
    let page = entries::timeline(&app.db, session.owner_id, before, limit).await?;
    Ok(Json(page).into_response())
}

/// Serves requests on `listener` until `shutdown` completes, then lets
/// requests already in progress finish before returning.
pub async fn serve(
    listener: TcpListener,
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(db, blobs))
        .with_graceful_shutdown(shutdown)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_writes_two_lowercase_characters_per_byte() {
        assert_eq!(hex(&[]), "");
        assert_eq!(hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
