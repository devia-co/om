//! The reader that asks Claude what a picture shows (ADR 0058).
//!
//! The picture is made upright and small enough to be seen whole, sent with
//! one request, and the answer comes back in a fixed shape: prose, the
//! diagram if there is one, and what could not be made out.

use std::io::Cursor;

use anthropic::{
    Client,
    types::beta::messages::{
        BetaBase64ImageSourceMediaType, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam,
        BetaImageBlockParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig,
        MessageCreateParams,
    },
};
use async_trait::async_trait;
use bytes::Bytes;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, imageops::FilterType};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::reading::{Diagram, Label, Link, PictureReader, ReadError, Reading, Shape};

/// The longest side, and the most 28-pixel squares, that the model sees a
/// picture at. A larger picture would be shrunk on arrival, and the
/// positions in the answer would then be in a size nobody here knows.
const LONGEST_SIDE: u32 = 2576;
const MOST_SQUARES: u32 = 4784;
const SQUARE: u32 = 28;

/// Room for the answer: a crowded whiteboard is a long list of positions.
const MOST_TOKENS: i64 = 32_000;

const TASK: &str = "\
You are given one picture from a person's private log: a photograph, a screenshot, or a \
photographed or exported drawing. Write down what it shows so that it can be found by its \
words later and, when it is a diagram, drawn again in the same arrangement.

description: everything the picture shows, in plain prose, in the language of the picture's \
own words (English if it has none). Copy words exactly as written, abbreviations and \
mistakes included. For a diagram, say what it is about and walk through its parts and how \
they connect.

is_diagram: true when the picture is mainly boxes, lines and words drawn to explain \
something (a whiteboard sketch, an architecture drawing, a flow chart). False for ordinary \
photographs and for screenshots of applications. When false, leave shapes, links and texts \
empty.

For a diagram, list every shape, every line and every loose word. Positions are whole \
pixels in the picture as given, measured from its top left corner. Keep the arrangement \
true to the picture: this is what lets it be drawn again as the person remembers it. A \
shape that contains other shapes is a group. A link's route starts where the line starts \
and lists every corner or bend up to where it ends. Colours are #rrggbb, or empty when the \
ink is the ordinary one.

doubts: anything you could not read or were unsure of, one item each. Do not guess \
silently: if a word is illegible, write [illegible] in its place and say so here.";

/// What the model is asked to return. Kept apart from what is stored, so
/// that either can change without the other.
#[derive(Debug, Deserialize, JsonSchema)]
struct Seen {
    /// Everything the picture shows, in prose.
    description: String,
    /// Whether the picture is mainly a diagram.
    is_diagram: bool,
    /// Boxes and other outlines, groups first.
    shapes: Vec<SeenShape>,
    /// Lines and arrows.
    links: Vec<SeenLink>,
    /// Words outside any shape and not on a line.
    texts: Vec<SeenText>,
    /// What could not be read, or is uncertain.
    doubts: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SeenShape {
    /// A short name, unique in this answer, for links to refer to.
    id: String,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    /// One of: rectangle, rounded, ellipse, diamond, cylinder.
    outline: String,
    /// The words inside, line by line, exactly as written.
    lines: Vec<String>,
    /// Whether it contains other shapes.
    group: bool,
    /// Whether its border is dashed.
    dashed: bool,
    /// Colour inside as #rrggbb, or empty.
    fill: String,
    /// Border colour as #rrggbb, or empty for ordinary ink.
    stroke: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SeenLink {
    /// The id of the shape it leaves, or empty.
    from: String,
    /// The id of the shape it reaches, or empty.
    to: String,
    /// Every point it passes through, start to end.
    route: Vec<SeenPoint>,
    /// Arrowheads: one of none, end, start, both.
    arrow: String,
    dashed: bool,
    /// Words written on the line, or empty.
    text: String,
    /// Colour as #rrggbb, or empty for ordinary ink.
    stroke: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SeenPoint {
    x: i32,
    y: i32,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SeenText {
    /// The middle of the words.
    x: i32,
    y: i32,
    text: String,
    /// Colour as #rrggbb, or empty for ordinary ink.
    colour: String,
}

fn stated(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

impl Seen {
    /// As a reading, with positions measured against `size`.
    fn reading(self, size: (u32, u32)) -> Reading {
        let diagram = self.is_diagram.then(|| Diagram {
            size: [size.0 as f32, size.1 as f32],
            shapes: self
                .shapes
                .into_iter()
                .map(|shape| Shape {
                    id: shape.id,
                    at: [
                        shape.left as f32,
                        shape.top as f32,
                        shape.right as f32,
                        shape.bottom as f32,
                    ],
                    outline: shape.outline,
                    lines: shape.lines,
                    group: shape.group,
                    dashed: shape.dashed,
                    fill: stated(shape.fill),
                    stroke: stated(shape.stroke),
                })
                .collect(),
            links: self
                .links
                .into_iter()
                .map(|link| Link {
                    from: stated(link.from),
                    to: stated(link.to),
                    route: link
                        .route
                        .into_iter()
                        .map(|point| [point.x as f32, point.y as f32])
                        .collect(),
                    arrow: link.arrow,
                    dashed: link.dashed,
                    text: stated(link.text),
                    stroke: stated(link.stroke),
                })
                .collect(),
            texts: self
                .texts
                .into_iter()
                .map(|text| Label {
                    at: [text.x as f32, text.y as f32],
                    text: text.text,
                    colour: stated(text.colour),
                })
                .collect(),
        });
        Reading {
            description: self.description,
            diagram,
            doubts: self.doubts,
        }
    }
}

/// The size a picture of `width` by `height` is shown to the model at: the
/// largest of the same proportions within both limits.
pub fn size_seen(width: u32, height: u32) -> (u32, u32) {
    fitted(width, height, LONGEST_SIDE, MOST_SQUARES)
}

/// The largest size of the proportions of `width` by `height` whose sides,
/// rounded up to whole squares, are at most `longest`, and which covers at
/// most `most` squares.
pub fn fitted(width: u32, height: u32, longest: u32, most: u32) -> (u32, u32) {
    let squares = |side: u32| side.div_ceil(SQUARE);
    let fits = |w: u32, h: u32| {
        squares(w) * SQUARE <= longest
            && squares(h) * SQUARE <= longest
            && squares(w) * squares(h) <= most
    };
    if fits(width, height) {
        return (width, height);
    }
    if height > width {
        let (h, w) = fitted(height, width, longest, most);
        return (w, h);
    }
    let other = |w: u32| {
        let exact = f64::from(w) * f64::from(height) / f64::from(width);
        (exact.round_ties_even() as u32).max(1)
    };
    // `low` always fits and `high` never does.
    let (mut low, mut high) = (1, width);
    while low + 1 < high {
        let middle = (low + high) / 2;
        if fits(middle, other(middle)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low, other(low))
}

/// A picture ready to be sent: upright, and no larger than the model sees.
pub struct Prepared {
    pub bytes: Vec<u8>,
    pub png: bool,
    pub size: (u32, u32),
}

/// Makes `picture`, of the type `mime`, ready to be sent.
pub fn prepare(picture: &[u8], mime: &str) -> Result<Prepared, ReadError> {
    let format = match mime {
        "image/jpeg" => ImageFormat::Jpeg,
        "image/png" => ImageFormat::Png,
        "image/webp" => ImageFormat::WebP,
        other => {
            return Err(ReadError(format!(
                "a picture of type {other} cannot be read yet"
            )));
        }
    };
    let broken = |error: image::ImageError| ReadError(format!("the picture is damaged: {error}"));
    let mut decoder = ImageReader::with_format(Cursor::new(picture), format)
        .into_decoder()
        .map_err(broken)?;
    // A phone stores a photograph as the sensor saw it, with a note saying
    // which way is up. Positions only make sense on the upright picture.
    let upright = decoder.orientation().map_err(broken)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
    image.apply_orientation(upright);

    let size = size_seen(image.width(), image.height());
    if size != (image.width(), image.height()) {
        image = image.resize_exact(size.0, size.1, FilterType::Lanczos3);
    }
    // A drawing exported as PNG keeps its sharp edges; anything else goes
    // as JPEG, which keeps a photograph small.
    let png = format == ImageFormat::Png;
    let mut bytes = Vec::new();
    if png {
        image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .expect("writing a PNG into memory");
    } else {
        DynamicImage::from(image.into_rgb8())
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg)
            .expect("writing a JPEG into memory");
    }
    Ok(Prepared { bytes, png, size })
}

/// Claude, reading pictures.
pub struct Claude {
    client: Client,
    model: String,
}

impl Claude {
    pub fn new(client: Client, model: impl Into<String>) -> Claude {
        Claude {
            client,
            model: model.into(),
        }
    }
}

#[async_trait]
impl PictureReader for Claude {
    fn model(&self) -> &str {
        &self.model
    }

    async fn read(&self, picture: Bytes, mime: &str) -> Result<Reading, ReadError> {
        let prepared = prepare(&picture, mime)?;
        let (width, height) = prepared.size;
        let media = if prepared.png {
            BetaBase64ImageSourceMediaType::Png
        } else {
            BetaBase64ImageSourceMediaType::Jpeg
        };
        let question = BetaMessageParam::user([
            BetaImageBlockParam::from_bytes(prepared.bytes, media).into(),
            BetaContentBlockParam::text(format!(
                "The picture is {width} pixels wide and {height} pixels high."
            )),
        ]);
        let params = MessageCreateParams::new(self.model.as_str(), [question], MOST_TOKENS)
            .system(TASK)
            .output_config(
                BetaOutputConfig::new()
                    .effort(BetaEffortLevel::High)
                    .format(BetaJsonOutputFormat::for_type::<Seen>()),
            )
            // If the model declines a picture, another model is asked.
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default);

        // The answer is received as it is written. A long one sent in one
        // piece at the end could outlast the connection.
        let asking = |error: String| ReadError(format!("asking {}: {error}", self.model));
        let reply = self
            .client
            .beta()
            .messages()
            .create_stream(params)
            .accumulate()
            .await
            .map_err(|error| asking(error.to_string()))?
            .final_message()
            .await
            .map_err(|error| asking(error.to_string()))?;
        let seen: Seen = reply
            .parse_output()
            .map_err(|error| ReadError(format!("{} gave no usable answer: {error}", self.model)))?;
        Ok(seen.reading(prepared.size))
    }
}
