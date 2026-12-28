//! Turning recordings into text, in the background (ADR 0011).
//!
//! Creating a voice entry adds a row to `jobs`. A worker takes waiting jobs
//! one at a time, oldest first, hands the recording to a [`Transcriber`] and
//! stores what comes back as a derivation of the entry. The entry itself is
//! never touched: a transcript can be thrown away and made again.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::blobs::BlobStore;

/// What a transcriber heard in a recording.
pub struct Transcript {
    /// Everything that was said.
    pub text: String,
    /// The language it was said in, as a short code such as `pt` or `en`,
    /// when the transcriber can tell.
    pub language: Option<String>,
    /// The same text in pieces, each with the time it was said, so that a
    /// search hit can open the recording at the right second.
    pub segments: Vec<Segment>,
}

/// A piece of a transcript and when it was said, counted from the start of
/// the recording.
#[derive(Serialize)]
pub struct Segment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Why a recording could not be transcribed, as text for the job's record.
#[derive(Debug)]
pub struct TranscribeError(pub String);

impl std::fmt::Display for TranscribeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TranscribeError {}

/// Whatever turns a recording into text. Tests use stand-ins; the first real
/// one runs a speech model on the server, and an API is expected to replace
/// it later.
#[async_trait]
pub trait Transcriber: Send + Sync {
    /// The name stored with every transcript this produces, so that it is
    /// known later which model wrote which text.
    fn model(&self) -> &str;

    /// Transcribes `recording`, a FLAC file exactly as it was uploaded.
    async fn transcribe(&self, recording: Bytes) -> Result<Transcript, TranscribeError>;
}

/// How many times a recording is tried before its job is marked as failed.
pub const MAX_ATTEMPTS: i32 = 3;

/// Deals with jobs that were being worked on when the server last stopped:
/// they go back to waiting, or to failed if that was their last attempt.
/// Returns how many there were.
///
/// Stopping counts as an attempt on purpose. A recording that makes the
/// server run out of memory would otherwise be retried for ever.
pub async fn recover(db: &PgPool) -> Result<u64, sqlx::Error> {
    let recovered = sqlx::query!(
        "UPDATE jobs
         SET status = CASE WHEN attempts >= $1 THEN 'failed' ELSE 'waiting' END,
             last_error = 'the server stopped while this was running',
             updated_at = now()
         WHERE kind = 'transcribe' AND status = 'running'",
        MAX_ATTEMPTS
    )
    .execute(db)
    .await?;
    Ok(recovered.rows_affected())
}

/// Works on the oldest waiting job, if there is one, and returns whether
/// there was. A job that fails goes back to waiting until it has been tried
/// [`MAX_ATTEMPTS`] times; the reason is kept in `last_error`.
///
/// An error from this function is the database failing, not the job.
pub async fn work_once(
    db: &PgPool,
    blobs: &dyn BlobStore,
    transcriber: &dyn Transcriber,
) -> Result<bool, sqlx::Error> {
    // Taking the job and marking it as running is one statement, so two
    // workers can never take the same job.
    let Some(job) = sqlx::query!(
        "UPDATE jobs
         SET status = 'running', attempts = attempts + 1, updated_at = now()
         WHERE id = (
             SELECT id FROM jobs
             WHERE kind = 'transcribe' AND status = 'waiting'
             ORDER BY created_at, id
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, entry_id"
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };

    match attempt(db, blobs, transcriber, job.entry_id).await? {
        Ok(transcript) => {
            let detail = serde_json::json!({
                "language": transcript.language,
                "segments": transcript.segments,
            });
            // The transcript and the job's new status are saved together:
            // a job is never done without its transcript.
            let mut saving = db.begin().await?;
            sqlx::query!(
                "INSERT INTO derivations (entry_id, kind, model, content, detail)
                 VALUES ($1, 'transcript', $2, $3, $4)",
                job.entry_id,
                transcriber.model(),
                transcript.text,
                detail
            )
            .execute(&mut *saving)
            .await?;
            sqlx::query!(
                "UPDATE jobs SET status = 'done', last_error = NULL, updated_at = now()
                 WHERE id = $1",
                job.id
            )
            .execute(&mut *saving)
            .await?;
            saving.commit().await?;
        }
        Err(reason) => {
            sqlx::query!(
                "UPDATE jobs
                 SET status = CASE WHEN attempts >= $2 THEN 'failed' ELSE 'waiting' END,
                     last_error = $3,
                     updated_at = now()
                 WHERE id = $1",
                job.id,
                MAX_ATTEMPTS,
                reason
            )
            .execute(db)
            .await?;
        }
    }
    Ok(true)
}

/// One try at transcribing the recording of an entry. The inner result is
/// the job's: a transcript, or the reason there is none.
async fn attempt(
    db: &PgPool,
    blobs: &dyn BlobStore,
    transcriber: &dyn Transcriber,
    entry_id: Uuid,
) -> Result<Result<Transcript, String>, sqlx::Error> {
    let hash = sqlx::query_scalar!("SELECT blob_hash FROM entries WHERE id = $1", entry_id)
        .fetch_one(db)
        .await?;
    let Some(hash) = hash else {
        return Ok(Err("the entry has no recording".to_string()));
    };
    let recording = match blobs.get(&hash).await {
        Ok(recording) => recording,
        Err(error) => return Ok(Err(format!("reading the recording: {error}"))),
    };
    match transcriber.transcribe(recording).await {
        Ok(transcript) => Ok(Ok(transcript)),
        Err(error) => Ok(Err(format!("transcribing: {error}"))),
    }
}

/// Works through the jobs until `stop` completes, looking again every
/// `pause` when there is nothing to do. Started once, beside the server.
///
/// If the database fails, the failure is logged and the worker tries again
/// after `pause`: it does not give up, because nothing would restart it.
pub async fn run(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    transcriber: Arc<dyn Transcriber>,
    pause: Duration,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    work_until(db, blobs, transcriber, pause, Box::pin(stop)).await
}

/// `run`, with the signal to stop in one fixed shape.
async fn work_until(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    transcriber: Arc<dyn Transcriber>,
    pause: Duration,
    mut stop: Pin<Box<dyn Future<Output = ()> + Send>>,
) {
    if let Err(error) = recover(&db).await {
        eprintln!("transcription: could not recover interrupted jobs: {error}");
    }
    loop {
        let worked = tokio::select! {
            _ = &mut stop => return,
            worked = work_once(&db, blobs.as_ref(), transcriber.as_ref()) => worked,
        };
        let busy = match worked {
            Ok(busy) => busy,
            Err(error) => {
                eprintln!("transcription: the database failed: {error}");
                false
            }
        };
        if !busy {
            tokio::select! {
                _ = &mut stop => return,
                _ = tokio::time::sleep(pause) => {}
            }
        }
    }
}
