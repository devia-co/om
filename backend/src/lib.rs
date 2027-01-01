//! The om backend: an HTTP service in front of the log of facts.

pub mod audio;
pub mod auth;
pub mod blobs;
pub mod db;
pub mod entries;
pub mod flac;
pub mod image;
pub mod jobs;
pub mod reading;
pub mod transcription;
pub mod whisper;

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
};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::net::TcpListener;
use utoipa::{
    IntoParams, Modify, OpenApi, ToSchema,
    openapi::security::{Http, HttpAuthScheme, SecurityScheme},
};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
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

/// The title page of the API's documentation. The routes add themselves.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "om",
        description = "The API of om, a personal, append-only log of facts.\n\nEvery request except `GET /health` and `POST /session` needs a session: sign in with `POST /session` and send the token it returns as `Authorization: Bearer <token>`.\n\nRefusals carry a JSON body `{\"error\": \"<reason>\"}` with a short, stable reason. Any request can also fail with status 500 and the reason `internal`, which means something went wrong on the server; the detail is in its log."
    ),
    servers((url = "https://om.devia.co")),
    modifiers(&SessionToken),
    tags(
        (name = "service", description = "Whether the service is up"),
        (name = "session", description = "Signing in and out"),
        (name = "files", description = "Recordings, named by the SHA-256 of their contents"),
        (name = "entries", description = "The timeline"),
    )
)]
struct Documentation;

/// Describes how a session token is sent.
struct SessionToken;

impl Modify for SessionToken {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_default()
            .add_security_scheme(
                "session",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
    }
}

/// Every route, each bound to its documentation: a route cannot be served
/// without being documented, nor documented without being served.
fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::with_openapi(Documentation::openapi())
        .routes(routes!(health))
        .routes(routes!(create_session, check_session, delete_session))
        .routes(routes!(put_blob, get_blob).layer(DefaultBodyLimit::max(MAX_BLOB_BYTES)))
        .routes(routes!(create_entry, list_entries))
        .routes(routes!(describe_entry))
        .routes(routes!(write_document).layer(DefaultBodyLimit::max(MAX_DOCUMENT_BYTES)))
        .routes(routes!(read_entry_again))
        .routes(routes!(list_scopes))
        .routes(routes!(usage))
}

/// Builds the HTTP routes. Kept separate from `serve` so tests can call the
/// routes directly, without opening a network port.
///
/// The routes are described in `docs/api/openapi.json`, which is generated
/// from this file by `om-backend openapi`.
pub fn router(db: PgPool, blobs: Arc<dyn BlobStore>) -> Router {
    routes().with_state(App { db, blobs }).split_for_parts().0
}

/// The description of the API as an OpenAPI document, in JSON.
pub fn openapi() -> String {
    let mut text = routes()
        .into_openapi()
        .to_pretty_json()
        .expect("the description is plain data");
    text.push('\n');
    text
}

/// The description of the API as a page to open in a browser, kept in
/// `docs/api/index.html`. The description is written into the page, because
/// a page opened from a file cannot read another file. See ADR 0024.
pub fn api_page() -> String {
    // `</` cannot appear inside a script element without ending it; `<\/`
    // means the same in JSON.
    let description = openapi().replace("</", "<\\/");
    include_str!("api_page.html").replace("{{openapi}}", description.trim_end())
}

/// Which build of the program this is: the commit it was built from when CI
/// built it for the server, `dev` anywhere else. Fixed when the program is
/// compiled, from the `OM_VERSION` variable of the build.
const VERSION: &str = match option_env!("OM_VERSION") {
    Some(version) => version,
    None => "dev",
};

#[derive(Serialize, ToSchema)]
struct Health {
    /// Always `ok`.
    status: &'static str,
    /// The commit this build was made from, or `dev` for a local build.
    version: &'static str,
}

/// Is the service up?
///
/// Used by the deploy, which also reads `version` to know that the server is
/// running the build it just published, and by the Mac app. Needs no session.
#[utoipa::path(
    get,
    path = "/health",
    tag = "service",
    responses((status = 200, description = "The service is up", body = Health))
)]
async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: VERSION,
    })
}

/// Why a request was refused.
#[derive(Serialize, ToSchema)]
struct Refusal {
    /// A short, stable reason, such as `wrong_code` or `not_signed_in`.
    error: String,
}

/// A refusal, as a status and a short machine-readable reason.
fn refusal(status: StatusCode, reason: &str) -> Response {
    let error = reason.to_string();
    (status, Json(Refusal { error })).into_response()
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

#[derive(Deserialize, ToSchema)]
struct SignInRequest {
    /// The six digits shown by the authenticator app.
    #[schema(example = "123456")]
    code: String,
}

#[derive(Serialize, ToSchema)]
struct Session {
    /// The session token: 64 hexadecimal characters. Shown only this once.
    token: String,
}

#[derive(Serialize, ToSchema)]
struct Locked {
    /// Always `locked`.
    error: &'static str,
    /// How long until a code will be looked at again.
    retry_after_seconds: i64,
}

/// Sign in
///
/// Exchanges the six-digit code of the authenticator app for a session
/// token. A code works once. Three wrong codes lock sign-in for a minute, and
/// each wrong code after that doubles the lock, up to a day; while locked,
/// the right code is refused too. A session ends after 30 days without use.
#[utoipa::path(
    post,
    path = "/session",
    tag = "session",
    request_body = SignInRequest,
    responses(
        (status = 201, description = "Signed in", body = Session),
        (status = 401, description = "`wrong_code`: wrong, already used, or nobody is enrolled", body = Refusal),
        (status = 429, description = "`locked`: too many wrong codes", body = Locked),
        (status = 400, description = "The body is not JSON"),
        (status = 415, description = "The Content-Type is not `application/json`"),
        (status = 422, description = "The body is not what is described here"),
    )
)]
async fn create_session(
    State(app): State<App>,
    Json(request): Json<SignInRequest>,
) -> Result<Response, Failure> {
    let now = OffsetDateTime::now_utc();
    Ok(match auth::sign_in(&app.db, now, &request.code).await? {
        SignIn::SignedIn { token } => {
            (StatusCode::CREATED, Json(Session { token })).into_response()
        }
        SignIn::WrongCode => refusal(StatusCode::UNAUTHORIZED, "wrong_code"),
        SignIn::Locked { until } => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(Locked {
                error: "locked",
                retry_after_seconds: (until - now).whole_seconds(),
            }),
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

/// Check a session
///
/// Says whether the token still works, and counts as using it.
#[utoipa::path(
    get,
    path = "/session",
    tag = "session",
    security(("session" = [])),
    responses(
        (status = 204, description = "The session works"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
    )
)]
async fn check_session(_session: SignedIn) -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Sign out
///
/// Ends this session. Other devices stay signed in.
#[utoipa::path(
    delete,
    path = "/session",
    tag = "session",
    security(("session" = [])),
    responses(
        (status = 204, description = "Signed out"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
    )
)]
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

/// Store a file
///
/// The address names the SHA-256 of the body, which is checked: a file
/// damaged on the way is refused rather than stored. Recordings are FLAC;
/// pictures are JPEG, PNG, HEIC or WebP. Up to 64 MiB. Sending the same file
/// again is harmless.
#[utoipa::path(
    put,
    path = "/blobs/{hash}",
    tag = "files",
    security(("session" = [])),
    params(("hash" = String, Path, description = "SHA-256 of the file: 64 lowercase hexadecimal characters")),
    request_body(
        description = "The file itself",
        content(
            (Vec<u8> = "audio/flac"),
            (Vec<u8> = "image/jpeg"),
            (Vec<u8> = "image/png"),
            (Vec<u8> = "image/heic"),
            (Vec<u8> = "image/webp"),
        )
    ),
    responses(
        (status = 201, description = "Stored"),
        (status = 200, description = "Was stored before; nothing changed"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 413, description = "Larger than 64 MiB"),
        (status = 415, description = "`unsupported_type`: the Content-Type is not one of those accepted", body = Refusal),
        (status = 422, description = "`hash_mismatch`: the contents do not match the address. `not_flac`: the contents are not a FLAC file. `not_an_image`: the contents are not a picture of the type given", body = Refusal),
    )
)]
async fn put_blob(
    State(app): State<App>,
    _session: SignedIn,
    Path(hash): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Failure> {
    let said = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let image = image::TYPES.iter().find(|mime| Some(**mime) == said);
    if said != Some(FLAC) && image.is_none() {
        return Ok(refusal(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_type",
        ));
    }
    if hex(&Sha256::digest(&body)) != hash {
        return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "hash_mismatch"));
    }
    // The contents must be what the type says, and a recording also tells
    // how long it plays.
    let (mime, duration_ms) = match image {
        Some(mime) => {
            if !image::is(mime, &body) {
                return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "not_an_image"));
            }
            (*mime, None)
        }
        None => {
            let Some(flac) = flac::read(&body) else {
                return Ok(refusal(StatusCode::UNPROCESSABLE_ENTITY, "not_flac"));
            };
            (FLAC, flac.duration_ms)
        }
    };
    // Sent before, by a request whose answer got lost? Then there is nothing
    // left to do.
    if entries::blob_is_known(&app.db, &hash).await? {
        return Ok(StatusCode::OK.into_response());
    }
    let size = body.len() as i64;
    // The file first, the record after: a record always has its file.
    app.blobs.put(&hash, body).await?;
    entries::record_blob(&app.db, &hash, mime, size, duration_ms).await?;
    Ok(StatusCode::CREATED.into_response())
}

/// Fetch a file
///
/// Returns the whole file. Only files used by one of the owner's entries
/// can be fetched.
#[utoipa::path(
    get,
    path = "/blobs/{hash}",
    tag = "files",
    security(("session" = [])),
    params(("hash" = String, Path, description = "SHA-256 of the file")),
    responses(
        (
            status = 200,
            description = "The file, with the type it was stored as",
            content(
                (Vec<u8> = "audio/flac"),
                (Vec<u8> = "image/jpeg"),
                (Vec<u8> = "image/png"),
                (Vec<u8> = "image/heic"),
                (Vec<u8> = "image/webp"),
            )
        ),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 404, description = "`not_found`: no entry of the owner uses such a file", body = Refusal),
    )
)]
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

/// Create an entry
///
/// Four kinds. `voice`: a recording stored beforehand; its transcription is
/// queued. `image`: a picture stored beforehand, with or without typed text.
/// `text`: typed text alone. `link`: an address on the web, such as a video,
/// with or without typed text. Any of them may name a `parent_id`, the entry
/// it annotates, and then a `span`: the stretch of that entry it is about. The id is chosen by the client, so sending the very same
/// entry again is harmless.
#[utoipa::path(
    post,
    path = "/entries",
    tag = "entries",
    security(("session" = [])),
    request_body = NewEntry,
    responses(
        (status = 201, description = "Created", body = entries::Entry),
        (status = 200, description = "This very entry existed already; nothing changed", body = entries::Entry),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 409, description = "`id_taken`: the id belongs to a different entry", body = Refusal),
        (status = 400, description = "The body is not JSON"),
        (status = 415, description = "The Content-Type is not `application/json`"),
        (status = 422, description = "`unknown_blob`: the file was never stored, or none was named. `wrong_blob_type`: the file is not of a type this kind takes, or a file was named for a `text` entry. `empty_text`: a `text` entry with nothing typed. `unknown_parent`: the entry it annotates does not exist. `bad_link`: a `link` with no address, or one that is not an `http` or `https` address, or an address on an entry that is not a `link`. `bad_span`: a `span` on an entry that annotates nothing, or one that ends before it starts. `unsupported_kind`. Or the body is not what is described here", body = Refusal),
    )
)]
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
            Created::WrongBlobType => refusal(StatusCode::UNPROCESSABLE_ENTITY, "wrong_blob_type"),
            Created::EmptyText => refusal(StatusCode::UNPROCESSABLE_ENTITY, "empty_text"),
            Created::UnknownParent => refusal(StatusCode::UNPROCESSABLE_ENTITY, "unknown_parent"),
            Created::BadLink => refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_link"),
            Created::BadSpan => refusal(StatusCode::UNPROCESSABLE_ENTITY, "bad_span"),
            Created::UnsupportedKind => {
                refusal(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_kind")
            }
        },
    )
}

/// What a reader saw in a picture, and which reader it was.
#[derive(Deserialize, ToSchema)]
struct SentReading {
    /// What read the picture, such as the name of a model.
    model: String,
    /// Everything the picture shows, in prose.
    description: String,
    /// The picture as a diagram, when it is one.
    #[serde(default)]
    diagram: Option<reading::Diagram>,
    /// What the reader could not make out, or was unsure of.
    #[serde(default)]
    doubts: Vec<String>,
    /// How the description held up when the diagram drawn again from it
    /// was compared with the picture, when the app did that.
    #[serde(default)]
    check: Option<reading::Check>,
    /// The tokens the reading cost, checking and correcting included,
    /// when the app knows.
    #[serde(default)]
    tokens: Option<u32>,
}

/// Say what a picture shows
///
/// For an app that had the picture read itself. The description is kept
/// with the picture, found by search, and the picture stops waiting to be
/// read. Sent again, the newest is the one shown.
#[utoipa::path(
    put,
    path = "/entries/{id}/description",
    tag = "entries",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "The picture's entry")),
    request_body = SentReading,
    responses(
        (status = 204, description = "Kept"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 404, description = "`not_found`: the owner has no such picture", body = Refusal),
        (status = 400, description = "The body is not JSON, or the id is not one"),
        (status = 415, description = "The Content-Type is not `application/json`"),
        (status = 422, description = "The body is not a reading"),
    )
)]
async fn describe_entry(
    State(app): State<App>,
    session: SignedIn,
    Path(id): Path<Uuid>,
    Json(sent): Json<SentReading>,
) -> Result<Response, Failure> {
    let reading = reading::Reading {
        description: sent.description,
        diagram: sent.diagram,
        doubts: sent.doubts,
    };
    let check = sent.check.as_ref();
    let kept = reading::keep(
        &app.db,
        session.owner_id,
        id,
        &sent.model,
        &reading,
        check,
        sent.tokens,
    )
    .await?;
    if kept {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Ok(refusal(StatusCode::NOT_FOUND, "not_found"))
    }
}

/// What a document is made to say.
#[derive(Deserialize, ToSchema)]
struct WrittenDocument {
    /// The whole text, as Markdown. It replaces what the document said.
    body: String,
}

/// The longest document: well beyond any page written by hand.
const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;

/// Write a document
///
/// The document says `body` from now on. This is the one thing in the API
/// that changes what is stored: the entry stays as it was created, and
/// what the document says is replaced. Of two saves, the later is what it
/// says. What it said before is kept on the server at most once a day.
#[utoipa::path(
    put,
    path = "/entries/{id}/document",
    tag = "entries",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "The document's entry")),
    request_body = WrittenDocument,
    responses(
        (status = 200, description = "The document as it is now", body = entries::Entry),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 404, description = "`not_found`: the owner has no such document", body = Refusal),
        (status = 400, description = "The body is not JSON, or the id is not one"),
        (status = 413, description = "The text is longer than 2 MiB"),
        (status = 415, description = "The Content-Type is not `application/json`"),
        (status = 422, description = "The body is not a document's text"),
    )
)]
async fn write_document(
    State(app): State<App>,
    session: SignedIn,
    Path(id): Path<Uuid>,
    Json(written): Json<WrittenDocument>,
) -> Result<Response, Failure> {
    match entries::write_document(&app.db, session.owner_id, id, &written.body).await? {
        Some(entry) => Ok(Json(entry).into_response()),
        None => Ok(refusal(StatusCode::NOT_FOUND, "not_found")),
    }
}

/// Ask for a picture to be read again
///
/// The picture waits to be read once more, by the server's reader or by
/// an app's. What it was said to show stays until the new reading arrives.
/// Asked while it already waits, nothing changes.
#[utoipa::path(
    post,
    path = "/entries/{id}/reading",
    tag = "entries",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "The picture's entry")),
    responses(
        (status = 204, description = "It waits to be read"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 404, description = "`not_found`: the owner has no such picture", body = Refusal),
        (status = 400, description = "The id is not one"),
    )
)]
async fn read_entry_again(
    State(app): State<App>,
    session: SignedIn,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    if reading::read_again(&app.db, session.owner_id, id).await? {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Ok(refusal(StatusCode::NOT_FOUND, "not_found"))
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct TimelineQuery {
    /// The `next` of the previous page, to get the page after it.
    before: Option<String>,
    /// How many entries to return: 50 if absent, at most 200.
    limit: Option<i64>,
    /// Words to search for. Only entries whose newest transcript (or typed
    /// text) has every one of them come back. Accents and capitals do not
    /// matter, and a word also finds longer words that begin with it.
    q: Option<String>,
    /// The name of a scope. Only entries that are in it now come back.
    scope: Option<String>,
}

/// The timeline, or a search of it
///
/// Entries, newest first by when they happened, in pages. Each comes with
/// its file, its newest transcript and the state of its transcription.
/// With `q`, only the entries that match; with `scope`, only the entries
/// in that scope. Both can be given.
#[utoipa::path(
    get,
    path = "/entries",
    tag = "entries",
    security(("session" = [])),
    params(TimelineQuery),
    responses(
        (status = 200, description = "One page", body = entries::Page),
        (status = 400, description = "`limit` is not a number"),
        (status = 401, description = "`not_signed_in`", body = Refusal),
        (status = 422, description = "`bad_cursor`: `before` did not come from a previous page", body = Refusal),
    )
)]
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
    let search = query.q.as_deref().and_then(entries::search_query);
    // Only spaces is no scope.
    let scope = query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let page = entries::timeline(
        &app.db,
        session.owner_id,
        before,
        search.as_deref(),
        scope,
        limit,
    )
    .await?;
    Ok(Json(page).into_response())
}

/// The scopes in use.
#[derive(Serialize, ToSchema)]
struct Scopes {
    /// Their names, in alphabetical order.
    scopes: Vec<String>,
}

/// The scopes entries are in
///
/// An entry is put in a scope by a later entry of kind `scope` that
/// annotates it, and the newest such mark counts. These are the names in
/// use now.
#[utoipa::path(
    get,
    path = "/scopes",
    tag = "entries",
    security(("session" = [])),
    responses(
        (status = 200, description = "The names", body = Scopes),
        (status = 401, description = "`not_signed_in`", body = Refusal),
    )
)]
async fn list_scopes(State(app): State<App>, session: SignedIn) -> Result<Response, Failure> {
    let scopes = entries::scopes(&app.db, session.owner_id).await?;
    Ok(Json(Scopes { scopes }).into_response())
}

/// What the account keeps and what was spent on it
///
/// The size of the files kept, how many pictures, voice notes and written
/// notes there are, and the tokens spent reading pictures: in all, and for
/// each day since the first entry.
#[utoipa::path(
    get,
    path = "/usage",
    tag = "entries",
    security(("session" = [])),
    responses(
        (status = 200, description = "The sums", body = entries::Usage),
        (status = 401, description = "`not_signed_in`", body = Refusal),
    )
)]
async fn usage(State(app): State<App>, session: SignedIn) -> Result<Response, Failure> {
    let usage = entries::usage(&app.db, session.owner_id).await?;
    Ok(Json(usage).into_response())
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
