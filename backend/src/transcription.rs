//! Turning recordings into text, in the background (ADR 0011).
//!
//! Creating a voice entry adds a `transcribe` job. The worker in [`jobs`]
//! hands the recording to a [`Transcriber`] and stores what comes back as
//! the entry's `transcript`.

use std::{future::Future, ops::Deref, sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use serde::Serialize;
use sqlx::PgPool;

use crate::{
    blobs::BlobStore,
    jobs::{self, Derived, Deriver},
};

pub use crate::jobs::MAX_ATTEMPTS;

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

/// The kind of job, and of derivation, that transcription is.
const JOB: &str = "transcribe";
const DERIVATION: &str = "transcript";

/// A transcriber, as the background worker sees it.
struct Transcribing<P>(P);

#[async_trait]
impl<T, P> Deriver for Transcribing<P>
where
    T: Transcriber + ?Sized,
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
        "recording"
    }

    async fn derive(&self, file: Bytes, _mime: &str) -> Result<Derived, String> {
        match self.0.transcribe(file).await {
            Ok(transcript) => Ok(Derived {
                content: transcript.text,
                detail: serde_json::json!({
                    "language": transcript.language,
                    "segments": transcript.segments,
                }),
            }),
            Err(error) => Err(format!("transcribing: {error}")),
        }
    }
}

/// Deals with transcriptions that were in progress when the server last
/// stopped. Returns how many there were.
pub async fn recover(db: &PgPool) -> Result<u64, sqlx::Error> {
    jobs::recover(db, JOB).await
}

/// Transcribes the oldest waiting recording, if there is one. Says whether
/// there was one.
pub async fn work_once(
    db: &PgPool,
    blobs: &dyn BlobStore,
    transcriber: &dyn Transcriber,
) -> Result<bool, sqlx::Error> {
    jobs::work_once(db, blobs, &Transcribing(transcriber)).await
}

/// Transcribes waiting recordings until `stop` resolves, looking again every
/// `pause` when there are none.
pub async fn run(
    db: PgPool,
    blobs: Arc<dyn BlobStore>,
    transcriber: Arc<dyn Transcriber>,
    pause: Duration,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    jobs::run(db, blobs, Arc::new(Transcribing(transcriber)), pause, stop).await
}
