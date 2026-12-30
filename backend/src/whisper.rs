//! The first real transcriber: Whisper, an open speech model, run on this
//! machine by whisper.cpp. A placeholder until an API replaces it; the rest
//! of the backend only knows the `Transcriber` trait.

use std::{error::Error, path::Path, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::{
    audio,
    transcription::{Segment, TranscribeError, Transcriber, Transcript},
};

type Failure = Box<dyn Error + Send + Sync>;

/// A Whisper model, loaded into memory once and used for every recording.
pub struct Whisper {
    context: Arc<WhisperContext>,
    model: String,
    threads: i32,
}

impl Whisper {
    /// Loads the model in the file at `path` (a `ggml-*.bin` file as
    /// published for whisper.cpp). `threads` is how many processor threads a
    /// transcription may use.
    pub fn load(path: &str, threads: i32) -> Result<Whisper, Failure> {
        // whisper.cpp writes its progress to the terminal unless told where
        // else to send it. Nothing collects it here, so it is dropped.
        whisper_rs::install_logging_hooks();
        let context = WhisperContext::new_with_params(path, WhisperContextParameters::default())?;
        // Stored with every transcript: which program and which model.
        let file = Path::new(path).file_stem().unwrap_or_default();
        Ok(Whisper {
            context: Arc::new(context),
            model: format!("whisper.cpp {}", file.to_string_lossy()),
            threads,
        })
    }
}

/// How sure the model must be that nobody is speaking for what it wrote
/// there to be left out. The figure whisper.cpp itself uses.
const NO_SPEECH: f32 = 0.6;

/// Whether the model takes a stretch for silence, from how likely it says
/// it is that nobody is speaking there.
pub fn taken_for_silence(no_speech: f32) -> bool {
    no_speech > NO_SPEECH
}

/// Whisper counts time in hundredths of a second; transcripts keep
/// thousandths.
fn milliseconds(hundredths: i64) -> i64 {
    hundredths * 10
}

/// Transcribes one recording. Takes as long as it takes: minutes for a
/// recording of a minute on a small machine.
fn hear(context: &WhisperContext, threads: i32, recording: &[u8]) -> Result<Transcript, Failure> {
    let samples = audio::speech_samples(recording)?;

    // The settings whisper.cpp's own program uses, which is what the model
    // was measured with: at each step keep the five likeliest continuations.
    let mut settings = FullParams::new(SamplingStrategy::BeamSearch {
        beam_size: 5,
        patience: -1.0,
    });
    settings.set_n_threads(threads);
    settings.set_print_special(false);
    settings.set_print_progress(false);
    settings.set_print_realtime(false);
    settings.set_print_timestamps(false);

    let mut state = context.create_state()?;
    // Notes are in Portuguese or English: the model says which of the two
    // is likelier. Left to choose among every language it knows, it answers
    // a quiet recording with a word in whichever it fancies.
    state.pcm_to_mel(&samples, threads as usize)?;
    let (_, likelihood) = state.lang_detect(0, threads as usize)?;
    let likelihood_of =
        |language: &str| likelihood[whisper_rs::get_lang_id(language).unwrap_or(0) as usize];
    let language = if likelihood_of("pt") >= likelihood_of("en") {
        "pt"
    } else {
        "en"
    };
    settings.set_language(Some(language));
    state.full(settings, &samples)?;

    let mut segments = Vec::new();
    for segment in state.as_iter() {
        // A stretch the model itself takes for silence has no words in it,
        // whatever it wrote there.
        if taken_for_silence(segment.no_speech_probability()) {
            continue;
        }
        segments.push(Segment {
            start_ms: milliseconds(segment.start_timestamp()),
            end_ms: milliseconds(segment.end_timestamp()),
            text: segment.to_str_lossy()?.trim().to_string(),
        });
    }
    let pieces: Vec<&str> = segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect();
    Ok(Transcript {
        text: pieces.join(" "),
        language: Some(language.to_string()),
        segments,
    })
}

/// `hear`, on a thread of its own so that serving requests is not held up.
async fn hear_aside(
    context: Arc<WhisperContext>,
    threads: i32,
    recording: Bytes,
) -> Result<Transcript, Failure> {
    tokio::task::spawn_blocking(move || hear(&context, threads, &recording)).await?
}

#[async_trait]
impl Transcriber for Whisper {
    fn model(&self) -> &str {
        &self.model
    }

    async fn transcribe(&self, recording: Bytes) -> Result<Transcript, TranscribeError> {
        match hear_aside(self.context.clone(), self.threads, recording).await {
            Ok(transcript) => Ok(transcript),
            Err(failure) => Err(TranscribeError(failure.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whispers_hundredths_of_a_second_become_thousandths() {
        assert_eq!(milliseconds(0), 0);
        assert_eq!(milliseconds(1), 10);
        // A piece that starts a second and a half in.
        assert_eq!(milliseconds(150), 1500);
    }
}
