//! Having a picture read: what a reader is asked, and what is made of its
//! answer (ADR 0058). Starting a reader is each app's own business; this
//! is everything else, so that it is written once.

use serde::{Deserialize, Serialize};

/// What to give a reader of pictures besides the picture itself.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Asking {
    /// Who the reader is and how to do the work.
    pub instructions: String,
    /// The shape its answer must have, as a JSON Schema.
    pub schema: String,
}

const INSTRUCTIONS: &str = "\
You write down what a picture shows, exactly and completely, for a personal \
log whose owner will search it and look at it months later. The picture may \
be a photograph of a whiteboard or of a page, a screenshot, a drawn diagram, \
or anything else.

`description`: everything the picture shows, in prose, in the language of \
the words in the picture (English when there are none). Copy every word \
written in it exactly as written, abbreviations and mistakes included. Do \
not guess at what cannot be read, and do not add what is not there.

`is_diagram`: true when the picture is mainly a drawing of things and how \
they relate: boxes, arrows, labels. Then fill `shapes`, `links` and `texts` \
so that it can be drawn again where everything was; otherwise leave the \
three empty.

Positions are whole numbers from 0 to 1000: `x`, `left` and `right` in \
thousandths of the picture's width from its left edge, `y`, `top` and \
`bottom` in thousandths of its height from its top edge.

`shapes`: every outline, largest first, so that what lies behind comes \
first. `id` is a short name of your choosing, unique in the picture. \
`outline` is one of rectangle, rounded, ellipse, diamond, cylinder. `lines` \
are the lines of words inside it, as written, and `line_colours` the colour \
of each of those lines in the same order, as #rrggbb, empty for the usual \
black. `group` is true when it holds \
other shapes. `fill` and `stroke` are colours as #rrggbb when they are not \
the usual black on white, and empty otherwise.

`links`: every line or arrow. `from` and `to` are the ids of the shapes it \
joins, empty where it joins none. `route` is the points it passes through, \
start to end, corners included. `arrow` says where it has arrowheads: none, \
end, start or both. `text` is what is written along it, empty when nothing; \
`text_x` and `text_y` are the middle of those words. When the words sit on \
a disc or a patch of colour, as a numbered marker on an arrow does, \
`text_fill` is that colour as #rrggbb; it is empty when they sit on nothing.

`texts`: words that stand on their own, outside any shape and along no \
link, one item for each line of them. `left` and `right` are where the \
line begins and ends, and `y` is its middle.

`doubts`: each thing you could not make out or were unsure of, one per \
item. Empty when you are sure of everything.";

const SCHEMA: &str = r##"{
  "type": "object",
  "additionalProperties": false,
  "required": ["description", "is_diagram", "shapes", "links", "texts", "doubts"],
  "properties": {
    "description": {"type": "string"},
    "is_diagram": {"type": "boolean"},
    "shapes": {"type": "array", "items": {
      "type": "object",
      "additionalProperties": false,
      "required": ["id", "left", "top", "right", "bottom", "outline", "lines", "line_colours", "group", "dashed", "fill", "stroke"],
      "properties": {
        "id": {"type": "string"},
        "left": {"type": "integer"}, "top": {"type": "integer"},
        "right": {"type": "integer"}, "bottom": {"type": "integer"},
        "outline": {"type": "string", "enum": ["rectangle", "rounded", "ellipse", "diamond", "cylinder"]},
        "lines": {"type": "array", "items": {"type": "string"}},
        "line_colours": {"type": "array", "items": {"type": "string"}},
        "group": {"type": "boolean"},
        "dashed": {"type": "boolean"},
        "fill": {"type": "string"},
        "stroke": {"type": "string"}
      }
    }},
    "links": {"type": "array", "items": {
      "type": "object",
      "additionalProperties": false,
      "required": ["from", "to", "route", "arrow", "dashed", "text", "text_x", "text_y", "text_fill", "stroke"],
      "properties": {
        "from": {"type": "string"}, "to": {"type": "string"},
        "route": {"type": "array", "items": {
          "type": "object",
          "additionalProperties": false,
          "required": ["x", "y"],
          "properties": {"x": {"type": "integer"}, "y": {"type": "integer"}}
        }},
        "arrow": {"type": "string", "enum": ["none", "end", "start", "both"]},
        "dashed": {"type": "boolean"},
        "text": {"type": "string"},
        "text_x": {"type": "integer"}, "text_y": {"type": "integer"},
        "text_fill": {"type": "string"},
        "stroke": {"type": "string"}
      }
    }},
    "texts": {"type": "array", "items": {
      "type": "object",
      "additionalProperties": false,
      "required": ["left", "right", "y", "text", "colour"],
      "properties": {
        "left": {"type": "integer"}, "right": {"type": "integer"}, "y": {"type": "integer"},
        "text": {"type": "string"},
        "colour": {"type": "string"}
      }
    }},
    "doubts": {"type": "array", "items": {"type": "string"}}
  }
}"##;

/// What every reader is given.
#[uniffi::export]
pub fn asking() -> Asking {
    Asking {
        instructions: INSTRUCTIONS.to_string(),
        schema: SCHEMA.to_string(),
    }
}

/// What to ask about the picture kept in the file at `path`.
#[uniffi::export]
pub fn question(path: String) -> String {
    format!("Read the picture in the file {path} and write down what it shows.")
}

const CHECK_INSTRUCTIONS: &str = "\
You check a description of a diagram against the picture it was made from. \
You are given two pictures: the original, and a plain drawing that a \
program made from the description alone. Whatever the drawing lacks or has \
wrong, the description lacks or has wrong. Assume there are differences \
until you have looked for each thing and found it: a drawing made this way \
nearly always misses something.

Open both pictures. Then go through the original from top to bottom and \
left to right, and write `inventory`: one entry for every box, every arrow \
or line between things, every number or label on an arrow, every title, \
every loose line of words, and every entry of a legend or list. For each, \
`thing` says what it is by the words on it (for an arrow: from what to \
what, and its number or label if it has one), and `in_drawing` says what \
you found when you looked for that very thing in the drawing: `same`, \
`different` (say how in `note`), or `missing`. Do not write `same` without \
having found it. Then look through the drawing for anything the original \
does not have, and list each in `only_in_drawing`.

The drawing is always plainer than the original. These are not \
differences: typefaces, letter sizes, line thickness, exact shades, exact \
sizes, small shifts in position. Words that are cut short or hidden under \
something else in the drawing are differences only if they cannot be read \
at all.

These are differences: a thing that is in one picture and not in the \
other; words that differ, even by one letter; an arrow that joins other \
things or points the other way; a number or label on a different arrow, or \
missing from its arrow; a colour of another family; a thing that is \
clearly somewhere else relative to its neighbours, or inside another \
group.

`differences`: one short sentence for each entry that is `different` or \
`missing` and for each thing only in the drawing, saying what the original \
shows and what the drawing shows instead, naming things by the words on \
them so that they can be found. `same`: true only when there are none.";

const CHECK_SCHEMA: &str = r##"{
  "type": "object",
  "additionalProperties": false,
  "required": ["inventory", "only_in_drawing", "differences", "same"],
  "properties": {
    "inventory": {"type": "array", "items": {
      "type": "object",
      "additionalProperties": false,
      "required": ["thing", "in_drawing", "note"],
      "properties": {
        "thing": {"type": "string"},
        "in_drawing": {"type": "string", "enum": ["same", "different", "missing"]},
        "note": {"type": "string"}
      }
    }},
    "only_in_drawing": {"type": "array", "items": {"type": "string"}},
    "differences": {"type": "array", "items": {"type": "string"}},
    "same": {"type": "boolean"}
  }
}"##;

/// What a reader is given to check a description: it compares the picture
/// with the diagram drawn again from the description (ADR 0063).
#[uniffi::export]
pub fn checking() -> Asking {
    Asking {
        instructions: CHECK_INSTRUCTIONS.to_string(),
        schema: CHECK_SCHEMA.to_string(),
    }
}

/// What to ask about the picture kept in the file at `original` and the
/// drawing made from its description, kept at `drawn`.
#[uniffi::export]
pub fn comparison(original: String, drawn: String) -> String {
    format!(
        "Compare the original picture in the file {original} with the drawing made from its description in the file {drawn}."
    )
}

/// What to ask to have the picture at `path` read again, now that a check
/// found `differences` between it and what was drawn from the earlier
/// answer, which is kept in the file at `earlier`.
#[uniffi::export]
pub fn correction(path: String, earlier: String, differences: Vec<String>) -> String {
    let found: String = differences
        .iter()
        .map(|difference| format!("\n- {difference}"))
        .collect();
    format!(
        "Read the picture in the file {path} again and write down what it shows. \
         Your earlier answer is in the file {earlier}. A drawing made from it was \
         compared with the picture, and these differences were found:{found}\n\
         Put them right, look again at everything else, and give the whole answer anew."
    )
}

/// How many times a picture is read again with the differences a check
/// found, before the description is kept as it is, differences and all.
#[uniffi::export]
pub fn corrections_allowed() -> u32 {
    2
}

/// Whether to have the picture read again after a check found `found`,
/// `corrections` having been made already: only when there is something
/// to put right, and the allowance is not used up.
#[uniffi::export]
pub fn corrects(found: Verdict, corrections: u32) -> bool {
    !found.matches && !found.differences.is_empty() && corrections < corrections_allowed()
}

/// Why a reader that was started gave no answer, as far as it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Unread {
    /// Nobody is signed in to the reader on this device.
    NotSignedIn,
    /// The account's allowance is used up for now.
    OutOfAllowance,
    /// Anything else: it said nothing, or nothing this knows.
    Unknown,
}

/// What is made of what Claude Code printed, when that is no answer: it
/// says in words what stopped it, and those words are what is read here.
#[uniffi::export]
pub fn why_unread(said: String) -> Unread {
    let Ok(said) = serde_json::from_str::<serde_json::Value>(&said) else {
        return Unread::Unknown;
    };
    let words = said["result"].as_str().unwrap_or_default().to_lowercase();
    let has = |any: &[&str]| any.iter().any(|part| words.contains(part));
    if has(&[
        "not logged in",
        "/login",
        "invalid api key",
        "authentication",
    ]) {
        Unread::NotSignedIn
    } else if said["api_error_status"] == 429
        || has(&["usage limit", "limit reached", "rate limit"])
    {
        Unread::OutOfAllowance
    } else {
        Unread::Unknown
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Verdict {
    /// The drawing shows what the picture shows.
    pub matches: bool,
    pub differences: Vec<String>,
}

/// What is made of a checker's answer. Nothing when it is not in the shape
/// asked for. An answer that names differences does not match, whatever
/// else it says. The list it was made to write of everything it looked for
/// is there to make it look, and is not kept.
#[uniffi::export]
pub fn verdict(answer: String) -> Option<Verdict> {
    #[derive(Deserialize)]
    struct Found {
        same: bool,
        differences: Vec<String>,
    }
    let found: Found = serde_json::from_str(&answer).ok()?;
    let differences: Vec<String> = found.differences.into_iter().filter_map(some).collect();
    Some(Verdict {
        matches: found.same && differences.is_empty(),
        differences,
    })
}

/// The diagram to draw from a reader's answer about a picture `width` by
/// `height` pixels, in the shape the apps draw. Nothing when the answer is
/// not understood, or the picture is no diagram: then there is nothing to
/// check it by.
#[uniffi::export]
pub fn drawing(answer: String, width: u32, height: u32) -> Option<crate::entry::Diagram> {
    let diagram = understood(&answer, String::new(), width, height)?.diagram?;
    serde_json::from_value(serde_json::json!(diagram)).ok()
}

/// A reading as the server takes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub model: String,
    pub description: String,
    pub diagram: Option<Diagram>,
    pub doubts: Vec<String>,
    /// How it held up when checked against the picture, when it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<crate::entry::Check>,
    /// The tokens it cost, checking and correcting included, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u32>,
}

/// A diagram in the shape the server keeps: positions as lists of numbers,
/// in units of which the picture is 1000 wide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagram {
    pub size: [f32; 2],
    pub shapes: Vec<Shape>,
    pub links: Vec<Link>,
    pub texts: Vec<Label>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape {
    pub id: String,
    pub at: [f32; 4],
    pub outline: String,
    pub lines: Vec<String>,
    /// The colour of each line that is not the usual ink; empty when all
    /// are.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub line_colours: Vec<Option<String>>,
    pub group: bool,
    pub dashed: bool,
    pub fill: Option<String>,
    pub stroke: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub from: Option<String>,
    pub to: Option<String>,
    pub route: Vec<[f32; 2]>,
    pub arrow: String,
    pub dashed: bool,
    pub text: Option<String>,
    /// The middle of its words, when it has words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_at: Option<[f32; 2]>,
    /// The colour of the mark its words sit on, when they sit on one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_fill: Option<String>,
    pub stroke: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Label {
    pub at: [f32; 2],
    /// How wide the words are in the picture.
    pub width: f32,
    pub text: String,
    pub colour: Option<String>,
}

/// A reader's answer, in the shape the schema asks for.
#[derive(Deserialize)]
struct Seen {
    description: String,
    is_diagram: bool,
    shapes: Vec<SeenShape>,
    links: Vec<SeenLink>,
    texts: Vec<SeenText>,
    doubts: Vec<String>,
}

#[derive(Deserialize)]
struct SeenShape {
    id: String,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    outline: String,
    lines: Vec<String>,
    line_colours: Vec<String>,
    group: bool,
    dashed: bool,
    fill: String,
    stroke: String,
}

#[derive(Deserialize)]
struct SeenLink {
    from: String,
    to: String,
    route: Vec<SeenPoint>,
    arrow: String,
    dashed: bool,
    text: String,
    text_x: f32,
    text_y: f32,
    text_fill: String,
    stroke: String,
}

#[derive(Deserialize)]
struct SeenPoint {
    x: f32,
    y: f32,
}

#[derive(Deserialize)]
struct SeenText {
    left: f32,
    right: f32,
    y: f32,
    text: String,
    colour: String,
}

/// An empty text is how a reader says "none".
fn some(text: String) -> Option<String> {
    Some(text).filter(|text| !text.trim().is_empty())
}

/// What is made of a reader's answer about a picture `width` by `height`
/// pixels. Nothing when the answer is not in the shape asked for, or says
/// nothing at all.
///
/// The reader places things in thousandths of each side. A diagram is kept
/// in one unit for both directions, a thousandth of the width, so that it
/// is drawn again with the picture's proportions.
pub fn understood(answer: &str, model: String, width: u32, height: u32) -> Option<Reading> {
    let seen: Seen = serde_json::from_str(answer).ok()?;
    let description = some(seen.description)?;
    let tall = height.max(1) as f32 / width.max(1) as f32;
    let down = |y: f32| y * tall;
    let drawn = seen.is_diagram && !(seen.shapes.is_empty() && seen.links.is_empty());
    let diagram = drawn.then(|| Diagram {
        size: [1000.0, down(1000.0)],
        shapes: seen
            .shapes
            .into_iter()
            .map(|shape| Shape {
                id: shape.id,
                at: [shape.left, down(shape.top), shape.right, down(shape.bottom)],
                outline: shape.outline,
                lines: shape.lines,
                line_colours: Some(shape.line_colours.into_iter().map(some).collect())
                    .filter(|colours: &Vec<_>| colours.iter().any(Option::is_some))
                    .unwrap_or_default(),
                group: shape.group,
                dashed: shape.dashed,
                fill: some(shape.fill),
                stroke: some(shape.stroke),
            })
            .collect(),
        links: seen
            .links
            .into_iter()
            .map(|link| (some(link.text.clone()), link))
            .map(|(text, link)| Link {
                // Where its words are, and what they sit on, mean nothing
                // without words.
                text_at: text.is_some().then(|| [link.text_x, down(link.text_y)]),
                text_fill: text.as_ref().and_then(|_| some(link.text_fill)),
                from: some(link.from),
                to: some(link.to),
                route: link
                    .route
                    .into_iter()
                    .map(|point| [point.x, down(point.y)])
                    .collect(),
                arrow: link.arrow,
                dashed: link.dashed,
                text,
                stroke: some(link.stroke),
            })
            .collect(),
        texts: seen
            .texts
            .into_iter()
            .map(|label| Label {
                at: [(label.left + label.right) / 2.0, down(label.y)],
                width: (label.right - label.left).max(0.0),
                text: label.text,
                colour: some(label.colour),
            })
            .collect(),
    });
    Some(Reading {
        model,
        description,
        diagram,
        doubts: seen.doubts.into_iter().filter_map(some).collect(),
        check: None,
        tokens: None,
    })
}
