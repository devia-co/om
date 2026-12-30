import Foundation
import func OmRust.pictureType

/// The kinds of picture the server accepts, told apart by how a file begins.
public enum PictureType {
    /// The media type of `file`, or `nil` when it is not a picture the
    /// server takes. The shared core's rule, the same check the server makes.
    public static func mime(of file: Data) -> String? {
        pictureType(file: file)
    }
}
