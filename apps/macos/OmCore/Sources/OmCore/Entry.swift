import Foundation
import OmRust

/// One fact in the log, as the shared core hands it over, in the types the
/// screens use.
public struct Entry: Identifiable, Equatable, Sendable {
    public let id: String
    /// `voice`, `image` or `text`.
    public let kind: String
    /// Text typed by the person, if any.
    public let body: String?
    /// The earlier entry this one annotates, if any.
    public let parentID: String?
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

    init(_ entry: OmRust.Entry) {
        id = entry.id
        kind = entry.kind
        body = entry.body
        parentID = entry.parentId
        occurredAt = Date(milliseconds: entry.occurredAt)
        recordedAt = Date(milliseconds: entry.recordedAt)
        blob = entry.blob.map {
            Blob(hash: $0.hash, mime: $0.mime, durationMilliseconds: $0.durationMs.map(Int.init))
        }
        transcript = entry.transcript.map { Transcript(text: $0.text, model: $0.model, language: $0.language) }
        transcription = entry.transcription.map(Transcription.init)
    }

    /// Typed text and nothing else.
    public var isText: Bool { kind == "text" }

    /// A photograph or screenshot, to be shown rather than played.
    public var isPicture: Bool { kind == "image" }

    /// The text is still on its way: worth asking the server again later.
    public var isBeingTranscribed: Bool {
        transcription == .waiting || transcription == .running
    }
}

/// The file an entry refers to.
public struct Blob: Equatable, Sendable {
    public let hash: String
    /// The media type, such as `audio/flac` or `image/jpeg`.
    public let mime: String
    public let durationMilliseconds: Int?
}

public struct Transcript: Equatable, Sendable {
    public let text: String
    /// Which model produced it.
    public let model: String
    /// The language the model heard, as a short code such as `pt` or `en`.
    /// `nil` when the model did not say.
    public let language: String?
}

/// Where a transcription job stands.
public enum Transcription: Equatable, Sendable {
    case waiting, running, done, failed
    /// A state this version of the app does not know. Kept, not refused, so
    /// that a newer server does not break the timeline.
    case other(String)

    init(_ name: String) {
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

extension Date {
    /// The core counts time in milliseconds since 1970.
    init(milliseconds: Int64) {
        self.init(timeIntervalSince1970: Double(milliseconds) / 1000)
    }

    var milliseconds: Int64 {
        Int64((timeIntervalSince1970 * 1000).rounded())
    }
}
