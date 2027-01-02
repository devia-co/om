//! Entries as the server describes them.

use serde::{Deserialize, Serialize};

/// One fact in the log.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Entry {
    pub id: String,
    /// `voice`, `image` or `text`.
    pub kind: String,
    /// The scope the owner has put it in, if any (ADR 0061).
    #[serde(default)]
    pub scope: Option<String>,
    /// When it happened, as the client said, in milliseconds since 1970.
    #[serde(with = "moment")]
    pub occurred_at: i64,
    /// When it reached the server, in milliseconds since 1970.
    #[serde(with = "moment")]
    pub recorded_at: i64,
    /// Text typed by the person. For a `document`, what it says now.
    #[serde(default)]
    pub body: Option<String>,
    /// For a `document`: when what it says was last changed.
    #[serde(default, deserialize_with = "moment::maybe")]
    #[uniffi(default = None)]
    pub changed_at: Option<i64>,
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
    /// For a `link`: the address and what is known of what it leads to.
    #[serde(default)]
    #[uniffi(default = None)]
    pub link: Option<WebLink>,
    /// The stretch of the entry it is about that it is about, if it says.
    #[serde(default)]
    #[uniffi(default = None)]
    pub span: Option<Span>,
}

/// An address on the web and what is known of what it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct WebLink {
    pub url: String,
    /// What the page or video is called, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Who made it, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// A stretch of something that plays in time, such as a video, in
/// milliseconds from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Span {
    pub from_ms: u32,
    /// Where it ends. Nothing: a moment, not a stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ms: Option<u32>,
}

/// A video that a player can be asked for by its name alone.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Video {
    /// The video's name at YouTube: eleven letters, digits, `-` and `_`.
    pub id: String,
    /// Where the address says to start, in milliseconds.
    pub start_ms: u32,
}

/// The address as it is kept: without the spaces around it, and only if it
/// is one on the web.
#[uniffi::export]
pub fn web_address(text: String) -> Option<String> {
    let address = text.trim();
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    (!rest.is_empty() && !address.contains(char::is_whitespace)).then(|| address.to_string())
}

/// The address in what another app shared: the first word of it that is an
/// address on the web. Apps share an address alone, or among other words.
#[uniffi::export]
pub fn shared_address(text: String) -> Option<String> {
    text.split_whitespace()
        .find_map(|word| web_address(word.to_string()))
}

/// What a note says, on one line, for a row of the timeline: its lines
/// that say something, one after the other, without the signs Markdown
/// starts a line with. A note of many short lines is then no taller in
/// the timeline than any other entry (issue 121).
#[uniffi::export]
pub fn on_one_line(text: String) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(without_signs)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join(" ")
}

/// What a document is called: its first words, which are those of its
/// first line that says something, and no more than a line of a list can
/// show. Nothing while it says nothing: the app then says it is untitled.
#[uniffi::export]
pub fn document_title(text: String) -> Option<String> {
    /// As many letters as a title keeps.
    const LONGEST: usize = 60;
    // The first line decides, and only it: once it is emptied the document
    // is untitled again, and is not called by what comes further down. An
    // emptied line is written by the editor as a break.
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let line = without_signs(first);
    if line.is_empty() || matches!(line, "<br />" | "<br>" | "<br/>") {
        return None;
    }
    if line.chars().count() <= LONGEST {
        return Some(line.to_string());
    }
    // Cut between words where there are any, and say that it was cut.
    let kept: String = line.chars().take(LONGEST).collect();
    let kept = match kept.rfind(' ') {
        Some(at) => &kept[..at],
        None => &kept,
    };
    Some(format!("{}…", kept.trim_end()))
}

/// How long after the typing stops a document is saved, in milliseconds.
#[uniffi::export]
pub fn document_save_delay_ms() -> u32 {
    1_500
}

/// A line without what Markdown puts at its start: the signs of a
/// heading, a quote, a list, a numbered list or a box to tick. A fence
/// around code and a rule across the page say nothing.
fn without_signs(line: &str) -> &str {
    let mut rest = line.trim();
    let rule = rest.len() >= 3 && rest.chars().all(|sign| matches!(sign, '-' | '*' | '_'));
    if rule || rest.starts_with("```") {
        return "";
    }
    loop {
        let before = rest;
        let heading = rest.trim_start_matches('#');
        if heading.len() < rest.len() && (heading.is_empty() || heading.starts_with(' ')) {
            rest = heading.trim_start();
        }
        for sign in ["[ ]", "[x]", "[X]", ">", "-", "*", "+"] {
            match rest.strip_prefix(sign) {
                Some(after) if after.is_empty() || after.starts_with(' ') => {
                    rest = after.trim_start()
                }
                _ => {}
            }
        }
        let number = rest.trim_start_matches(|sign: char| sign.is_ascii_digit());
        let numbered = number
            .strip_prefix(". ")
            .or_else(|| number.strip_prefix(") "));
        if let Some(after) = numbered.filter(|_| number.len() < rest.len()) {
            rest = after.trim_start();
        }
        if rest == before {
            return rest;
        }
    }
}

/// The YouTube video an address leads to, if it leads to one. The forms an
/// address takes: `youtube.com/watch?v=…`, `youtu.be/…`, and
/// `youtube.com/shorts/…`, `/embed/…` and `/live/…`.
#[uniffi::export]
pub fn video(address: String) -> Option<Video> {
    let address = web_address(address)?;
    let rest = address.split_once("://")?.1;
    let (rest, _) = rest.split_once('#').unwrap_or((rest, ""));
    let (place, asked) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = place.split_once('/').unwrap_or((place, ""));
    let host = host.to_ascii_lowercase();
    let host = ["www.", "m.", "music."]
        .iter()
        .find_map(|start| host.strip_prefix(start))
        .unwrap_or(&host);
    let asked = |name: &str| {
        asked
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find_map(|(key, value)| (key == name).then_some(value))
    };
    let first = |path: &str| path.split('/').next().unwrap_or("").to_string();
    let id = match host {
        "youtu.be" => first(path),
        "youtube.com" | "youtube-nocookie.com" => match path.split_once('/') {
            Some(("shorts" | "embed" | "live", name)) => first(name),
            _ if path == "watch" => asked("v")?.to_string(),
            _ => return None,
        },
        _ => return None,
    };
    let named = id.len() == 11
        && id
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '-' || letter == '_');
    // `t=90`, `t=90s` and `start=90` are seconds; `t=1m30s` spells it out.
    let start = asked("t").or_else(|| asked("start")).map_or(0, seconds);
    named.then(|| Video {
        id,
        start_ms: start.saturating_mul(1000),
    })
}

/// `90`, `90s`, `1m30s` or `1h2m3s` as seconds. What is not a time is 0.
fn seconds(text: &str) -> u32 {
    let mut total: u32 = 0;
    let mut number: u32 = 0;
    for letter in text.chars() {
        match (letter.to_digit(10), letter) {
            (Some(digit), _) => number = number.saturating_mul(10).saturating_add(digit),
            (None, 'h') => (total, number) = (total.saturating_add(number.saturating_mul(3600)), 0),
            (None, 'm') => (total, number) = (total.saturating_add(number.saturating_mul(60)), 0),
            (None, 's') => (total, number) = (total.saturating_add(number), 0),
            _ => return 0,
        }
    }
    total.saturating_add(number)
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
    /// How the description held up when the diagram drawn again from it
    /// was compared with the picture. Nothing when nothing compared them.
    #[serde(default)]
    pub check: Option<Check>,
}

/// What an account keeps and what was spent on it, as the server adds
/// it up.
#[derive(Debug, Clone, PartialEq, Deserialize, uniffi::Record)]
pub struct Usage {
    /// The size of the files kept, in bytes.
    pub bytes: i64,
    /// How many pictures, voice notes and written notes were added.
    pub pictures: i64,
    pub recordings: i64,
    pub notes: i64,
    /// The tokens spent reading pictures, in all and for each day since
    /// the first entry.
    pub tokens: i64,
    pub tokens_per_day: i64,
    /// When the first entry reached the server, if there is one.
    #[serde(deserialize_with = "moment::maybe")]
    pub since: Option<i64>,
}

/// How a description held up when the diagram drawn again from it was put
/// beside the picture and the two were compared (ADR 0063).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct Check {
    /// Whether the two showed the same things in the same arrangement.
    pub matches: bool,
    /// What was found to differ, in the checker's words.
    #[serde(default)]
    pub differences: Vec<String>,
    /// What compared them.
    pub model: String,
    /// How many times the picture was read again, with the differences
    /// found, before this description was kept.
    #[serde(default)]
    pub corrections: u32,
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
    /// How tall the letters of words along a link are, in the diagram's
    /// units: the size most of its words have.
    pub text_size: f32,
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
    /// The colour of each line, in the same order, none for the usual;
    /// empty when every line is the usual.
    pub line_colours: Vec<Option<u32>>,
    /// Whether it holds other shapes: its words then sit at its top left.
    pub group: bool,
    pub dashed: bool,
    /// Colours are red, green and blue in one number, `0xRRGGBB`; none
    /// means the usual.
    pub fill: Option<u32>,
    pub stroke: Option<u32>,
    /// How tall its letters are, in the diagram's units, for its words to
    /// fit inside it.
    pub text_size: f32,
    /// Its fill is dark: words on it are written in white.
    pub light_words: bool,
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
    /// The middle of its words, when the reader said where they are;
    /// otherwise they go on the middle of the line.
    pub text_at: Option<Point>,
    /// The colour of the mark its words sit on, when they sit on one.
    pub text_fill: Option<u32>,
    /// That mark is dark: the words on it are written in white.
    pub light_text: bool,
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
    /// How tall its letters are, in the diagram's units.
    pub size: f32,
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
        line_colours: Vec<Option<String>>,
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
        text_at: Option<[f32; 2]>,
        #[serde(default)]
        text_fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
    }

    #[derive(Deserialize)]
    struct Label {
        at: [f32; 2],
        #[serde(default)]
        width: Option<f32>,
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

    /// A letter is about this wide, and a line of words about this tall,
    /// for letters one unit tall.
    const LETTER: f32 = 0.57;
    const LINE: f32 = 1.25;

    /// How wide `text` is with letters one unit tall.
    fn span(text: &str) -> f32 {
        text.chars().count().max(1) as f32 * LETTER
    }

    /// How tall letters can be for these lines to fit, with a little room
    /// to spare, in a box this wide and this tall.
    fn fitting(lines: &[String], wide: f32, high: f32) -> f32 {
        let longest = lines.iter().map(|line| span(line)).fold(LETTER, f32::max);
        let across = wide * 0.9 / longest;
        let down = high * 0.85 / (lines.len().max(1) as f32 * LINE);
        across.min(down).max(0.0)
    }

    /// Whether a colour is dark enough for white words to read on it: its
    /// brightness, as the eye weighs red, green and blue, is under half.
    fn dark(colour: Option<u32>) -> bool {
        colour.is_some_and(|colour| {
            let part = |shift: u32| (colour >> shift) & 0xff;
            299 * part(16) + 587 * part(8) + 114 * part(0) < 128_000
        })
    }

    /// The one in the middle, when they are put in order.
    fn middle(mut sizes: Vec<f32>) -> Option<f32> {
        sizes.sort_by(f32::total_cmp);
        sizes.get(sizes.len() / 2).copied()
    }

    impl From<Diagram> for super::Diagram {
        fn from(diagram: Diagram) -> Self {
            // The size most words have: what fits the boxes, or failing
            // boxes what the loose words measure, or failing both a size
            // that reads on a drawing this wide. Kept within what reads.
            let wide = diagram.size[0].max(1.0);
            let boxes = diagram
                .shapes
                .iter()
                .filter(|shape| !shape.group && !shape.lines.is_empty());
            let fits = boxes.map(|shape| {
                fitting(
                    &shape.lines,
                    shape.at[2] - shape.at[0],
                    shape.at[3] - shape.at[1],
                )
            });
            let measured = diagram
                .texts
                .iter()
                .filter_map(|label| Some(label.width? / span(&label.text)));
            let usual = middle(fits.collect())
                .or_else(|| middle(measured.collect()))
                .unwrap_or(wide / 50.0)
                .clamp(wide / 160.0, wide / 30.0);
            super::Diagram {
                text_size: usual,
                width: diagram.size[0],
                height: diagram.size[1],
                shapes: diagram
                    .shapes
                    .into_iter()
                    .map(|shape| {
                        // A group's words are a title at its top; a box's
                        // fill it, without towering over the others'.
                        let wide = shape.at[2] - shape.at[0];
                        let high = shape.at[3] - shape.at[1];
                        let text_size = if shape.group {
                            usual.min(fitting(&shape.lines, wide, f32::MAX))
                        } else {
                            fitting(&shape.lines, wide, high).min(usual * 1.2)
                        };
                        let fill = colour(shape.fill);
                        super::Shape {
                            id: shape.id,
                            left: shape.at[0],
                            top: shape.at[1],
                            right: shape.at[2],
                            bottom: shape.at[3],
                            outline: shape.outline,
                            lines: shape.lines,
                            line_colours: shape.line_colours.into_iter().map(colour).collect(),
                            group: shape.group,
                            dashed: shape.dashed,
                            light_words: dark(fill),
                            fill,
                            stroke: colour(shape.stroke),
                            text_size,
                        }
                    })
                    .collect(),
                links: diagram
                    .links
                    .into_iter()
                    .map(|mut link| (colour(link.text_fill.take()), link))
                    .map(|(text_fill, link)| super::Link {
                        text_at: link.text_at.map(point),
                        text_fill,
                        light_text: dark(text_fill),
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
                        // As wide as it was in the picture, when that is
                        // known; a heading may be larger than the rest.
                        size: label
                            .width
                            .map_or(usual, |width| (width / span(&label.text)).min(usual * 2.5)),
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub link: Option<WebLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub span: Option<Span>,
}

/// A moment is milliseconds since 1970 here and in the apps, and text such
/// as `2026-12-29T15:00:00.25Z` for the server.
pub mod moment {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    /// The years that text can hold: 0 to 9999.
    const FIRST: i64 = -62_167_219_200_000;
    const LAST: i64 = 253_402_300_799_999;

    /// A moment as text. One outside the years 0 to 9999 is written as
    /// the nearest one inside: nothing real is out there, and this cannot
    /// fail.
    pub fn written(milliseconds: i64) -> String {
        let nanoseconds = i128::from(milliseconds.clamp(FIRST, LAST)) * 1_000_000;
        OffsetDateTime::from_unix_timestamp_nanos(nanoseconds)
            .expect("within the years 0 to 9999")
            .format(&Rfc3339)
            .expect("a year the format can write")
    }

    pub fn serialize<S: Serializer>(milliseconds: &i64, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&written(*milliseconds))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<i64, D::Error> {
        let text = String::deserialize(from)?;
        read(&text)
    }

    /// As `deserialize`, for a moment that may be absent.
    pub fn maybe<'de, D: Deserializer<'de>>(from: D) -> Result<Option<i64>, D::Error> {
        let text = Option::<String>::deserialize(from)?;
        text.map(|text| read(&text)).transpose()
    }

    fn read<E: Error>(text: &str) -> Result<i64, E> {
        match OffsetDateTime::parse(text, &Rfc3339) {
            Ok(moment) => Ok((moment.unix_timestamp_nanos() / 1_000_000) as i64),
            Err(_) => Err(E::custom("not a moment")),
        }
    }
}
