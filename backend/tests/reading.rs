//! Reading pictures in the background, against a real Postgres. The reader
//! and the file store are stand-ins. The bookkeeping shared with
//! transcription is tested in `transcription.rs`; here, what is particular
//! to pictures.

mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use common::*;
use om_backend::{
    blobs::{BlobError, BlobStore},
    reading::{self, Diagram, Label, Link, PictureReader, ReadError, Reading, Shape},
};
use serde_json::{Value, json};
use sqlx::Row;

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\na whiteboard";

/// A file store with one picture in it, whatever the name asked for.
struct Wall;

#[async_trait]
impl BlobStore for Wall {
    async fn put(&self, _hash: &str, _bytes: Bytes) -> Result<(), BlobError> {
        unreachable!("the worker only reads")
    }

    async fn get(&self, _hash: &str) -> Result<Bytes, BlobError> {
        Ok(Bytes::from_static(PICTURE))
    }
}

fn two_boxes() -> Diagram {
    Diagram {
        size: [800.0, 600.0],
        shapes: vec![
            Shape {
                id: "app".to_string(),
                at: [40.0, 40.0, 240.0, 120.0],
                outline: "rectangle".to_string(),
                lines: vec!["App".to_string(), "on the phone".to_string()],
                line_colours: vec![None, Some("#0000cc".to_string())],
                group: false,
                dashed: false,
                fill: None,
                stroke: None,
            },
            Shape {
                id: "store".to_string(),
                at: [440.0, 40.0, 640.0, 120.0],
                outline: "cylinder".to_string(),
                lines: vec!["Store".to_string()],
                line_colours: vec![],
                group: false,
                dashed: true,
                fill: Some("#e7f3e8".to_string()),
                stroke: None,
            },
        ],
        links: vec![
            Link {
                from: Some("app".to_string()),
                to: Some("store".to_string()),
                route: vec![[240.0, 80.0], [440.0, 80.0]],
                arrow: "end".to_string(),
                dashed: false,
                text: Some("HTTPS".to_string()),
                text_at: Some([340.0, 70.0]),
                text_fill: Some("#202020".to_string()),
                stroke: None,
            },
            Link {
                from: None,
                to: None,
                route: vec![[0.0, 300.0], [800.0, 300.0]],
                arrow: "none".to_string(),
                dashed: true,
                text: None,
                text_at: None,
                text_fill: None,
                stroke: None,
            },
        ],
        texts: vec![Label {
            at: [400.0, 500.0],
            width: Some(90.0),
            text: "draft 2".to_string(),
            colour: None,
        }],
    }
}

/// A reader that sees the same sketch in every picture, and remembers what
/// it was given.
#[derive(Default)]
struct Looker {
    given: Mutex<Vec<(Bytes, String)>>,
}

#[async_trait]
impl PictureReader for Looker {
    fn model(&self) -> &str {
        "looker-1"
    }

    async fn read(&self, picture: Bytes, mime: &str) -> Result<Reading, ReadError> {
        self.given.lock().unwrap().push((picture, mime.to_string()));
        Ok(Reading {
            description: "A sketch: an app talks to a store.".to_string(),
            diagram: Some(two_boxes()),
            doubts: vec!["a word under the store is smudged".to_string()],
        })
    }
}

/// A reader that cannot see.
struct Blindfolded;

#[async_trait]
impl PictureReader for Blindfolded {
    fn model(&self) -> &str {
        "blindfolded-1"
    }

    async fn read(&self, _picture: Bytes, _mime: &str) -> Result<Reading, ReadError> {
        Err(ReadError("too dark".to_string()))
    }
}

/// An image entry with a picture of its own, and whether it waits to be read.
async fn picture_entry(database: &Database, owner_id: &str, hash: &str, waiting: bool) -> String {
    sqlx::query("INSERT INTO blobs (hash, mime, bytes) VALUES ($1, 'image/png', 20)")
        .bind(hash)
        .execute(&database.app)
        .await
        .unwrap();
    let entry_id = database
        .add_entry(owner_id, "image", Some(hash), None)
        .await
        .unwrap();
    if waiting {
        sqlx::query("INSERT INTO jobs (entry_id, kind) VALUES ($1::uuid, 'read')")
            .bind(&entry_id)
            .execute(&database.app)
            .await
            .unwrap();
    }
    entry_id
}

fn hash(letter: char) -> String {
    letter.to_string().repeat(64)
}

/// The jobs of an entry, oldest first, as (kind, status, last error).
async fn jobs(database: &Database, entry_id: &str) -> Vec<(String, String, Option<String>)> {
    sqlx::query(
        "SELECT kind, status, last_error FROM jobs WHERE entry_id = $1::uuid ORDER BY created_at, id",
    )
    .bind(entry_id)
    .fetch_all(&database.app)
    .await
    .unwrap()
    .iter()
    .map(|row| (row.get(0), row.get(1), row.get(2)))
    .collect()
}

#[tokio::test]
async fn a_waiting_picture_becomes_a_description() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry = picture_entry(&database, &owner, &hash('e'), true).await;
    let looker = Looker::default();

    let worked = reading::work_once(&database.app, &Wall, &looker)
        .await
        .unwrap();

    assert!(worked);
    // The reader got the file as it was stored, and its type.
    assert_eq!(
        *looker.given.lock().unwrap(),
        [(Bytes::from_static(PICTURE), "image/png".to_string())]
    );
    let stored = sqlx::query("SELECT kind, model, content, detail FROM derivations")
        .fetch_one(&database.app)
        .await
        .unwrap();
    assert_eq!(stored.get::<String, _>(0), "description");
    assert_eq!(stored.get::<String, _>(1), "looker-1");
    // What search looks in: the prose, then every word in the diagram.
    assert_eq!(
        stored.get::<String, _>(2),
        "A sketch: an app talks to a store.\nApp\non the phone\nStore\nHTTPS\ndraft 2"
    );
    let detail: Value = stored.get(3);
    assert_eq!(detail["description"], "A sketch: an app talks to a store.");
    assert_eq!(
        detail["doubts"],
        json!(["a word under the store is smudged"])
    );
    // The diagram is kept whole: read back, it is the one the reader gave.
    let kept: Diagram = serde_json::from_value(detail["diagram"].clone()).unwrap();
    assert_eq!(kept, two_boxes());
    assert_eq!(
        jobs(&database, &entry).await,
        [("read".to_string(), "done".to_string(), None)]
    );

    // Nothing is left to do.
    assert!(
        !reading::work_once(&database.app, &Wall, &looker)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_picture_that_is_not_a_diagram_has_only_its_description() {
    struct Plain;
    #[async_trait]
    impl PictureReader for Plain {
        fn model(&self) -> &str {
            "plain-1"
        }
        async fn read(&self, _picture: Bytes, _mime: &str) -> Result<Reading, ReadError> {
            Ok(Reading {
                description: "A cat on a sofa.".to_string(),
                diagram: None,
                doubts: Vec::new(),
            })
        }
    }
    let database = Database::start().await;
    let owner = database.add_owner().await;
    picture_entry(&database, &owner, &hash('e'), true).await;

    reading::work_once(&database.app, &Wall, &Plain)
        .await
        .unwrap();

    let stored = sqlx::query("SELECT content, detail FROM derivations")
        .fetch_one(&database.app)
        .await
        .unwrap();
    assert_eq!(stored.get::<String, _>(0), "A cat on a sofa.");
    assert_eq!(
        stored.get::<Value, _>(1),
        json!({ "description": "A cat on a sofa.", "diagram": null, "doubts": [] })
    );
}

#[tokio::test]
async fn a_picture_that_cannot_be_read_says_why_and_leaves_recordings_alone() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry = picture_entry(&database, &owner, &hash('e'), true).await;
    // A recording waiting to be transcribed is not a reader's business.
    database.add_blob(HASH_A).await;
    let voice = database
        .add_entry(&owner, "voice", Some(HASH_A), None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO jobs (entry_id, kind) VALUES ($1::uuid, 'transcribe')")
        .bind(&voice)
        .execute(&database.app)
        .await
        .unwrap();

    assert!(
        reading::work_once(&database.app, &Wall, &Blindfolded)
            .await
            .unwrap()
    );

    assert_eq!(
        jobs(&database, &entry).await,
        [(
            "read".to_string(),
            "waiting".to_string(),
            Some("reading what it shows: too dark".to_string())
        )]
    );
    assert_eq!(count(&database.app, "derivations").await, 0);
    assert_eq!(
        jobs(&database, &voice).await,
        [("transcribe".to_string(), "waiting".to_string(), None)]
    );
}

#[tokio::test]
async fn an_entry_whose_picture_is_gone_says_so() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry = database
        .add_entry(&owner, "image", None, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO jobs (entry_id, kind) VALUES ($1::uuid, 'read')")
        .bind(&entry)
        .execute(&database.app)
        .await
        .unwrap();

    reading::work_once(&database.app, &Wall, &Looker::default())
        .await
        .unwrap();

    assert_eq!(
        jobs(&database, &entry).await[0].2.as_deref(),
        Some("the entry has no picture")
    );
}

#[tokio::test]
async fn a_reading_cut_short_by_a_restart_waits_again() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry = picture_entry(&database, &owner, &hash('e'), true).await;
    sqlx::query("UPDATE jobs SET status = 'running', attempts = 1")
        .execute(&database.app)
        .await
        .unwrap();

    assert_eq!(reading::recover(&database.app).await.unwrap(), 1);

    assert_eq!(jobs(&database, &entry).await[0].1, "waiting");
}

#[tokio::test]
async fn every_picture_can_be_asked_to_be_read_again() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let read_before = picture_entry(&database, &owner, &hash('e'), true).await;
    let never_read = picture_entry(&database, &owner, &hash('b'), false).await;
    let already_waiting = picture_entry(&database, &owner, &hash('c'), true).await;
    let being_read = picture_entry(&database, &owner, &hash('d'), true).await;
    sqlx::query("UPDATE jobs SET status = 'done' WHERE entry_id = $1::uuid")
        .bind(&read_before)
        .execute(&database.app)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET status = 'running' WHERE entry_id = $1::uuid")
        .bind(&being_read)
        .execute(&database.app)
        .await
        .unwrap();
    // Neither a recording nor an image entry without a picture is asked for.
    let voice = database.record_voice_entry().await;
    let empty = database
        .add_entry(&owner, "image", None, None)
        .await
        .unwrap();

    assert_eq!(reading::read_all_again(&database.app).await.unwrap(), 2);

    let statuses = |all: Vec<(String, String, Option<String>)>| -> Vec<String> {
        all.into_iter().map(|job| job.1).collect()
    };
    assert_eq!(
        statuses(jobs(&database, &read_before).await),
        ["done", "waiting"]
    );
    assert_eq!(statuses(jobs(&database, &never_read).await), ["waiting"]);
    assert_eq!(
        statuses(jobs(&database, &already_waiting).await),
        ["waiting"]
    );
    assert_eq!(statuses(jobs(&database, &being_read).await), ["running"]);
    assert!(jobs(&database, &voice).await.is_empty());
    assert!(jobs(&database, &empty).await.is_empty());

    // Asking twice in a row asks for nothing more.
    assert_eq!(reading::read_all_again(&database.app).await.unwrap(), 0);
}

#[tokio::test]
async fn the_worker_reads_pictures_until_told_to_stop() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry = picture_entry(&database, &owner, &hash('e'), true).await;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();

    let worker = tokio::spawn(reading::run(
        database.app.clone(),
        Arc::new(Wall),
        Arc::new(Looker::default()),
        Duration::from_millis(10),
        async move {
            let _ = stopped.await;
        },
    ));
    for _ in 0..500 {
        if jobs(&database, &entry).await[0].1 == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    stop.send(()).unwrap();
    worker.await.unwrap();

    assert_eq!(jobs(&database, &entry).await[0].1, "done");
}

#[test]
fn a_diagram_read_from_little_takes_the_usual_for_the_rest() {
    // A reader may leave out what is ordinary: a plain rectangle, an arrow
    // at the end, nothing dashed, no colours.
    let diagram: Diagram = serde_json::from_value(json!({
        "size": [100.0, 50.0],
        "shapes": [{ "id": "a", "at": [0.0, 0.0, 10.0, 10.0] }],
        "links": [{ "route": [[0.0, 0.0], [5.0, 5.0]] }],
    }))
    .unwrap();

    assert_eq!(diagram.shapes[0].outline, "rectangle");
    assert!(diagram.shapes[0].lines.is_empty());
    assert!(!diagram.shapes[0].group && !diagram.shapes[0].dashed);
    assert_eq!(diagram.links[0].arrow, "end");
    assert_eq!(
        (&diagram.links[0].from, &diagram.links[0].to),
        (&None, &None)
    );
    assert!(diagram.texts.is_empty());
}

#[test]
fn why_a_picture_was_not_read_is_plain_text() {
    let error: Box<dyn std::error::Error> = Box::new(ReadError("too dark".to_string()));
    assert_eq!(error.to_string(), "too dark");
}
