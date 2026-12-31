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
    /// What a picture shows, in the newest reading of it.
    #[serde(default)]
    pub description: Option<Description>,
    /// `waiting`, `running`, `done` or `failed`, for a picture.
    #[serde(default)]
    pub reading: Option<String>,
}

/// How long after a picture reached the server its reading is worth
/// waiting for. A server with no reader leaves pictures waiting for good,
/// and nobody should keep asking about those.
const A_READING_IS_AWAITED_FOR: i64 = 10 * 60 * 1000;

impl Entry {
    /// Whether text derived from this entry is on its way, at the moment
    /// `now`: worth asking the server again shortly.
    pub fn is_awaited(&self, now: i64) -> bool {
        let under_way =
            |state: &Option<String>| matches!(state.as_deref(), Some("waiting" | "running"));
        under_way(&self.transcription)
            || (under_way(&self.reading) && now - self.recorded_at < A_READING_IS_AWAITED_FOR)
    }
}

/// What a picture shows, and what wrote it down.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Description {
    /// Everything the picture shows, in prose.
    pub text: String,
    pub model: String,
    /// The picture as a diagram, when it is one.
    #[serde(default)]
    pub diagram: Option<Diagram>,
    /// What the reader could not make out, or was unsure of.
    #[serde(default)]
    pub doubts: Vec<String>,
}

/// A diagram as data: what was drawn and where, enough to draw it again in
/// the same arrangement. Positions are in its own units, from the top left.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
#[serde(from = "wire::Diagram")]
pub struct Diagram {
    pub width: f32,
    pub height: f32,
    /// In the order to draw them: what lies behind comes first.
    pub shapes: Vec<Shape>,
    pub links: Vec<Link>,
    /// Words that stand on their own.
    pub texts: Vec<Label>,
}

/// One outline in a diagram and the words inside it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Shape {
    pub id: String,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// `rectangle`, `rounded`, `ellipse`, `diamond` or `cylinder`.
    pub outline: String,
    pub lines: Vec<String>,
    /// Whether it holds other shapes: its words then sit at its top left.
    pub group: bool,
    pub dashed: bool,
    /// Colours are red, green and blue in one number, `0xRRGGBB`; none
    /// means the usual.
    pub fill: Option<u32>,
    pub stroke: Option<u32>,
}

/// One line or arrow in a diagram.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Link {
    pub from: Option<String>,
    pub to: Option<String>,
    /// The points it passes through, start to end.
    pub route: Vec<Point>,
    /// Where it has arrowheads: `none`, `end`, `start` or `both`.
    pub arrow: String,
    pub dashed: bool,
    pub text: Option<String>,
    pub stroke: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Words on their own in a diagram, placed by their middle.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Label {
    pub at: Point,
    pub text: String,
    pub colour: Option<u32>,
}

/// The diagram as the server writes it, with positions as lists of numbers.
mod wire {
    use serde::Deserialize;

    use super::Point;

    #[derive(Deserialize)]
    pub struct Diagram {
        size: [f32; 2],
        #[serde(default)]
        shapes: Vec<Shape>,
        #[serde(default)]
        links: Vec<Link>,
        #[serde(default)]
        texts: Vec<Label>,
    }

    #[derive(Deserialize)]
    struct Shape {
        id: String,
        at: [f32; 4],
        outline: String,
        #[serde(default)]
        lines: Vec<String>,
        #[serde(default)]
        group: bool,
        #[serde(default)]
        dashed: bool,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
    }

    #[derive(Deserialize)]
    struct Link {
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
        route: Vec<[f32; 2]>,
        arrow: String,
        #[serde(default)]
        dashed: bool,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
    }

    #[derive(Deserialize)]
    struct Label {
        at: [f32; 2],
        text: String,
        #[serde(default)]
        colour: Option<String>,
    }

    fn point(at: [f32; 2]) -> Point {
        Point { x: at[0], y: at[1] }
    }

    /// A colour the server writes as `#rrggbb`, as one number. Anything
    /// else is no colour, and what is drawn takes the usual one.
    fn colour(written: Option<String>) -> Option<u32> {
        let digits = written.as_deref()?.strip_prefix('#')?;
        let plain = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        plain.then(|| u32::from_str_radix(digits, 16).expect("six hexadecimal digits"))
    }

    impl From<Diagram> for super::Diagram {
        fn from(diagram: Diagram) -> Self {
            super::Diagram {
                width: diagram.size[0],
                height: diagram.size[1],
                shapes: diagram
                    .shapes
                    .into_iter()
                    .map(|shape| super::Shape {
                        id: shape.id,
                        left: shape.at[0],
                        top: shape.at[1],
                        right: shape.at[2],
                        bottom: shape.at[3],
                        outline: shape.outline,
                        lines: shape.lines,
                        group: shape.group,
                        dashed: shape.dashed,
                        fill: colour(shape.fill),
                        stroke: colour(shape.stroke),
                    })
                    .collect(),
                links: diagram
                    .links
                    .into_iter()
                    .map(|link| super::Link {
                        from: link.from,
                        to: link.to,
                        route: link.route.into_iter().map(point).collect(),
                        arrow: link.arrow,
                        dashed: link.dashed,
                        text: link.text,
                        stroke: colour(link.stroke),
                    })
                    .collect(),
                texts: diagram
                    .texts
                    .into_iter()
                    .map(|label| super::Label {
                        at: point(label.at),
                        text: label.text,
                        colour: colour(label.colour),
                    })
                    .collect(),
            }
        }
    }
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
