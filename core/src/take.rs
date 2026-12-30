//! A recording under way, written down as it is heard: if the app is closed
//! before the recording is stopped, what was heard is found the next time
//! the app starts, and becomes a recording then.
//!
//! Two files in the app's folder: `take.begun`, which says how the samples
//! are to be read and what the recording is, and `take.heard`, the samples
//! themselves, sixteen bits each, added to as they arrive. There is at most
//! one take at a time.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

const BEGUN: &str = "take.begun";
const HEARD: &str = "take.heard";

/// What is known of a recording when it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Begun {
    /// Samples a second.
    pub sample_rate: u32,
    /// Milliseconds since 1970.
    pub started_at: i64,
    /// The entry it is said about, for an annotation.
    pub about: Option<String>,
}

/// Where the samples of the recording under way are written.
pub struct Journal {
    heard: Option<File>,
}

impl Journal {
    /// Starts writing a recording down, in place of any left there. If the
    /// disk will not have it, nothing is written: the recording goes on,
    /// and is only lost if the app is closed before it is stopped.
    pub fn begin(folder: &Path, begun: &Begun) -> Journal {
        let open = || -> io::Result<File> {
            fs::create_dir_all(folder)?;
            let heard = File::create(folder.join(HEARD))?;
            fs::write(
                folder.join(BEGUN),
                serde_json::to_vec(begun).unwrap_or_default(),
            )?;
            Ok(heard)
        };
        Journal { heard: open().ok() }
    }

    /// Writes down what the microphone heard next.
    pub fn write(&mut self, samples: &[i16]) {
        if let Some(heard) = self.heard.as_mut() {
            let bytes: Vec<u8> = samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            // One that cannot be written is one the recording itself still
            // has: it only matters if the app is closed meanwhile.
            let _ = heard.write_all(&bytes);
        }
    }
}

/// Removes what was written down: the recording was stopped or thrown away.
pub fn forget(folder: &Path) {
    let _ = fs::remove_file(folder.join(BEGUN));
    let _ = fs::remove_file(folder.join(HEARD));
}

/// What was written down of a recording that was never stopped, if there is
/// one. It is removed as it is read: it is found once.
pub fn found(folder: &Path) -> Option<(Begun, Vec<i16>)> {
    let begun = fs::read(folder.join(BEGUN));
    let heard = fs::read(folder.join(HEARD));
    forget(folder);
    let begun: Begun = serde_json::from_slice(&begun.ok()?).ok()?;
    let samples = heard.unwrap_or_default();
    // Half a sample at the end is one that was being written.
    let (whole, _) = samples.as_chunks::<2>();
    let samples = whole.iter().map(|pair| i16::from_le_bytes(*pair));
    Some((begun, samples.collect()))
}
