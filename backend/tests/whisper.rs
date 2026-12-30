//! The Whisper transcriber, run for real on short recordings with the
//! smallest model. It needs that model on disk: `scripts/fetch-test-model.sh`
//! downloads it (32 MB) into `target/test-models/`.
//!
//! The recordings are a synthetic voice reading two sentences. The smallest
//! model mishears some words, so the tests look for the ones it gets right.

mod common;

use bytes::Bytes;
use om_backend::{transcription::Transcriber, whisper::Whisper};

const ENGLISH: &[u8] = include_bytes!("fixtures/english-44k-mono.flac");
const PORTUGUESE: &[u8] = include_bytes!("fixtures/portuguese-16k-stereo.flac");
/// Three seconds in which nothing at all is heard.
const SILENCE: &[u8] = include_bytes!("fixtures/silence.flac");
/// Four seconds of the faint hiss of a quiet room.
const HISS: &[u8] = include_bytes!("fixtures/hiss.flac");

fn whisper() -> Whisper {
    Whisper::load(&common::test_model(), 2)
        .expect("the test model is missing: run scripts/fetch-test-model.sh")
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

#[test]
fn a_stretch_is_silence_only_when_the_model_is_surer_than_the_threshold() {
    use om_backend::whisper::taken_for_silence;
    assert!(!taken_for_silence(0.0));
    assert!(!taken_for_silence(0.6));
    assert!(taken_for_silence(0.61));
    assert!(taken_for_silence(1.0));
}

#[tokio::test]
async fn a_recording_in_which_nobody_speaks_has_no_words() {
    // Asked for words where there are none, the model writes some anyway
    // ("[BLANK_AUDIO]", or a word in a language nobody spoke). None of that
    // is kept, and the language is still one of the two notes are said in.
    for quiet in [SILENCE, HISS] {
        let transcript = whisper()
            .transcribe(Bytes::from_static(quiet))
            .await
            .unwrap();

        assert_eq!(transcript.text, "");
        assert!(transcript.segments.is_empty());
        let language = transcript.language.as_deref();
        assert!(
            language == Some("pt") || language == Some("en"),
            "{language:?}"
        );
    }
}
