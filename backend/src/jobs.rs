//! Work done in the background on an entry's file (ADR 0011).
//!
//! Creating an entry that has something to derive adds a row to `jobs`. A
//! worker takes waiting jobs of its kind one at a time, oldest first, hands
//! the file to a [`Deriver`] and stores what comes back as a derivation of
//! the entry. The entry itself is never touched: a derivation can be thrown
//! away and made again.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use sqlx::PgPool;
use uuid::Uuid;

use crate::blobs::BlobStore;

/// What was made from a file.
pub struct Derived {
    /// The text that is kept, shown and searched.
    pub content: String,
    /// Whatever else is known, in a shape that depends on the kind.
    pub detail: serde_json::Value,
}

/// Whatever makes a derivation from an entry's file: a transcript from a
/// recording, a description from a picture.
#[async_trait]
pub trait Deriver: Send + Sync {
    /// The kind of job this does, as written in `jobs.kind`.
    fn job(&self) -> &'static str;

    /// The kind of derivation it leaves, as written in `derivations.kind`.
    fn derivation(&self) -> &'static str;

    /// The name stored with every derivation this produces, so that it is
    /// known later which model wrote which text.
    fn model(&self) -> String;

    /// What the file is called when a job records what went wrong:
    /// "recording", "picture".
    fn file(&self) -> &'static str;

    /// Makes the derivation from `file`, exactly as it was uploaded, of the
    /// type `mime`. A failure is text for the job's record.
    async fn derive(&self, file: Bytes, mime: &str) -> Result<Derived, String>;
}

/// How many times a file is tried before its job is marked as failed.
pub const MAX_ATTEMPTS: i32 = 3;

/// Deals with jobs of kind `job` that were being worked on when the server
/// last stopped: they go back to waiting, or to failed if that was their
/// last attempt. Returns how many there were.
pub async fn recover(db: &PgPool, job: &str) -> Result<u64, sqlx::Error> {
    let recovered = sqlx::query!(
        "UPDATE jobs
         SET status = CASE WHEN attempts >= $1 THEN 'failed' ELSE 'waiting' END,
             last_error = 'the server stopped while this was running',
             updated_at = now()
         WHERE kind = $2 AND status = 'running'",
        MAX_ATTEMPTS,
        job
    )
    .execute(db)
    .await?;
    Ok(recovered.rows_affected())
}

/// Takes the oldest waiting job of the deriver's kind, if there is one, and
/// works on it. Says whether there was one.
pub async fn work_once(
    db: &PgPool,
    blobs: &dyn BlobStore,
    deriver: &dyn Deriver,
) -> Result<bool, sqlx::Error> {
    // Taking the job and marking it as running is one statement, so two
    // workers can never take the same job.
    let Some(job) = sqlx::query!(
        "UPDATE jobs
         SET status = 'running', attempts = attempts + 1, updated_at = now()
         WHERE id = (
             SELECT id FROM jobs
             WHERE kind = $1 AND status = 'waiting'
             ORDER BY created_at, id
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, entry_id",
        deriver.job()
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };

    match attempt(db, blobs, deriver, job.entry_id).await? {
        Ok(derived) => {
            // The derivation and the job's new status are saved together:
            // a job is never done without what it made.
            let mut saving = db.begin().await?;
            sqlx::query!(
                "INSERT INTO derivations (entry_id, kind, model, content, detail)
                 VALUES ($1, $2, $3, $4, $5)",
                job.entry_id,
                deriver.derivation(),
                deriver.model(),
                derived.content,
                derived.detail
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

/// One try at an entry's file. The outer error is the database failing; the
/// inner one is the reason this try did not produce a derivation.
async fn attempt(
    db: &PgPool,
    blobs: &dyn BlobStore,
    deriver: &dyn Deriver,
    entry_id: Uuid,
) -> Result<Result<Derived, String>, sqlx::Error> {
    let file = sqlx::query!(
        r#"SELECT b.hash AS "hash?", b.mime AS "mime?"
           FROM entries e LEFT JOIN blobs b ON b.hash = e.blob_hash
           WHERE e.id = $1"#,
        entry_id
    )
    .fetch_one(db)
    .await?;
    let name = deriver.file();
    let (Some(hash), Some(mime)) = (file.hash, file.mime) else {
        return Ok(Err(format!("the entry has no {name}")));
    };
    let bytes = match blobs.get(&hash).await {
        Ok(bytes) => bytes,
        Err(error) => return Ok(Err(format!("reading the {name}: {error}"))),
    };
    Ok(deriver.derive(bytes, &mime).await)
}

/// Works on waiting jobs of the deriver's kind until `stop` resolves,
/// looking again every `pause` when there is nothing to do.
pub async fn run(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    deriver: Arc<dyn Deriver>,
    pause: Duration,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    work_until(db, blobs, deriver, pause, Box::pin(stop)).await
}

async fn work_until(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    deriver: Arc<dyn Deriver>,
    pause: Duration,
    mut stop: Pin<Box<dyn Future<Output = ()> + Send>>,
) {
    let job = deriver.job();
    if let Err(error) = recover(&db, job).await {
        eprintln!("{job}: could not recover interrupted jobs: {error}");
    }
    loop {
        let worked = tokio::select! {
            _ = &mut stop => return,
            worked = work_once(&db, blobs.as_ref(), deriver.as_ref()) => worked,
        };
        match worked {
            // More may be waiting: look again at once.
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => eprintln!("{job}: the database failed: {error}"),
        }
        // Nothing to do, or a failure: either way, not again before the
        // pause. A failure that repeated at once would fill the log.
        tokio::select! {
            _ = &mut stop => return,
            _ = tokio::time::sleep(pause) => {}
        }
    }
}
