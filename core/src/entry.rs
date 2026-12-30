//! Entries as the server describes them.

use serde::{Deserialize, Serialize};

/// One fact in the log.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Entry {
    pub id: String,
    /// `voice`, `image` or `text`.
    pub kind: String,
    /// When it happened, as the client said, in milliseconds since 1970.
    #[serde(with = "moment")]
    pub occurred_at: i64,
    /// When it reached the server, in milliseconds since 1970.
    #[serde(with = "moment")]
    pub recorded_at: i64,
    /// Text typed by the person.
    #[serde(default)]
    pub body: Option<String>,
    /// The earlier entry this one is about.
    #[serde(default)]
    pub parent_id: Option<String>,
    /// Its recording or picture.
    pub blob: Option<Blob>,
    /// The newest transcript of a recording.
    pub transcript: Option<Transcript>,
    /// `waiting`, `running`, `done` or `failed`, for a recording.
    pub transcription: Option<String>,
}

/// A stored file.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Blob {
    /// The SHA-256 of its contents, in hexadecimal: also its address.
    pub hash: String,
    pub mime: String,
    pub bytes: i64,
    pub duration_ms: Option<i64>,
}

/// What a recording says, and what produced the text.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Transcript {
    pub text: String,
    pub model: String,
    /// The language the model heard, as a short code such as `pt`. Nothing
    /// when the model did not say.
    #[serde(default, rename = "detail", deserialize_with = "language")]
    pub language: Option<String>,
}

/// What the model reported besides the text differs from model to model.
/// Only the language is read, and a detail of another shape is no reason to
/// refuse the entry.
fn language<'de, D: serde::Deserializer<'de>>(detail: D) -> Result<Option<String>, D::Error> {
    let detail = serde_json::Value::deserialize(detail)?;
    let heard = detail.get("language").and_then(serde_json::Value::as_str);
    Ok(heard.map(str::to_string))
}

/// One page of the timeline, newest first.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Where the next, older page starts. `None` when this is the last.
    pub next: Option<String>,
}

/// An entry to create. The id is chosen by the client, so that sending the
/// same entry twice cannot make two.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Record)]
pub struct NewEntry {
    pub id: String,
    pub kind: String,
    #[serde(with = "moment")]
    pub occurred_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

/// A moment is milliseconds since 1970 here and in the apps, and text such
/// as `2026-12-29T15:00:00.25Z` for the server.
pub mod moment {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    /// The years that text can hold: 0 to 9999.
    const FIRST: i64 = -62_167_219_200_000;
    const LAST: i64 = 253_402_300_799_999;

    /// A moment outside the years 0 to 9999 is written as the nearest one
    /// inside: nothing real is out there, and this cannot fail.
    pub fn serialize<S: Serializer>(milliseconds: &i64, to: S) -> Result<S::Ok, S::Error> {
        let nanoseconds = i128::from((*milliseconds).clamp(FIRST, LAST)) * 1_000_000;
        let text = OffsetDateTime::from_unix_timestamp_nanos(nanoseconds)
            .expect("within the years 0 to 9999")
            .format(&Rfc3339)
            .expect("a year the format can write");
        to.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<i64, D::Error> {
        let text = String::deserialize(from)?;
        match OffsetDateTime::parse(&text, &Rfc3339) {
            Ok(moment) => Ok((moment.unix_timestamp_nanos() / 1_000_000) as i64),
            Err(_) => Err(D::Error::custom("not a moment")),
        }
    }
}
