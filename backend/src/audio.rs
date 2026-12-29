//! Recordings as the samples a speech model wants: one channel, 16,000
//! samples a second, each between -1 and 1. Recordings are FLAC (ADR 0012),
//! at whatever rate and number of channels the app recorded.

use std::error::Error;

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

/// Why a recording could not be turned into samples.
pub type AudioError = Box<dyn Error + Send + Sync>;

/// The rate speech models are trained on, in samples a second.
pub const SPEECH_RATE: u32 = 16_000;

/// Decodes a FLAC file into samples for a speech model.
pub fn speech_samples(flac: &[u8]) -> Result<Vec<f32>, AudioError> {
    let mut reader = claxon::FlacReader::new(flac)?;
    let info = reader.streaminfo();
    let channels = info.channels as usize;
    // Samples are whole numbers of `bits_per_sample` bits; this is the
    // largest, so dividing by it brings them between -1 and 1.
    let full_scale = (1_i64 << (info.bits_per_sample - 1)) as f32;

    // Samples arrive one channel after the other for each moment in time.
    // The channels of a moment are averaged into one.
    let mut mono = Vec::new();
    let mut moment = 0.0;
    for (position, sample) in reader.samples().enumerate() {
        moment += sample? as f32 / full_scale;
        if position % channels == channels - 1 {
            mono.push(moment / channels as f32);
            moment = 0.0;
        }
    }

    if info.sample_rate == SPEECH_RATE {
        return Ok(mono);
    }
    resample(&mono, info.sample_rate)
}

/// Changes the rate of `samples` from `rate` to [`SPEECH_RATE`], filtering
/// out the pitches the lower rate cannot carry.
fn resample(samples: &[f32], rate: u32) -> Result<Vec<f32>, AudioError> {
    let mut resampler = Fft::<f32>::new(
        rate as usize,
        SPEECH_RATE as usize,
        1024,
        1,
        FixedSync::Input,
    )?;
    let input = InterleavedSlice::new(samples, 1, samples.len())?;
    let output = resampler.process_all(&input, samples.len(), None)?;
    Ok(output.take_data())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH_44K_MONO: &[u8] = include_bytes!("../tests/fixtures/english-44k-mono.flac");
    const PORTUGUESE_16K_STEREO: &[u8] =
        include_bytes!("../tests/fixtures/portuguese-16k-stereo.flac");

    /// How loud the samples are on average, as a root mean square.
    fn loudness(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn seconds(samples: &[f32]) -> f32 {
        samples.len() as f32 / SPEECH_RATE as f32
    }

    #[test]
    fn a_recording_at_another_rate_keeps_its_length_and_loudness() {
        let samples = speech_samples(ENGLISH_44K_MONO).unwrap();

        // The file plays for 4.03 seconds.
        assert!(
            (seconds(&samples) - 4.03).abs() < 0.05,
            "{}",
            seconds(&samples)
        );
        assert!(samples.iter().all(|sample| sample.abs() <= 1.0));
        // Speech, not silence and not noise at full volume.
        let loudness = loudness(&samples);
        assert!((0.01..0.5).contains(&loudness), "{loudness}");
    }

    #[test]
    fn a_stereo_recording_at_the_speech_rate_becomes_one_channel() {
        let samples = speech_samples(PORTUGUESE_16K_STEREO).unwrap();

        // The file plays for 4.78 seconds: one sample per moment, not two.
        assert!(
            (seconds(&samples) - 4.78).abs() < 0.01,
            "{}",
            seconds(&samples)
        );
        let loudness = loudness(&samples);
        assert!((0.01..0.5).contains(&loudness), "{loudness}");
    }

    #[test]
    fn each_moment_is_the_average_of_its_channels_scaled_to_between_minus_one_and_one() {
        // The file's own numbers, read without this module: 16-bit, two
        // channels, already at the speech rate, so nothing is resampled.
        let mut reader = claxon::FlacReader::new(PORTUGUESE_16K_STEREO).unwrap();
        assert_eq!(reader.streaminfo().bits_per_sample, 16);
        assert_eq!(reader.streaminfo().channels, 2);
        let raw: Vec<i32> = reader.samples().map(Result::unwrap).collect();
        assert!(
            raw.iter().any(|sample| sample.abs() > 1000),
            "a silent fixture proves nothing"
        );

        let samples = speech_samples(PORTUGUESE_16K_STEREO).unwrap();

        assert_eq!(samples.len(), raw.len() / 2);
        for (moment, pair) in raw.chunks(2).enumerate() {
            // 32768 is the largest 16-bit sample.
            let expected = (pair[0] as f32 + pair[1] as f32) / 2.0 / 32768.0;
            assert!(
                (samples[moment] - expected).abs() < 1e-6,
                "moment {moment}: {} instead of {expected}",
                samples[moment]
            );
        }
    }

    #[test]
    fn something_that_is_not_flac_is_refused() {
        assert!(speech_samples(b"not a recording").is_err());
    }

    #[test]
    fn a_recording_cut_short_is_refused() {
        let half = &ENGLISH_44K_MONO[..ENGLISH_44K_MONO.len() / 2];

        assert!(speech_samples(half).is_err());
    }

    #[test]
    fn a_rate_of_zero_is_refused() {
        assert!(resample(&[0.0; 16], 0).is_err());
    }
}
