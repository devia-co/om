//! The Whisper transcriber, run for real on short recordings with the
//! smallest model. It needs that model on disk: `scripts/fetch-test-model.sh`
//! downloads it (32 MB) into `target/test-models/`.
//!
//! The recordings are a synthetic voice reading two sentences. The smallest
//! model mishears some words, so the tests look for the ones it gets right.

use bytes::Bytes;
use om_backend::{transcription::Transcriber, whisper::Whisper};

const MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/target/test-models/ggml-tiny-q5_1.bin"
);

const ENGLISH: &[u8] = include_bytes!("fixtures/english-44k-mono.flac");
const PORTUGUESE: &[u8] = include_bytes!("fixtures/portuguese-16k-stereo.flac");

fn whisper() -> Whisper {
    Whisper::load(MODEL, 2).expect("the test model is missing: run scripts/fetch-test-model.sh")
}

#[tokio::test]
async fn an_english_recording_is_transcribed_with_its_language_and_timings() {
    let transcript = whisper()
        .transcribe(Bytes::from_static(ENGLISH))
        .await
        .unwrap();

    let text = transcript.text.to_lowercase();
    assert!(text.contains("thinking about the project"), "{text}");
    assert!(text.contains("germany"), "{text}");
    assert_eq!(transcript.language.as_deref(), Some("en"));

    // The pieces are the whole text, in order, inside the 4 seconds the
    // recording lasts.
    let pieces: Vec<&str> = transcript
        .segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect();
    assert_eq!(pieces.join(" "), transcript.text);
    let mut clock = 0;
    for segment in &transcript.segments {
        assert!(segment.start_ms >= clock, "pieces out of order");
        assert!(segment.end_ms > segment.start_ms);
        clock = segment.end_ms;
    }
    assert!((1000..=5000).contains(&clock), "{clock}");
}

#[tokio::test]
async fn a_portuguese_recording_is_recognised_as_portuguese() {
    let transcript = whisper()
        .transcribe(Bytes::from_static(PORTUGUESE))
        .await
        .unwrap();

    let text = transcript.text.to_lowercase();
    assert!(text.contains("projeto"), "{text}");
    assert!(text.contains("servidor"), "{text}");
    assert_eq!(transcript.language.as_deref(), Some("pt"));
}

#[tokio::test]
async fn something_that_is_not_a_recording_fails_with_the_reason() {
    let failure = whisper()
        .transcribe(Bytes::from_static(b"not a recording"))
        .await
        .err()
        .unwrap();

    assert!(!failure.to_string().is_empty());
}

#[test]
fn transcripts_are_labelled_with_the_program_and_the_model_file() {
    assert_eq!(whisper().model(), "whisper.cpp ggml-tiny-q5_1");
}

#[test]
fn a_model_file_that_is_not_there_cannot_be_loaded() {
    assert!(Whisper::load("/nowhere/ggml-missing.bin", 2).is_err());
}
