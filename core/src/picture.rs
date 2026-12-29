//! The kinds of picture the server accepts, told apart by how a file
//! begins. The same check the server makes, so that a file it would refuse
//! is never kept or sent.

/// What a HEIC file calls itself: the brands cameras and phones write.
const HEIC_BRANDS: [&[u8]; 6] = [b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1"];

/// The media type of `file`, or nothing when it is not a picture the server
/// takes.
#[uniffi::export]
pub fn picture_type(file: &[u8]) -> Option<String> {
    let kind = if file.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if file.len() >= 12 && &file[..4] == b"RIFF" && &file[8..12] == b"WEBP" {
        "image/webp"
    } else if file.len() >= 12 && &file[4..8] == b"ftyp" && HEIC_BRANDS.contains(&&file[8..12]) {
        "image/heic"
    } else {
        return None;
    };
    Some(kind.to_string())
}
