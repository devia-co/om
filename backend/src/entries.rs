//! Entries and the files they refer to, as stored in the database.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

/// The kinds of entry accepted.
const VOICE: &str = "voice";
const IMAGE: &str = "image";
const TEXT: &str = "text";
/// A mark that puts an earlier entry in a scope (ADR 0061).
const SCOPE: &str = "scope";
/// Text that is written over time: the entry is the fact that it was
/// started, and what it says is kept apart and changes (ADR 0067).
const DOCUMENT: &str = "document";
/// An address on the web worth keeping, such as a video.
const LINK: &str = "link";
/// The longest address kept.
const LONGEST_ADDRESS: usize = 2048;
/// The type of file a voice entry takes.
const FLAC: &str = "audio/flac";
/// The job that turns a voice entry into text (ADR 0011).
const TRANSCRIBE: &str = "transcribe";
const READ: &str = crate::reading::JOB;

/// Whether a file with this hash has been stored.
pub async fn blob_is_known(db: &PgPool, hash: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM blobs WHERE hash = $1) AS "known!""#,
        hash
    )
    .fetch_one(db)
    .await
}

/// The media type of a stored file, whoever uses it.
async fn blob_mime(db: &PgPool, hash: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT mime FROM blobs WHERE hash = $1", hash)
        .fetch_optional(db)
        .await
}

/// Records that a file has been stored. Harmless if it was recorded before.
pub async fn record_blob(
    db: &PgPool,
    hash: &str,
    mime: &str,
    bytes: i64,
    duration_ms: Option<i64>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO blobs (hash, mime, bytes, duration_ms) VALUES ($1, $2, $3, $4)
         ON CONFLICT (hash) DO NOTHING",
        hash,
        mime,
        bytes,
        duration_ms
    )
    .execute(db)
    .await?;
    Ok(())
}

/// The media type of a stored file, if `owner_id` has an entry that uses it.
/// A file nobody of theirs refers to is none of their business.
pub async fn blob_mime_for(
    db: &PgPool,
    owner_id: Uuid,
    hash: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT mime FROM blobs
         WHERE hash = $1
           AND EXISTS (SELECT 1 FROM entries WHERE blob_hash = blobs.hash AND owner_id = $2)",
        hash,
        owner_id
    )
    .fetch_optional(db)
    .await
}

/// What a client sends to create an entry.
#[derive(Debug, Deserialize, ToSchema)]
pub struct NewEntry {
    /// Chosen by the client, so that sending the same entry twice cannot
    /// create two.
    pub id: Uuid,
    /// `voice`, `image`, `text`, `link`, `document`, or `scope`: a mark
    /// that puts the entry it annotates in the scope named by `body`, or
    /// in none when there is no `body`.
    #[schema(example = "voice")]
    pub kind: String,
    /// When it happened, which may be well before it reaches the server.
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    /// The file it refers to, stored beforehand. Needed for `voice` and
    /// `image`; not allowed for `text`.
    #[serde(default)]
    pub blob_hash: Option<String>,
    /// Text typed by the person. Needed for `text`; optional otherwise.
    /// For a `document`, what it says to begin with, which may be nothing.
    #[serde(default)]
    pub body: Option<String>,
    /// The earlier entry this one annotates.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    /// For an `image`: `false` leaves the picture unread, so that nothing
    /// describes it until that is asked for (`POST /entries/{id}/reading`).
    /// Absent or `true`, it waits to be read as soon as it is created.
    #[serde(default)]
    pub read: Option<bool>,
    /// For a `link`: the address and what is known of what it leads to.
    /// Needed for `link`; not allowed otherwise.
    #[serde(default)]
    pub link: Option<Link>,
    /// For an entry that annotates another: the stretch of the other it is
    /// about, when that one plays in time, such as a video.
    #[serde(default)]
    pub span: Option<Span>,
}

/// An address on the web and what is known of what it leads to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Link {
    /// Where it leads: an `http` or `https` address.
    #[schema(example = "https://www.youtube.com/watch?v=aqz-KE-bpKQ")]
    pub url: String,
    /// What the page or video is called, when the app found out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Who made it, when the app found out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// A stretch of something that plays in time, in milliseconds from its
/// start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Span {
    pub from_ms: u32,
    /// Where it ends. Absent: a moment, not a stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ms: Option<u32>,
}

/// What of an entry is kept in its `meta`.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<Span>,
}

/// An entry as shown in the timeline.
#[derive(Debug, Serialize, ToSchema)]
pub struct Entry {
    pub id: Uuid,
    pub kind: String,
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    /// Text typed by the person, if any. For a `document`, what it says
    /// now.
    pub body: Option<String>,
    /// For a `document`: when what it says was last changed.
    #[serde(with = "time::serde::rfc3339::option")]
    pub changed_at: Option<OffsetDateTime>,
    /// The entry this one annotates, if any.
    pub parent_id: Option<Uuid>,
    /// The scope it was last marked with, if it is in one.
    pub scope: Option<String>,
    /// For a `link`: the address and what is known of what it leads to.
    pub link: Option<Link>,
    /// The stretch of the entry it annotates that it is about, if it says.
    pub span: Option<Span>,
    pub blob: Option<Blob>,
    /// The newest transcript, once there is one.
    pub transcript: Option<Transcript>,
    /// Where the transcription job stands: `waiting`, `running`, `done` or
    /// `failed`. Absent for entries that are not transcribed.
    pub transcription: Option<String>,
    /// What the picture shows, in the newest reading of it, once there is
    /// one.
    pub description: Option<Description>,
    /// Where the reading of the picture stands: `waiting`, `running`, `done`
    /// or `failed`. Absent for entries that are not pictures.
    pub reading: Option<String>,
}

/// What a picture shows, as a reader wrote it down.
#[derive(Debug, Serialize, ToSchema)]
pub struct Description {
    /// Everything the picture shows, in prose.
    pub text: String,
    /// The reader that wrote it.
    pub model: String,
    /// The picture as a diagram, when it is one.
    pub diagram: Option<crate::reading::Diagram>,
    /// What the reader could not make out, or was unsure of.
    pub doubts: Vec<String>,
    /// How the description held up when the diagram drawn again from it
    /// was compared with the picture. Absent when nothing compared them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<crate::reading::Check>,
}

impl Description {
    /// From a stored derivation: `searched` is the text search looks in,
    /// and `detail` holds the prose, the diagram and the doubts.
    fn from_stored(searched: String, model: String, detail: serde_json::Value) -> Description {
        let text = match detail.get("description").and_then(|prose| prose.as_str()) {
            Some(prose) => prose.to_string(),
            None => searched,
        };
        let diagram = detail
            .get("diagram")
            .and_then(|diagram| serde_json::from_value(diagram.clone()).ok());
        let doubts = detail
            .get("doubts")
            .and_then(|doubts| serde_json::from_value(doubts.clone()).ok())
            .unwrap_or_default();
        let check = detail
            .get("check")
            .and_then(|check| serde_json::from_value(check.clone()).ok());
        Description {
            text,
            model,
            diagram,
            doubts,
            check,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Blob {
    pub hash: String,
    pub mime: String,
    pub bytes: i64,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Transcript {
    pub text: String,
    /// Which model produced it.
    pub model: String,
    /// Language, timed segments and whatever else the model reported.
    #[schema(value_type = Object)]
    pub detail: serde_json::Value,
}

/// A place in the timeline: everything older than this entry comes after it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursor {
    pub occurred_at: OffsetDateTime,
    pub id: Uuid,
}

impl Cursor {
    /// The cursor as the opaque text handed to clients.
    pub fn to_text(self) -> String {
        format!("{}.{}", self.occurred_at.unix_timestamp_nanos(), self.id)
    }

    /// Reads back a cursor made by `to_text`.
    pub fn from_text(text: &str) -> Option<Cursor> {
        let (nanoseconds, id) = text.split_once('.')?;
        Some(Cursor {
            occurred_at: OffsetDateTime::from_unix_timestamp_nanos(nanoseconds.parse().ok()?)
                .ok()?,
            id: Uuid::parse_str(id).ok()?,
        })
    }
}

/// The most words of a search that are looked for; the rest are ignored.
const MOST_SEARCH_WORDS: usize = 16;

/// Turns what a person typed into a Postgres text-search query: every word
/// must be there, and each may be the beginning of a longer word, so that
/// "transcri" finds "transcription" and "transcrição".
///
/// `None` when nothing in it is a word; the search then filters nothing.
pub fn search_query(typed: &str) -> Option<String> {
    let words: Vec<String> = typed
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(MOST_SEARCH_WORDS)
        // Only letters and digits are left, so quoting them is safe.
        .map(|word| format!("'{word}':*"))
        .collect();
    (!words.is_empty()).then(|| words.join(" & "))
}

/// Entries of `owner_id`, newest first, with their file, newest transcript
/// and transcription state.
///
/// With `only`, just that entry. With `before`, only entries older than the
/// cursor. With `search` (made by `search_query`), only entries whose typed
/// text or newest transcript matches. At most `limit` of them.
async fn fetch(
    db: &PgPool,
    owner_id: Uuid,
    only: Option<Uuid>,
    before: Option<Cursor>,
    search: Option<&str>,
    scope: Option<&str>,
    limit: i64,
) -> Result<Vec<Entry>, sqlx::Error> {
    let before_time = before.map(|cursor| cursor.occurred_at);
    let before_id = before.map(|cursor| cursor.id);
    let rows = sqlx::query!(
        r#"SELECT e.id, e.kind, e.occurred_at, e.recorded_at, e.body, e.parent_id, e.meta,
                  b.hash AS "blob_hash?", b.mime AS "blob_mime?", b.bytes AS "blob_bytes?",
                  b.duration_ms AS "blob_duration_ms?",
                  t.kind AS "derived_kind?", t.content AS "derived_text?",
                  t.model AS "derived_model?", t.detail AS "derived_detail?",
                  j.kind AS "job_kind?", j.status AS "job_status?",
                  s.body AS "scope?",
                  d.body AS "document?", d.updated_at AS "changed_at?"
           FROM entries e
           LEFT JOIN blobs b ON b.hash = e.blob_hash
           LEFT JOIN documents d ON d.entry_id = e.id
           LEFT JOIN LATERAL (
               SELECT kind, content, model, detail FROM derivations
               WHERE entry_id = e.id AND kind IN ('transcript', 'description')
               ORDER BY created_at DESC, id DESC LIMIT 1
           ) t ON true
           LEFT JOIN LATERAL (
               SELECT kind, status FROM jobs
               WHERE entry_id = e.id AND kind IN ('transcribe', 'read')
               ORDER BY created_at DESC, id DESC LIMIT 1
           ) j ON true
           LEFT JOIN LATERAL (
               SELECT body FROM entries
               WHERE parent_id = e.id AND kind = 'scope'
               ORDER BY occurred_at DESC, id DESC LIMIT 1
           ) s ON true
           WHERE e.owner_id = $1
             AND ($2::uuid IS NULL OR e.id = $2)
             AND ($2::uuid IS NOT NULL OR e.kind <> 'scope')
             AND ($3::timestamptz IS NULL OR (e.occurred_at, e.id) < ($3, $4))
             AND ($6::text IS NULL
                  OR to_tsvector('om_search', coalesce(e.body, '') || ' ' || coalesce(t.content, '')
                                 || ' ' || coalesce(d.body, '')
                                 || ' ' || coalesce(e.meta->'link'->>'title', '')
                                 || ' ' || coalesce(e.meta->'link'->>'author', ''))
                     @@ to_tsquery('om_search', $6))
             AND ($7::text IS NULL OR s.body = $7)
           ORDER BY e.occurred_at DESC, e.id DESC
           LIMIT $5"#,
        owner_id,
        only,
        before_time,
        before_id,
        limit,
        search,
        scope
    )
    .fetch_all(db)
    .await?;

    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let blob = match (row.blob_hash, row.blob_mime, row.blob_bytes) {
            (Some(hash), Some(mime), Some(bytes)) => Some(Blob {
                hash,
                mime,
                bytes,
                duration_ms: row.blob_duration_ms,
            }),
            _ => None,
        };
        // A recording has a transcript and a picture has a description:
        // an entry has one file, so it has at most one of the two.
        let mut transcript = None;
        let mut description = None;
        if let (Some(kind), Some(text), Some(model)) =
            (row.derived_kind, row.derived_text, row.derived_model)
        {
            let detail = row.derived_detail.unwrap_or_default();
            if kind == crate::reading::DERIVATION {
                description = Some(Description::from_stored(text, model, detail));
            } else {
                transcript = Some(Transcript {
                    text,
                    model,
                    detail,
                });
            }
        }
        let (transcription, reading) = match row.job_kind.as_deref() {
            Some(READ) => (None, row.job_status),
            _ => (row.job_status, None),
        };
        // Only what this server wrote is in there.
        let meta: Meta = serde_json::from_value(row.meta).unwrap_or_default();
        entries.push(Entry {
            id: row.id,
            kind: row.kind,
            occurred_at: row.occurred_at,
            recorded_at: row.recorded_at,
            // A document says what was last written in it.
            body: row.document.or(row.body),
            changed_at: row.changed_at,
            parent_id: row.parent_id,
            scope: row.scope,
            link: meta.link,
            span: meta.span,
            blob,
            transcript,
            transcription,
            description,
            reading,
        });
    }
    Ok(entries)
}

/// The scopes the owner's entries are in now, in alphabetical order.
pub async fn scopes(db: &PgPool, owner_id: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT newest.body AS "name!"
           FROM (
               SELECT DISTINCT ON (parent_id) body FROM entries
               WHERE owner_id = $1 AND kind = 'scope'
               ORDER BY parent_id, occurred_at DESC, id DESC
           ) newest
           WHERE newest.body IS NOT NULL
           ORDER BY 1"#,
        owner_id
    )
    .fetch_all(db)
    .await
}

/// What an account keeps and what was spent on it.
#[derive(Debug, Serialize, ToSchema)]
pub struct Usage {
    /// The size of the files kept, in bytes. A file used by several
    /// entries counts once.
    pub bytes: i64,
    /// How many pictures were added.
    pub pictures: i64,
    /// How many voice notes were added, those said about an entry too.
    pub recordings: i64,
    /// How many notes were written, those written about an entry too.
    pub notes: i64,
    /// The tokens spent reading pictures, as the apps that had them read
    /// reported. A reading that was replaced by a newer one still counts.
    pub tokens: i64,
    /// `tokens` divided by the days since the first entry, today included.
    pub tokens_per_day: i64,
    /// When the first entry reached the server. Absent before there is one.
    #[serde(with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
}

/// Adds up what the owner's account keeps and what was spent on it.
pub async fn usage(db: &PgPool, owner_id: Uuid) -> Result<Usage, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT
               (SELECT COALESCE(SUM(b.bytes), 0)::bigint FROM blobs b
                WHERE b.hash IN (SELECT blob_hash FROM entries WHERE owner_id = $1)) AS "bytes!",
               COUNT(*) FILTER (WHERE kind = 'image') AS "pictures!",
               COUNT(*) FILTER (WHERE kind = 'voice') AS "recordings!",
               COUNT(*) FILTER (WHERE kind = 'text') AS "notes!",
               (SELECT COALESCE(SUM((d.detail->>'tokens')::bigint), 0)::bigint
                FROM derivations d JOIN entries e ON e.id = d.entry_id
                WHERE e.owner_id = $1) AS "tokens!",
               MIN(recorded_at) AS since,
               GREATEST(1, CEIL(EXTRACT(EPOCH FROM now() - MIN(recorded_at)) / 86400))::bigint
                   AS days
           FROM entries WHERE owner_id = $1"#,
        owner_id
    )
    .fetch_one(db)
    .await?;
    Ok(Usage {
        bytes: row.bytes,
        pictures: row.pictures,
        recordings: row.recordings,
        notes: row.notes,
        tokens: row.tokens,
        // No entry yet: no day to divide by, and nothing spent.
        tokens_per_day: row.tokens / row.days.unwrap_or(1),
        since: row.since,
    })
}

/// One page of the timeline.
#[derive(Debug, Serialize, ToSchema)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Pass this back as `before` to get the next, older page. Absent on the
    /// last page.
    pub next: Option<String>,
}

/// The timeline of `owner_id`, newest first, `limit` entries at a time.
/// With `search` (made by `search_query`), only the entries that match.
pub async fn timeline(
    db: &PgPool,
    owner_id: Uuid,
    before: Option<Cursor>,
    search: Option<&str>,
    scope: Option<&str>,
    limit: i64,
) -> Result<Page, sqlx::Error> {
    // One more than asked for, to learn whether there is a next page.
    let mut entries = fetch(db, owner_id, None, before, search, scope, limit + 1).await?;
    let next = if entries.len() as i64 > limit {
        entries.truncate(limit as usize);
        entries.last().map(|last| {
            Cursor {
                occurred_at: last.occurred_at,
                id: last.id,
            }
            .to_text()
        })
    } else {
        None
    };
    Ok(Page { entries, next })
}

/// What came of trying to create an entry.
#[derive(Debug)]
pub enum Created {
    New(Entry),
    /// The very same entry was sent before; nothing changed.
    AlreadyThere(Entry),
    /// The id belongs to a different entry.
    IdTaken,
    /// The file it refers to was never stored, or none was named.
    UnknownBlob,
    /// The file is not of a type this kind of entry takes.
    WrongBlobType,
    /// A text entry with nothing typed.
    EmptyText,
    /// The entry it annotates is not one of the owner's.
    UnknownParent,
    /// A link with no address or one that is not on the web, or an address
    /// given to an entry that is not a link.
    BadLink,
    /// A stretch of nothing: no entry it is about, or an end before its
    /// start.
    BadSpan,
    UnsupportedKind,
}

/// Creates an entry for `owner_id`. A voice entry also gets its
/// transcription queued.
pub async fn create(db: &PgPool, owner_id: Uuid, new: &NewEntry) -> Result<Created, sqlx::Error> {
    // Text of nothing but spaces is no text. The name of a scope is kept
    // without the spaces around it, so that one name is one scope.
    let body = new.body.as_deref().filter(|text| !text.trim().is_empty());
    let body = match new.kind.as_str() {
        SCOPE => body.map(str::trim),
        // What a document says is not the entry's: it is kept apart, where
        // it can change.
        DOCUMENT => None,
        _ => body,
    };
    let mime = match &new.blob_hash {
        Some(hash) => match blob_mime(db, hash).await? {
            Some(mime) => Some(mime),
            None => return Ok(Created::UnknownBlob),
        },
        None => None,
    };
    match (new.kind.as_str(), mime.as_deref()) {
        (VOICE | IMAGE, None) => return Ok(Created::UnknownBlob),
        (VOICE, Some(mime)) if mime != FLAC => return Ok(Created::WrongBlobType),
        (IMAGE, Some(mime)) if !mime.starts_with("image/") => return Ok(Created::WrongBlobType),
        (TEXT, Some(_)) => return Ok(Created::WrongBlobType),
        (TEXT, None) if body.is_none() => return Ok(Created::EmptyText),
        (SCOPE, Some(_)) => return Ok(Created::WrongBlobType),
        // A mark is about an entry, or it is about nothing.
        (SCOPE, None) if new.parent_id.is_none() => return Ok(Created::UnknownParent),
        (LINK | DOCUMENT, Some(_)) => return Ok(Created::WrongBlobType),
        (VOICE | IMAGE | TEXT | SCOPE | LINK | DOCUMENT, _) => {}
        _ => return Ok(Created::UnsupportedKind),
    }
    // A link is its address, and only a link has one. What is known of
    // where it leads is kept without the spaces around it, or not at all.
    let tidy = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let link = match (new.kind.as_str(), &new.link) {
        (LINK, Some(link)) => {
            let url = link.url.trim();
            let on_the_web = ["http://", "https://"]
                .iter()
                .any(|start| url.len() > start.len() && url.starts_with(start));
            if !on_the_web || url.len() > LONGEST_ADDRESS || url.contains(char::is_whitespace) {
                return Ok(Created::BadLink);
            }
            Some(Link {
                url: url.to_owned(),
                title: tidy(&link.title),
                author: tidy(&link.author),
            })
        }
        (LINK, None) | (_, Some(_)) => return Ok(Created::BadLink),
        (_, None) => None,
    };
    if let Some(span) = new.span {
        let backwards = span.to_ms.is_some_and(|to| to <= span.from_ms);
        if new.parent_id.is_none() || backwards {
            return Ok(Created::BadSpan);
        }
    }
    let meta = serde_json::to_value(Meta {
        link,
        span: new.span,
    })
    .expect("a link and a span are plain values");
    if let Some(parent_id) = new.parent_id {
        let known = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM entries WHERE id = $1 AND owner_id = $2) AS "known!""#,
            parent_id,
            owner_id
        )
        .fetch_one(db)
        .await?;
        if !known {
            return Ok(Created::UnknownParent);
        }
    }

    // The entry and its job are created together or not at all.
    let mut transaction = db.begin().await?;
    let inserted = sqlx::query!(
        "INSERT INTO entries (id, owner_id, occurred_at, kind, blob_hash, body, parent_id, meta)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (id) DO NOTHING",
        new.id,
        owner_id,
        new.occurred_at,
        new.kind,
        new.blob_hash,
        body,
        new.parent_id,
        meta
    )
    .execute(&mut *transaction)
    .await?
    .rows_affected()
        == 1;
    let job = match new.kind.as_str() {
        VOICE => Some(TRANSCRIBE),
        IMAGE if new.read != Some(false) => Some(READ),
        _ => None,
    };
    if let (true, Some(job)) = (inserted, job) {
        sqlx::query!(
            "INSERT INTO jobs (entry_id, kind) VALUES ($1, $2)",
            new.id,
            job
        )
        .execute(&mut *transaction)
        .await?;
    }
    if inserted && new.kind == DOCUMENT {
        sqlx::query!(
            "INSERT INTO documents (entry_id, body) VALUES ($1, $2)",
            new.id,
            new.body.as_deref().unwrap_or_default()
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;

    // If nothing was inserted, the id was already in use. By this very
    // entry, sent again, or by another one?
    let same = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM entries
               WHERE id = $1 AND owner_id = $2 AND occurred_at = $3 AND kind = $4
                 AND blob_hash IS NOT DISTINCT FROM $5
                 AND body IS NOT DISTINCT FROM $6
                 AND parent_id IS NOT DISTINCT FROM $7
                 AND meta = $8
           ) AS "same!""#,
        new.id,
        owner_id,
        new.occurred_at,
        new.kind,
        new.blob_hash,
        body,
        new.parent_id,
        meta
    )
    .fetch_one(db)
    .await?;
    if !same {
        return Ok(Created::IdTaken);
    }
    let entry = fetch(db, owner_id, Some(new.id), None, None, None, 1)
        .await?
        .remove(0);
    Ok(if inserted {
        Created::New(entry)
    } else {
        Created::AlreadyThere(entry)
    })
}

/// Makes a document of `owner_id` say `body`, and gives it back as it is
/// then; nothing if the owner has no such document. What it said before
/// is kept, at most once a day, unless it said nothing.
pub async fn write_document(
    db: &PgPool,
    owner_id: Uuid,
    id: Uuid,
    body: &str,
) -> Result<Option<Entry>, sqlx::Error> {
    // Read and written together, so that two saves at once cannot both
    // take the other's text for what it said before.
    let mut transaction = db.begin().await?;
    let before = sqlx::query!(
        "SELECT d.body, d.updated_at FROM documents d
         JOIN entries e ON e.id = d.entry_id
         WHERE d.entry_id = $1 AND e.owner_id = $2
         FOR UPDATE OF d",
        id,
        owner_id
    )
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(before) = before else {
        return Ok(None);
    };
    if before.body != body {
        sqlx::query!(
            "INSERT INTO document_versions (entry_id, body, written_at)
             SELECT $1, $2, $3
             WHERE btrim($2) <> ''
               AND NOT EXISTS (
                   SELECT 1 FROM document_versions
                   WHERE entry_id = $1 AND kept_at > now() - interval '1 day'
               )",
            id,
            before.body,
            before.updated_at
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query!(
            "UPDATE documents SET body = $2, updated_at = now() WHERE entry_id = $1",
            id,
            body
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    Ok(fetch(db, owner_id, Some(id), None, None, None, 1)
        .await?
        .pop())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_survives_being_written_as_text() {
        let cursor = Cursor {
            occurred_at: OffsetDateTime::from_unix_timestamp_nanos(1_800_000_000_123_456_000)
                .unwrap(),
            id: Uuid::parse_str("019b0000-0000-7000-8000-000000000001").unwrap(),
        };

        assert_eq!(
            cursor.to_text(),
            "1800000000123456000.019b0000-0000-7000-8000-000000000001"
        );
        assert_eq!(Cursor::from_text(&cursor.to_text()), Some(cursor));
    }

    #[test]
    fn a_search_asks_for_every_word_and_lets_each_be_a_beginning() {
        assert_eq!(search_query("coffee"), Some("'coffee':*".to_string()));
        assert_eq!(
            search_query("  Olá,  mundo! "),
            Some("'Olá':* & 'mundo':*".to_string())
        );
        // What would be an operator or a quote to the database is dropped.
        assert_eq!(
            search_query("a & !b | (c) 'd' e:* <-> f\\"),
            Some("'a':* & 'b':* & 'c':* & 'd':* & 'e':* & 'f':*".to_string())
        );
        assert_eq!(search_query("2026"), Some("'2026':*".to_string()));
    }

    #[test]
    fn a_search_with_no_words_in_it_is_no_search() {
        for typed in ["", "   ", "&|!", ":*", "'"] {
            assert_eq!(search_query(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn a_very_long_search_looks_for_its_first_words_only() {
        let typed = (1..=40)
            .map(|n| format!("w{n}"))
            .collect::<Vec<_>>()
            .join(" ");

        let query = search_query(&typed).unwrap();

        assert_eq!(query.matches(":*").count(), 16);
        assert!(query.starts_with("'w1':* & 'w2':*"));
        assert!(query.ends_with("'w16':*"));
    }

    #[test]
    fn text_that_is_not_a_cursor_is_refused() {
        for text in [
            "",
            "1800000000",
            "abc.019b0000-0000-7000-8000-000000000001",
            "1800000000.not-an-id",
            ".",
            // A time too far away to exist.
            "170141183460469231731687303715884105727.019b0000-0000-7000-8000-000000000001",
        ] {
            assert_eq!(Cursor::from_text(text), None, "{text:?}");
        }
    }
}
