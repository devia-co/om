//! What a microphone hears, turned into a FLAC recording as it is heard
//! (ADR 0012, ADR 0044).
//!
//! The device hands over samples in pieces of any size. Each whole block is
//! encoded at once, so a long recording is held only in its encoded form,
//! and stopping has almost nothing left to do.

use flacenc::{
    bitsink::ByteSink,
    component::{BitRepr, Stream},
    config,
    error::{Verified, Verify},
    source::{Context, Fill, FrameBuf},
};

/// Samples a second: from telephone quality to the best a studio uses.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// Samples in a block. The usual size for FLAC.
const BLOCK: usize = 4096;
/// One microphone, sixteen bits a sample.
const CHANNELS: usize = 1;
const BITS: usize = 16;

/// A recording under way.
pub struct Recorder {
    settings: Verified<config::Encoder>,
    stream: Stream,
    block: (FrameBuf, Context),
    /// Heard, and not yet enough for a whole block.
    waiting: Vec<i32>,
    rate: u32,
    heard: u64,
    level: f32,
}

impl Recorder {
    /// - `sample_rate`: samples a second, as the microphone gives them.
    ///
    /// Nothing for a rate no microphone records speech at.
    pub fn new(sample_rate: u32) -> Option<Recorder> {
        if !RATES.contains(&sample_rate) {
            return None;
        }
        let mut stream = Stream::new(sample_rate as usize, CHANNELS, BITS).ok()?;
        stream
            .stream_info_mut()
            .set_block_sizes(BLOCK, BLOCK)
            .ok()?;
        Some(Recorder {
            settings: config::Encoder::default().into_verified().ok()?,
            stream,
            block: (
                FrameBuf::with_size(CHANNELS, BLOCK).ok()?,
                Context::new(BITS, CHANNELS),
            ),
            waiting: Vec::with_capacity(BLOCK),
            rate: sample_rate,
            heard: 0,
            level: 0.0,
        })
    }

    /// Takes the next samples the microphone heard.
    pub fn hear(&mut self, samples: &[i16]) {
        let loudest = samples.iter().map(|sample| sample.unsigned_abs()).max();
        self.level = f32::from(loudest.unwrap_or(0)) / 32768.0;
        self.heard += samples.len() as u64;
        self.waiting
            .extend(samples.iter().map(|&sample| i32::from(sample)));
        while self.waiting.len() >= BLOCK {
            let rest = self.waiting.split_off(BLOCK);
            let whole = std::mem::replace(&mut self.waiting, rest);
            self.encode(&whole);
        }
    }

    /// Whole seconds heard so far.
    pub fn seconds(&self) -> u32 {
        (self.heard / u64::from(self.rate)) as u32
    }

    /// How loud the last piece was, from 0 (silence) to 1 (as loud as can be
    /// recorded).
    pub fn level(&self) -> f32 {
        self.level
    }

    /// The recording as a FLAC file. Nothing if nothing was heard.
    pub fn finish(mut self) -> Option<Vec<u8>> {
        if self.heard == 0 {
            return None;
        }
        if !self.waiting.is_empty() {
            let last = std::mem::take(&mut self.waiting);
            self.encode(&last);
        }
        let (_, heard) = &self.block;
        let about = self.stream.stream_info_mut();
        about.set_md5_digest(&heard.md5_digest());
        about.set_total_samples(heard.total_samples());
        // Every block is the same size but the last, which may be shorter
        // and by FLAC's rules does not count. The encoder counts it, and a
        // file that says its blocks vary while each block says they do not
        // is one some players refuse.
        let _ = about.set_block_sizes(BLOCK, BLOCK);
        let mut file = ByteSink::new();
        self.stream.write(&mut file).ok()?;
        Some(file.as_slice().to_vec())
    }

    /// Encodes one block: a whole one, or the shorter last one.
    fn encode(&mut self, samples: &[i32]) {
        // Sixteen-bit samples, one channel, at most a block: what the buffer
        // was made for, so neither step has a way to fail.
        self.block
            .fill_interleaved(samples)
            .expect("a block of sixteen-bit samples fits its buffer");
        let (buffer, heard) = &self.block;
        let number = heard.current_frame_number().unwrap_or(0);
        let frame = flacenc::encode_fixed_size_frame(
            &self.settings,
            buffer,
            number,
            self.stream.stream_info(),
        )
        .expect("a block of sixteen-bit samples can be encoded");
        self.stream.add_frame(frame);
    }
}
