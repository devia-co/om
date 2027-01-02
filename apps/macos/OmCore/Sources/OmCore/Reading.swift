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

    /// What a reader is given to check a description: it compares the
    /// picture with the diagram drawn again from the description (ADR 0063).
    static var checking: PictureAsking {
        let asking = OmRust.checking()
        return PictureAsking(instructions: asking.instructions, schema: asking.schema)
    }

    /// What to ask about the picture in the file at `original` and the
    /// drawing made from its description, in the file at `drawn`.
    public func comparison(of original: String, with drawn: String) -> String {
        OmRust.comparison(original: original, drawn: drawn)
    }

    /// What to ask to have the picture at `path` read again, now that a
    /// check found `differences` in the answer kept in the file at `earlier`.
    public func correction(about path: String, earlier: String, differences: [String]) -> String {
        OmRust.correction(path: path, earlier: earlier, differences: differences)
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
    /// The tokens the answer cost, when the reader says. Zero: not known.
    public let tokens: Int

    public init(text: String, model: String, width: Int, height: Int, tokens: Int = 0) {
        self.text = text
        self.model = model
        self.width = width
        self.height = height
        self.tokens = tokens
    }
}

/// Why a reader gave no answer about a picture.
public enum ReadingTrouble: Equatable, Sendable {
    /// The reader is not on this Mac.
    case noReader
    /// Nobody is signed in to it here.
    case notSignedIn
    /// The account's allowance is used up for now.
    case outOfAllowance
    /// Anything else.
    case unknown

    /// What is made of what Claude Code printed when that is no answer,
    /// which is for the shared core to say.
    public init(said: String) {
        self =
            switch OmRust.whyUnread(said: said) {
            case .notSignedIn: .notSignedIn
            case .outOfAllowance: .outOfAllowance
            case .unknown: .unknown
            }
    }
}

/// Something that looks at a picture and says what it shows. The real one
/// starts Claude Code; tests have one that answers at once.
public protocol PictureReader: Sendable {
    /// Why the picture it was last given got no answer.
    func trouble() async -> ReadingTrouble

    /// - Parameter type: the picture's media type, such as `image/png`.
    /// - Returns: nothing when it could not read the picture.
    func read(_ picture: Data, type: String, asking: PictureAsking) async -> PictureAnswer?

    /// Reads the picture again, with its `earlier` answer and the
    /// `differences` a check found in it in front of it.
    func read(
        _ picture: Data, type: String, asking: PictureAsking, correcting earlier: String, differences: [String]
    ) async -> PictureAnswer?

    /// Compares the picture with a `drawing` made from its description. The
    /// answer's text is what differs, in the shape `asking` asks for.
    func compare(_ picture: Data, with drawing: Data, asking: PictureAsking) async -> PictureAnswer?
}

/// Draws a diagram as a picture, for a description to be checked by.
public protocol DiagramDrawer: Sendable {
    /// A PNG of the diagram, or nothing when it cannot be drawn.
    @MainActor func picture(of diagram: Diagram) -> Data?
}
