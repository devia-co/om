//! Just enough of the image formats accepted to check that a file is what
//! its type says. Nothing here reads the picture itself.

/// The media types accepted for photographs and screenshots.
pub const TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/heic", "image/webp"];

/// What a HEIC file calls itself in its first block: the brands cameras and
/// phones write.
const HEIC_BRANDS: [&[u8]; 6] = [b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1"];

/// Whether `bytes` begins as a file of type `mime` must. Each format starts
/// with fixed bytes that name it.
pub fn is(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/jpeg" => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        // "RIFF", four bytes of length, then "WEBP".
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()),
        // Four bytes of length, "ftyp", then the brand.
        "image/heic" => {
            bytes.get(4..8) == Some(b"ftyp".as_slice())
                && bytes
                    .get(8..12)
                    .is_some_and(|brand| HEIC_BRANDS.contains(&brand))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F'];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const WEBP: &[u8] = b"RIFF\x24\0\0\0WEBPVP8 ";
    const HEIC: &[u8] = b"\0\0\0\x18ftypheic\0\0\0\0";

    #[test]
    fn each_format_is_recognised_as_itself_and_as_nothing_else() {
        let files = [JPEG, PNG, HEIC, WEBP];
        for (type_index, mime) in TYPES.iter().enumerate() {
            for (file_index, file) in files.iter().enumerate() {
                assert_eq!(
                    is(mime, file),
                    type_index == file_index,
                    "{mime} / file {file_index}"
                );
            }
        }
    }

    #[test]
    fn every_brand_a_phone_writes_counts_as_heic() {
        for brand in ["heic", "heix", "hevc", "heim", "heis", "mif1"] {
            let file = [b"\0\0\0\x18ftyp", brand.as_bytes()].concat();
            assert!(is("image/heic", &file), "{brand}");
        }
        // A video in the same container is not a picture.
        assert!(!is("image/heic", b"\0\0\0\x18ftypisom"));
        assert!(!is("image/heic", b"\0\0\0\x18moovheic"));
    }

    #[test]
    fn a_file_cut_short_or_of_an_unknown_type_is_not_an_image() {
        for mime in TYPES {
            assert!(!is(mime, b""), "{mime}");
        }
        assert!(!is("image/jpeg", &[0xFF, 0xD8]));
        assert!(!is("image/png", b"\x89PNG"));
        assert!(!is("image/webp", b"RIFF\x24\0\0\0WEB"));
        assert!(!is("image/webp", b"RIFX\x24\0\0\0WEBP"));
        assert!(!is("image/heic", b"\0\0\0\x18ftyphei"));
        assert!(!is("image/gif", b"GIF89a"));
        assert!(!is("audio/flac", JPEG));
    }
}
