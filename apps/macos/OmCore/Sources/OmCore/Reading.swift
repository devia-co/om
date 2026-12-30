import Foundation
import OmRust

/// What a reader of pictures is given besides the picture. The words are
/// the shared core's, the same for every reader (ADR 0058).
public struct PictureAsking: Sendable {
    /// Who the reader is and how to do the work.
    public let instructions: String
    /// The shape its answer must have, as a JSON Schema.
    public let schema: String

    static var standard: PictureAsking {
        let asking = OmRust.asking()
        return PictureAsking(instructions: asking.instructions, schema: asking.schema)
    }

    /// What to ask about the picture kept in the file at `path`.
    public func question(about path: String) -> String {
        OmRust.question(path: path)
    }
}

/// What a reader answered about a picture.
public struct PictureAnswer: Sendable {
    /// The answer, as JSON in the shape asked for.
    public let text: String
    /// What read it, such as the name of a model.
    public let model: String
    /// The picture's size as the reader was shown it, in pixels.
    public let width: Int
    public let height: Int

    public init(text: String, model: String, width: Int, height: Int) {
        self.text = text
        self.model = model
        self.width = width
        self.height = height
    }
}

/// Something that looks at a picture and says what it shows. The real one
/// starts Claude Code; tests have one that answers at once.
public protocol PictureReader: Sendable {
    /// - Parameter type: the picture's media type, such as `image/png`.
    /// - Returns: nothing when it could not read the picture.
    func read(_ picture: Data, type: String, asking: PictureAsking) async -> PictureAnswer?
}
