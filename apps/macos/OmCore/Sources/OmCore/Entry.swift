import Foundation

/// One fact in the log, as the server describes it.
public struct Entry: Decodable, Identifiable, Equatable, Sendable {
    public let id: UUID
    /// Only `voice` for now.
    public let kind: String
    /// When it happened, which may be well before it reached the server.
    public let occurredAt: Date
    /// When the server received it.
    public let recordedAt: Date
    public let blob: Blob?
    /// The newest transcript, once there is one.
    public let transcript: Transcript?
    /// Where the transcription job stands. `nil` for entries that are not
    /// transcribed.
    public let transcription: Transcription?

    enum CodingKeys: String, CodingKey {
        case id, kind, blob, transcript, transcription
        case occurredAt = "occurred_at"
        case recordedAt = "recorded_at"
    }

    /// The text is still on its way: worth asking the server again later.
    public var isBeingTranscribed: Bool {
        transcription == .waiting || transcription == .running
    }
}

/// The file an entry refers to.
public struct Blob: Decodable, Equatable, Sendable {
    public let hash: String
    public let durationMilliseconds: Int?

    enum CodingKeys: String, CodingKey {
        case hash
        case durationMilliseconds = "duration_ms"
    }

    public init(hash: String, durationMilliseconds: Int?) {
        self.hash = hash
        self.durationMilliseconds = durationMilliseconds
    }
}

public struct Transcript: Decodable, Equatable, Sendable {
    public let text: String
    /// Which model produced it.
    public let model: String
    /// The language the model heard, as a short code such as `pt` or `en`.
    /// `nil` when the model did not say.
    public let language: String?

    public init(text: String, model: String, language: String? = nil) {
        self.text = text
        self.model = model
        self.language = language
    }

    enum CodingKeys: String, CodingKey {
        case text, model, detail
    }

    /// What the model reported besides the text. Only the language is read;
    /// the rest differs from model to model.
    private struct Detail: Decodable {
        let language: String?
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        text = try container.decode(String.self, forKey: .text)
        model = try container.decode(String.self, forKey: .model)
        // A detail of another shape is not a reason to refuse the entry.
        language = (try? container.decode(Detail.self, forKey: .detail))?.language
    }
}

/// Where a transcription job stands.
public enum Transcription: Equatable, Sendable, Decodable {
    case waiting, running, done, failed
    /// A state this version of the app does not know. Kept, not refused, so
    /// that a newer server does not break the timeline.
    case other(String)

    public init(from decoder: any Decoder) throws {
        let name = try decoder.singleValueContainer().decode(String.self)
        self =
            switch name {
            case "waiting": .waiting
            case "running": .running
            case "done": .done
            case "failed": .failed
            default: .other(name)
            }
    }
}

/// A stretch of the timeline, newest first.
public struct Page: Decodable, Equatable, Sendable {
    public let entries: [Entry]
    /// Given back to the server to get the next, older page. `nil` on the last.
    public let next: String?

    public init(entries: [Entry], next: String?) {
        self.entries = entries
        self.next = next
    }
}
