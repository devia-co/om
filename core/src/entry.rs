//! Entries as the server describes them.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// One fact in the log.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Entry {
    pub id: Uuid,
    /// `voice`, `image` or `text`.
    pub kind: String,
    /// When it happened, as the client said.
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    /// When it reached the server.
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    /// Text typed by the person.
    #[serde(default)]
    pub body: Option<String>,
    /// The earlier entry this one is about.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    /// Its recording or picture.
    pub blob: Option<Blob>,
    /// The newest transcript of a recording.
    pub transcript: Option<Transcript>,
    /// `waiting`, `running`, `done` or `failed`, for a recording.
    pub transcription: Option<String>,
}

/// A stored file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Blob {
    /// The SHA-256 of its contents, in hexadecimal: also its address.
    pub hash: String,
    pub mime: String,
    pub bytes: i64,
    pub duration_ms: Option<i64>,
}

/// What a recording says, and what produced the text.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Transcript {
    pub text: String,
    pub model: String,
}

/// One page of the timeline, newest first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Where the next, older page starts. `None` when this is the last.
    pub next: Option<String>,
}

/// An entry to create. The id is chosen by the client, so that sending the
/// same entry twice cannot make two.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewEntry {
    pub id: Uuid,
    pub kind: String,
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
}
