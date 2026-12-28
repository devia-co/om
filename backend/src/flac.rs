//! Just enough of the FLAC format to check that a file is one and to learn
//! how long it plays. Recordings are FLAC (ADR 0012).

/// What the start of a FLAC file says about it.
#[derive(Debug, PartialEq)]
pub struct Flac {
    /// Playing time. Absent when the file does not say how many samples it
    /// holds, which the format allows.
    pub duration_ms: Option<i64>,
}

/// Reads the header of a FLAC file, or returns `None` if `bytes` is not one.
///
/// A FLAC file starts with the four letters `fLaC`, then a 4-byte block
/// header, then the 34-byte STREAMINFO block. Inside that block, 8 bytes hold
/// the sample rate (20 bits), the channel count (3 bits), the sample size
/// (5 bits) and the total number of samples (36 bits).
pub fn read(bytes: &[u8]) -> Option<Flac> {
    const STREAMINFO: u8 = 0;
    const STREAMINFO_LENGTH: [u8; 3] = [0, 0, 34];

    let header = bytes.get(..42)?;
    let block_type = header[4] & 0x7f;
    if &header[..4] != b"fLaC" || block_type != STREAMINFO || header[5..8] != STREAMINFO_LENGTH {
        return None;
    }
    let packed = u64::from_be_bytes(header[18..26].try_into().ok()?);
    let sample_rate = packed >> 44;
    let total_samples = packed & ((1 << 36) - 1);
    if sample_rate == 0 {
        return None;
    }
    let duration_ms = match total_samples {
        0 => None,
        samples => Some((samples * 1000 / sample_rate) as i64),
    };
    Some(Flac { duration_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE_SECOND: &[u8] = include_bytes!("../tests/fixtures/one-second.flac");

    /// A header claiming `sample_rate` and `total_samples`, and nothing else.
    fn header(sample_rate: u64, total_samples: u64) -> Vec<u8> {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend([0, 0, 0, 34]);
        bytes.extend([0; 10]);
        bytes.extend((sample_rate << 44 | total_samples).to_be_bytes());
        bytes.extend([0; 16]);
        bytes
    }

    #[test]
    fn a_real_recording_reports_its_length() {
        assert_eq!(
            read(ONE_SECOND),
            Some(Flac {
                duration_ms: Some(1000)
            })
        );
    }

    #[test]
    fn the_length_follows_from_samples_and_sample_rate() {
        assert_eq!(
            read(&header(16_000, 40_000)),
            Some(Flac {
                duration_ms: Some(2500)
            })
        );
        assert_eq!(
            read(&header(44_100, 44_100 * 3600)),
            Some(Flac {
                duration_ms: Some(3_600_000)
            })
        );
        // The largest values the format can hold do not overflow.
        assert_eq!(
            read(&header((1 << 20) - 1, (1 << 36) - 1))
                .unwrap()
                .duration_ms,
            Some(65536062)
        );
    }

    #[test]
    fn a_file_that_does_not_say_how_long_it_is_has_no_length() {
        assert_eq!(read(&header(16_000, 0)), Some(Flac { duration_ms: None }));
    }

    #[test]
    fn other_things_are_not_flac() {
        assert_eq!(read(b""), None);
        assert_eq!(read(b"fLaC"), None, "cut short");
        assert_eq!(read(&ONE_SECOND[..41]), None, "cut short by one byte");
        assert_eq!(
            read(&[b"RIFF".as_slice(), &ONE_SECOND[4..]].concat()),
            None,
            "a WAV file"
        );
        assert_eq!(
            read(&[b"flac".as_slice(), &ONE_SECOND[4..]].concat()),
            None,
            "wrong capitals"
        );
        assert_eq!(read(&header(0, 100)), None, "no sample rate");
        let mut other_block = header(16_000, 100);
        other_block[4] = 4;
        assert_eq!(read(&other_block), None, "does not start with STREAMINFO");
        let mut wrong_length = header(16_000, 100);
        wrong_length[7] = 33;
        assert_eq!(read(&wrong_length), None, "STREAMINFO of the wrong size");
        // The "last block" flag in the same byte as the type is fine.
        let mut last_block = header(16_000, 16_000);
        last_block[4] = 0x80;
        assert_eq!(
            read(&last_block),
            Some(Flac {
                duration_ms: Some(1000)
            })
        );
    }
}
