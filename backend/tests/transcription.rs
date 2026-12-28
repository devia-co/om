//! The background worker that turns recordings into transcripts, against a
//! real Postgres. The transcriber and the file store are stand-ins: what is
//! tested here is the bookkeeping around them.

mod common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use common::*;
use om_backend::{
    blobs::{BlobError, BlobStore},
    transcription::{self, MAX_ATTEMPTS, Segment, TranscribeError, Transcriber, Transcript},
};
use serde_json::{Value, json};
use sqlx::Row;

const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A file store that holds its files in memory.
#[derive(Default)]
struct Shelf(HashMap<String, Bytes>);

impl Shelf {
    fn with(hash: &str, bytes: &'static [u8]) -> Shelf {
        Shelf(HashMap::from([(
            hash.to_string(),
            Bytes::from_static(bytes),
        )]))
    }
}

#[async_trait]
impl BlobStore for Shelf {
    async fn put(&self, _hash: &str, _bytes: Bytes) -> Result<(), BlobError> {
        unreachable!("the worker only reads")
    }

    async fn get(&self, hash: &str) -> Result<Bytes, BlobError> {
        Ok(self.0[hash].clone())
    }
}

/// A transcriber that hears the same two sentences in every recording, and
/// remembers which recordings it was given.
#[derive(Default)]
struct Listener {
    given: Mutex<Vec<Bytes>>,
}

#[async_trait]
impl Transcriber for Listener {
    fn model(&self) -> &str {
        "listener-1"
    }

    async fn transcribe(&self, recording: Bytes) -> Result<Transcript, TranscribeError> {
        self.given.lock().unwrap().push(recording);
        Ok(Transcript {
            text: "Olá. Second sentence.".to_string(),
            language: Some("pt".to_string()),
            segments: vec![
                Segment {
                    start_ms: 0,
                    end_ms: 900,
                    text: "Olá.".to_string(),
                },
                Segment {
                    start_ms: 900,
                    end_ms: 2500,
                    text: "Second sentence.".to_string(),
                },
            ],
        })
    }
}

/// A transcriber that cannot make anything out.
struct Deaf;

#[async_trait]
impl Transcriber for Deaf {
    fn model(&self) -> &str {
        "deaf-1"
    }

    async fn transcribe(&self, _recording: Bytes) -> Result<Transcript, TranscribeError> {
        Err(TranscribeError("nothing but noise".to_string()))
    }
}

/// A voice entry whose recording is `hash`, waiting to be transcribed.
/// Returns the entry's id.
async fn voice_entry_waiting(database: &Database, owner_id: &str, hash: &str) -> String {
    database.add_blob(hash).await;
    let entry_id = database
        .add_entry(owner_id, "voice", Some(hash), None)
        .await
        .unwrap();
    queue(database, &entry_id).await;
    entry_id
}

async fn queue(database: &Database, entry_id: &str) {
    sqlx::query("INSERT INTO jobs (entry_id, kind) VALUES ($1::uuid, 'transcribe')")
        .bind(entry_id)
        .execute(&database.app)
        .await
        .unwrap();
}

/// The job of an entry as (status, attempts, last error).
async fn job(database: &Database, entry_id: &str) -> (String, i32, Option<String>) {
    let row =
        sqlx::query("SELECT status, attempts, last_error FROM jobs WHERE entry_id = $1::uuid")
            .bind(entry_id)
            .fetch_one(&database.app)
            .await
            .unwrap();
    (row.get(0), row.get(1), row.get(2))
}

async fn set_job(database: &Database, entry_id: &str, status: &str, attempts: i32) {
    sqlx::query("UPDATE jobs SET status = $2, attempts = $3 WHERE entry_id = $1::uuid")
        .bind(entry_id)
        .bind(status)
        .bind(attempts)
        .execute(&database.app)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_waiting_recording_becomes_a_transcript() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let shelf = Shelf::with(HASH_A, b"the recording");
    let listener = Listener::default();

    let worked = transcription::work_once(&database.app, &shelf, &listener)
        .await
        .unwrap();

    assert!(worked);
    assert_eq!(
        *listener.given.lock().unwrap(),
        vec![Bytes::from_static(b"the recording")]
    );
    let row = sqlx::query(
        "SELECT kind, model, content, detail FROM derivations WHERE entry_id = $1::uuid",
    )
    .bind(&entry_id)
    .fetch_one(&database.app)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>(0), "transcript");
    assert_eq!(row.get::<String, _>(1), "listener-1");
    assert_eq!(row.get::<String, _>(2), "Olá. Second sentence.");
    assert_eq!(
        row.get::<Value, _>(3),
        json!({
            "language": "pt",
            "segments": [
                {"start_ms": 0, "end_ms": 900, "text": "Olá."},
                {"start_ms": 900, "end_ms": 2500, "text": "Second sentence."},
            ],
        })
    );
    assert_eq!(
        job(&database, &entry_id).await,
        ("done".to_string(), 1, None)
    );
}

#[tokio::test]
async fn with_nothing_waiting_there_is_nothing_to_do() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let shelf = Shelf::with(HASH_A, b"the recording");
    let listener = Listener::default();
    assert!(
        transcription::work_once(&database.app, &shelf, &listener)
            .await
            .unwrap()
    );

    let worked = transcription::work_once(&database.app, &shelf, &listener)
        .await
        .unwrap();

    assert!(!worked);
    assert_eq!(listener.given.lock().unwrap().len(), 1);
    assert_eq!(count(&database.app, "derivations").await, 1);
    assert_eq!(job(&database, &entry_id).await.0, "done");
}

#[tokio::test]
async fn the_oldest_waiting_recording_goes_first() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let first = voice_entry_waiting(&database, &owner, HASH_A).await;
    let second = voice_entry_waiting(&database, &owner, HASH_B).await;
    let mut shelf = Shelf::with(HASH_A, b"first");
    shelf
        .0
        .insert(HASH_B.to_string(), Bytes::from_static(b"second"));
    let listener = Listener::default();

    transcription::work_once(&database.app, &shelf, &listener)
        .await
        .unwrap();

    assert_eq!(job(&database, &first).await.0, "done");
    assert_eq!(job(&database, &second).await.0, "waiting");
    assert_eq!(
        *listener.given.lock().unwrap(),
        vec![Bytes::from_static(b"first")]
    );
}

#[tokio::test]
async fn a_recording_that_cannot_be_transcribed_is_tried_three_times_then_fails() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let shelf = Shelf::with(HASH_A, b"static");
    let reason = Some("transcribing: nothing but noise".to_string());

    for attempt in 1..MAX_ATTEMPTS {
        assert!(
            transcription::work_once(&database.app, &shelf, &Deaf)
                .await
                .unwrap()
        );
        assert_eq!(
            job(&database, &entry_id).await,
            ("waiting".to_string(), attempt, reason.clone())
        );
    }
    assert!(
        transcription::work_once(&database.app, &shelf, &Deaf)
            .await
            .unwrap()
    );

    assert_eq!(
        job(&database, &entry_id).await,
        ("failed".to_string(), MAX_ATTEMPTS, reason)
    );
    assert_eq!(count(&database.app, "derivations").await, 0);
    // A failed job is left alone.
    assert!(
        !transcription::work_once(&database.app, &shelf, &Deaf)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_success_after_a_failure_clears_the_reason() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let shelf = Shelf::with(HASH_A, b"the recording");
    transcription::work_once(&database.app, &shelf, &Deaf)
        .await
        .unwrap();

    transcription::work_once(&database.app, &shelf, &Listener::default())
        .await
        .unwrap();

    assert_eq!(
        job(&database, &entry_id).await,
        ("done".to_string(), 2, None)
    );
}

#[tokio::test]
async fn a_recording_that_cannot_be_read_counts_as_a_failed_attempt() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let listener = Listener::default();

    transcription::work_once(&database.app, &BrokenStore, &listener)
        .await
        .unwrap();

    assert_eq!(
        job(&database, &entry_id).await,
        (
            "waiting".to_string(),
            1,
            Some("reading the recording: the store is down".to_string())
        )
    );
    assert!(listener.given.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_entry_without_a_recording_fails_with_that_reason() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = database
        .add_entry(&owner, "text", None, None)
        .await
        .unwrap();
    queue(&database, &entry_id).await;

    transcription::work_once(&database.app, &Shelf::default(), &Listener::default())
        .await
        .unwrap();

    assert_eq!(
        job(&database, &entry_id).await,
        (
            "waiting".to_string(),
            1,
            Some("the entry has no recording".to_string())
        )
    );
}

#[tokio::test]
async fn jobs_interrupted_by_a_restart_wait_again_or_fail_on_their_last_attempt() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let interrupted = voice_entry_waiting(&database, &owner, HASH_A).await;
    set_job(&database, &interrupted, "running", 1).await;
    let exhausted = voice_entry_waiting(&database, &owner, HASH_B).await;
    set_job(&database, &exhausted, "running", MAX_ATTEMPTS).await;
    let untouched = database
        .add_entry(&owner, "voice", Some(HASH_A), None)
        .await
        .unwrap();
    queue(&database, &untouched).await;
    set_job(&database, &untouched, "done", 1).await;

    let recovered = transcription::recover(&database.app).await.unwrap();

    let stopped = Some("the server stopped while this was running".to_string());
    assert_eq!(recovered, 2);
    assert_eq!(
        job(&database, &interrupted).await,
        ("waiting".to_string(), 1, stopped.clone())
    );
    assert_eq!(
        job(&database, &exhausted).await,
        ("failed".to_string(), MAX_ATTEMPTS, stopped)
    );
    assert_eq!(
        job(&database, &untouched).await,
        ("done".to_string(), 1, None)
    );
}

#[tokio::test]
async fn the_worker_picks_up_interrupted_and_new_jobs_until_told_to_stop() {
    let database = Database::start().await;
    let owner = database.add_owner().await;
    let interrupted = voice_entry_waiting(&database, &owner, HASH_A).await;
    set_job(&database, &interrupted, "running", 1).await;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let mut shelf = Shelf::with(HASH_A, b"first");
    shelf
        .0
        .insert(HASH_B.to_string(), Bytes::from_static(b"second"));
    let worker = tokio::spawn(transcription::run(
        database.app.clone(),
        Arc::new(shelf),
        Arc::new(Listener::default()),
        Duration::from_millis(20),
        async {
            stopped.await.unwrap();
        },
    ));

    // One that arrives while the worker is already idle.
    wait_until_done(&database, &interrupted).await;
    let later = voice_entry_waiting(&database, &owner, HASH_B).await;
    wait_until_done(&database, &later).await;
    stop.send(()).unwrap();
    worker.await.unwrap();

    assert_eq!(job(&database, &interrupted).await.1, 2);
    assert_eq!(count(&database.app, "derivations").await, 2);
}

#[tokio::test]
async fn the_worker_can_be_stopped_while_it_is_transcribing() {
    /// A transcriber that never finishes.
    struct Stuck;

    #[async_trait]
    impl Transcriber for Stuck {
        fn model(&self) -> &str {
            unreachable!("it never produces a transcript")
        }

        async fn transcribe(&self, _recording: Bytes) -> Result<Transcript, TranscribeError> {
            std::future::pending().await
        }
    }

    let database = Database::start().await;
    let owner = database.add_owner().await;
    let entry_id = voice_entry_waiting(&database, &owner, HASH_A).await;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(transcription::run(
        database.app.clone(),
        Arc::new(Shelf::with(HASH_A, b"endless")),
        Arc::new(Stuck),
        Duration::from_millis(20),
        async {
            stopped.await.unwrap();
        },
    ));
    while job(&database, &entry_id).await.0 != "running" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    stop.send(()).unwrap();
    worker.await.unwrap();

    // Left as running: the next start recovers it.
    assert_eq!(
        job(&database, &entry_id).await,
        ("running".to_string(), 1, None)
    );
}

#[tokio::test]
async fn the_worker_survives_a_database_that_is_down() {
    let database = Database::start().await;
    let down = database.server.connect_as("om_app", "app").await;
    down.close().await;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(transcription::run(
        down,
        Arc::new(Shelf::default()),
        Arc::new(Listener::default()),
        Duration::from_millis(5),
        async {
            stopped.await.unwrap();
        },
    ));

    // Long enough for several failed rounds.
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(!worker.is_finished());
    stop.send(()).unwrap();
    worker.await.unwrap();
}

async fn wait_until_done(database: &Database, entry_id: &str) {
    while job(database, entry_id).await.0 != "done" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
