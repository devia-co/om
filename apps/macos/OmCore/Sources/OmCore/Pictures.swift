import Foundation

/// The kinds of picture the server accepts, told apart by how a file begins.
public enum PictureType {
    /// What a HEIC file calls itself: the brands cameras and phones write.
    private static let heicBrands = ["heic", "heix", "hevc", "heim", "heis", "mif1"]

    /// The media type of `file`, or `nil` when it is not a picture the
    /// server takes. The same check the server makes.
    public static func mime(of file: Data) -> String? {
        let start = [UInt8](file.prefix(12))
        if start.starts(with: [0xFF, 0xD8, 0xFF]) {
            return "image/jpeg"
        }
        if start.starts(with: [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
            return "image/png"
        }
        guard start.count == 12 else { return nil }
        let first = String(decoding: start[0..<4], as: UTF8.self)
        let second = String(decoding: start[4..<8], as: UTF8.self)
        let third = String(decoding: start[8..<12], as: UTF8.self)
        if first == "RIFF", third == "WEBP" {
            return "image/webp"
        }
        if second == "ftyp", heicBrands.contains(third) {
            return "image/heic"
        }
        return nil
    }
}
