//! Reading what a picture shows, in the background (ADR 0057).
//!
//! Creating an image entry adds a `read` job. The worker in [`jobs`] hands
//! the picture to a [`PictureReader`] and stores what comes back as the
//! entry's `description`: prose, and, when the picture is a diagram, the
//! diagram itself as data, with every box and line where it was drawn.

use std::{future::Future, ops::Deref, sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    blobs::BlobStore,
    jobs::{self, Derived, Deriver},
};

/// What a reader saw in a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Everything the picture shows, in prose, with its words as written.
    pub description: String,
    /// The picture as a diagram, when it is one.
    pub diagram: Option<Diagram>,
    /// What the reader could not make out, or was unsure of.
    pub doubts: Vec<String>,
}

/// A diagram as data: what was drawn and where. Enough to draw it again in
/// the same arrangement, and to turn it into any diagram language later.
///
/// Every position is in the units of `size`, from the picture's top left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Diagram {
    /// The width and height that positions are measured against.
    pub size: [f32; 2],
    /// Boxes and other outlines, groups among them, in the order to draw
    /// them: what lies behind comes first.
    #[serde(default)]
    pub shapes: Vec<Shape>,
    /// Lines and arrows.
    #[serde(default)]
    pub links: Vec<Link>,
    /// Words that stand on their own, outside any shape.
    #[serde(default)]
    pub texts: Vec<Label>,
}

/// One outline in a diagram and the words inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Shape {
    /// A name for links to refer to; unique within the diagram.
    pub id: String,
    /// Left, top, right, bottom.
    pub at: [f32; 4],
    /// `rectangle`, `rounded`, `ellipse`, `diamond` or `cylinder`.
    #[serde(default = "rectangle")]
    pub outline: String,
    /// The words inside, line by line, as written.
    #[serde(default)]
    pub lines: Vec<String>,
    /// The colour of each of those lines, in the same order, as `#rrggbb`,
    /// with none for the usual ink. Empty when every line is the usual.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_colours: Vec<Option<String>>,
    /// Whether it holds other shapes: its words then sit at its top left.
    #[serde(default)]
    pub group: bool,
    /// Whether its border is a dashed line.
    #[serde(default)]
    pub dashed: bool,
    /// The colour inside, as `#rrggbb`, when it has one.
    #[serde(default)]
    pub fill: Option<String>,
    /// The colour of the border, as `#rrggbb`, when it is not the usual ink.
    #[serde(default)]
    pub stroke: Option<String>,
}

fn rectangle() -> String {
    "rectangle".to_string()
}

/// One line or arrow in a diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Link {
    /// The shape it leaves, when it leaves one.
    #[serde(default)]
    pub from: Option<String>,
    /// The shape it reaches, when it reaches one.
    #[serde(default)]
    pub to: Option<String>,
    /// The points it passes through, corners included, start to end.
    pub route: Vec<[f32; 2]>,
    /// Where it has arrowheads: `none`, `end`, `start` or `both`.
    #[serde(default = "end")]
    pub arrow: String,
    /// Whether it is a dashed line.
    #[serde(default)]
    pub dashed: bool,
    /// The words written on it, if any.
    #[serde(default)]
    pub text: Option<String>,
    /// The middle of those words, when the reader said where they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_at: Option<[f32; 2]>,
    /// The colour of the mark the words sit on, as `#rrggbb`, when they sit
    /// on one: a numbered disc on an arrow, say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_fill: Option<String>,
    /// Its colour, as `#rrggbb`, when it is not the usual ink.
    #[serde(default)]
    pub stroke: Option<String>,
}

fn end() -> String {
    "end".to_string()
}

/// Words on their own in a diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Label {
    /// The middle of the words.
    pub at: [f32; 2],
    /// How wide the words are in the picture, when the reader said.
    /// Readings kept before readers said it have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    pub text: String,
    /// The colour, as `#rrggbb`, when it is not the usual ink.
    #[serde(default)]
    pub colour: Option<String>,
}

impl Diagram {
    /// Every word in the diagram, a line each, in the order it is drawn.
    fn words(&self) -> Vec<&str> {
        let shapes = self.shapes.iter().flat_map(|shape| &shape.lines);
        let links = self.links.iter().filter_map(|link| link.text.as_ref());
        let texts = self.texts.iter().map(|label| &label.text);
        shapes
            .chain(links)
            .chain(texts)
            .map(String::as_str)
            .collect()
    }
}

/// How a description held up when the diagram drawn again from it was put
/// beside the picture and the two were compared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Check {
    /// Whether the two showed the same things in the same arrangement.
    pub matches: bool,
    /// What was found to differ, in the checker's words. Empty when they
    /// match.
    #[serde(default)]
    pub differences: Vec<String>,
    /// What compared them, such as the name of a model.
    pub model: String,
    /// How many times the picture was read again, with the differences
    /// found, before this description was kept.
    #[serde(default)]
    pub corrections: u32,
}

impl Reading {
    /// The text that search looks in: the prose, then every word of the
    /// diagram, so that a word on a box is found even if the prose left it
    /// out.
    pub fn searched(&self) -> String {
        let mut text = self.description.clone();
        for words in self.diagram.iter().flat_map(Diagram::words) {
            text.push('\n');
            text.push_str(words);
        }
        text
    }
}

/// Why a picture could not be read, as text for the job's record.
#[derive(Debug)]
pub struct ReadError(pub String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

/// Whatever looks at a picture and says what is in it. Tests use stand-ins;
/// the real one is a vision model behind an API.
#[async_trait]
pub trait PictureReader: Send + Sync {
    /// The name stored with every description this produces.
    fn model(&self) -> &str;

    /// Reads `picture`, exactly as it was uploaded, of the type `mime`.
    async fn read(&self, picture: Bytes, mime: &str) -> Result<Reading, ReadError>;
}

/// The kind of job, and of derivation, that reading a picture is.
pub const JOB: &str = "read";
pub const DERIVATION: &str = "description";

/// A reader, as the background worker sees it.
struct Reads<P>(P);

#[async_trait]
impl<T, P> Deriver for Reads<P>
where
    T: PictureReader + ?Sized,
    P: Deref<Target = T> + Send + Sync,
{
    fn job(&self) -> &'static str {
        JOB
    }

    fn derivation(&self) -> &'static str {
        DERIVATION
    }

    fn model(&self) -> String {
        self.0.model().to_string()
    }

    fn file(&self) -> &'static str {
        "picture"
    }

    async fn derive(&self, file: Bytes, mime: &str) -> Result<Derived, String> {
        match self.0.read(file, mime).await {
            Ok(reading) => Ok(Derived {
                content: reading.searched(),
                detail: serde_json::json!({
                    "description": reading.description,
                    "diagram": reading.diagram,
                    "doubts": reading.doubts,
                }),
            }),
            Err(error) => Err(format!("reading what it shows: {error}")),
        }
    }
}

/// Deals with readings that were in progress when the server last stopped.
/// Returns how many there were.
pub async fn recover(db: &PgPool) -> Result<u64, sqlx::Error> {
    jobs::recover(db, JOB).await
}

/// Reads the oldest waiting picture, if there is one. Says whether there
/// was one.
pub async fn work_once(
    db: &PgPool,
    blobs: &dyn BlobStore,
    reader: &dyn PictureReader,
) -> Result<bool, sqlx::Error> {
    jobs::work_once(db, blobs, &Reads(reader)).await
}

/// Reads waiting pictures until `stop` resolves, looking again every
/// `pause` when there are none.
pub async fn run(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    reader: Arc<dyn PictureReader>,
    pause: Duration,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    jobs::run(db, blobs, Arc::new(Reads(reader)), pause, stop).await
}

/// Keeps a reading made outside the server, by an app that asked a reader
/// of its own: stored like any other, and the picture no longer waits.
/// Sent again, it is stored again, and the newest is the one shown.
/// `check` is how the description held up when it was checked against the
/// picture, when the app did that.
/// Returns `false`, keeping nothing, when `owner_id` has no such picture.
pub async fn keep(
    db: &PgPool,
    owner_id: Uuid,
    entry_id: Uuid,
    model: &str,
    reading: &Reading,
    check: Option<&Check>,
    tokens: Option<u32>,
) -> Result<bool, sqlx::Error> {
    let mut detail = serde_json::json!({
        "description": reading.description,
        "diagram": reading.diagram,
        "doubts": reading.doubts,
    });
    if let Some(check) = check {
        detail["check"] = serde_json::json!(check);
    }
    // What the reading cost, kept with it so that it can be added up.
    if let Some(tokens) = tokens {
        detail["tokens"] = serde_json::json!(tokens);
    }
    // The derivation and the job's new status are saved together, as when
    // the server's own worker reads.
    let mut saving = db.begin().await?;
    let kept = sqlx::query!(
        "INSERT INTO derivations (entry_id, kind, model, content, detail)
         SELECT e.id, $3, $4, $5, $6 FROM entries e
         WHERE e.id = $1 AND e.owner_id = $2 AND e.kind = 'image'",
        entry_id,
        owner_id,
        DERIVATION,
        model,
        reading.searched(),
        detail
    )
    .execute(&mut *saving)
    .await?
    .rows_affected()
        == 1;
    if kept {
        sqlx::query!(
            "UPDATE jobs SET status = 'done', last_error = NULL, updated_at = now()
             WHERE entry_id = $1 AND kind = $2 AND status <> 'done'",
            entry_id,
            JOB
        )
        .execute(&mut *saving)
        .await?;
    }
    saving.commit().await?;
    Ok(kept)
}

/// Asks for one picture to be read again, whether or not it was read
/// before. One that is already waiting is left as it is. Returns `false`
/// when `owner_id` has no such picture.
pub async fn read_again(db: &PgPool, owner_id: Uuid, entry_id: Uuid) -> Result<bool, sqlx::Error> {
    let known = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM entries
               WHERE id = $1 AND owner_id = $2 AND kind = 'image' AND blob_hash IS NOT NULL
           ) AS "known!""#,
        entry_id,
        owner_id
    )
    .fetch_one(db)
    .await?;
    if known {
        sqlx::query!(
            "INSERT INTO jobs (entry_id, kind)
             SELECT $1, $2
             WHERE NOT EXISTS (
                 SELECT 1 FROM jobs
                 WHERE entry_id = $1 AND kind = $2 AND status IN ('waiting', 'running')
             )",
            entry_id,
            JOB
        )
        .execute(db)
        .await?;
    }
    Ok(known)
}

/// Asks for every picture to be read again: those already read, to be read
/// afresh (by a better reader, say), and those never read. A picture that
/// is already waiting is left as it is. Returns how many were asked for.
pub async fn read_all_again(db: &PgPool) -> Result<u64, sqlx::Error> {
    let asked = sqlx::query!(
        "INSERT INTO jobs (entry_id, kind)
         SELECT e.id, $1 FROM entries e
         WHERE e.kind = 'image' AND e.blob_hash IS NOT NULL
           AND NOT EXISTS (
               SELECT 1 FROM jobs j
               WHERE j.entry_id = e.id AND j.kind = $1 AND j.status IN ('waiting', 'running')
           )",
        JOB
    )
    .execute(db)
    .await?;
    Ok(asked.rows_affected())
}
