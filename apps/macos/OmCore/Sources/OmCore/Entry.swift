import CoreGraphics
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
    /// The scope the person has put it in, if any.
    public let scope: String?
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
    /// What a picture shows, once a reader has seen it.
    public let description: Description?
    /// Where the reading of a picture stands. `nil` for entries that are
    /// not read.
    public let reading: Transcription?
    /// For a link: its address and what is known of where it leads.
    public let link: WebLink?
    /// The stretch of the entry it annotates that it is about, if it says.
    public let span: Stretch?
    /// For a document: when what it says was last changed.
    public let changedAt: Date?

    init(_ entry: OmRust.Entry) {
        id = entry.id
        kind = entry.kind
        link = entry.link.map { WebLink(url: $0.url, title: $0.title, author: $0.author) }
        span = entry.span.map { Stretch(fromMs: $0.fromMs, toMs: $0.toMs) }
        body = entry.body
        parentID = entry.parentId
        scope = entry.scope
        occurredAt = Date(milliseconds: entry.occurredAt)
        recordedAt = Date(milliseconds: entry.recordedAt)
        blob = entry.blob.map {
            Blob(hash: $0.hash, mime: $0.mime, durationMilliseconds: $0.durationMs.map(Int.init))
        }
        transcript = entry.transcript.map { Transcript(text: $0.text, model: $0.model, language: $0.language) }
        transcription = entry.transcription.map(Transcription.init)
        description = entry.description.map {
            Description(
                text: $0.text, model: $0.model, diagram: $0.diagram.map(Diagram.init), doubts: $0.doubts,
                check: $0.check.map {
                    Check(matches: $0.matches, differences: $0.differences, corrections: Int($0.corrections))
                })
        }
        reading = entry.reading.map(Transcription.init)
        changedAt = entry.changedAt.map(Date.init(milliseconds:))
    }

    /// Text written over time, which is what it says now (ADR 0067).
    public var isDocument: Bool { kind == "document" }

    /// What a document is called: its first words, which the shared core
    /// finds. Nothing while it says nothing.
    public var title: String? {
        isDocument ? body.flatMap { OmRust.documentTitle(text: $0) } : nil
    }

    /// Typed text and nothing else.
    public var isText: Bool { kind == "text" }

    /// What it says in a row of the timeline: a note on one line, without
    /// the signs Markdown starts lines with, and any other text as it is.
    public var rowWords: String? {
        if isDocument { return title }
        return isText ? body.map { OmRust.onOneLine(text: $0) } : body
    }

    /// A photograph or screenshot, to be shown rather than played.
    public var isPicture: Bool { kind == "image" }

    /// An address that leads to a video that can be played here, which the
    /// shared core tells from the address. Any other address is only kept.
    public var isVideo: Bool {
        link.map { OmRust.video(address: $0.url) != nil } ?? false
    }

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

/// What a picture shows, in a reader's words.
public struct Description: Equatable, Sendable {
    public let text: String
    /// Which model read the picture.
    public let model: String
    /// The picture as a diagram, when it is one.
    public let diagram: Diagram?
    /// What the reader could not make out, or was unsure of.
    public let doubts: [String]
    /// How the description held up when the diagram drawn again from it
    /// was compared with the picture. Nothing when nothing compared them.
    public let check: Check?
}

/// How a description held up when it was checked against its picture.
public struct Check: Equatable, Sendable {
    /// The drawing made from the description shows what the picture shows.
    public let matches: Bool
    /// What still differed, in the checker's words.
    public let differences: [String]
    /// How many times the picture was read again to put differences right.
    public let corrections: Int
}

/// A diagram as data: what was drawn and where, enough to draw it again in
/// the same arrangement. Positions are in its own units, from the top left.
public struct Diagram: Equatable, Sendable {
    public let size: CGSize
    /// In the order to draw them: what lies behind comes first.
    public let shapes: [Shape]
    public let links: [Link]
    /// Words that stand on their own, placed by their middle.
    public let labels: [Label]
    /// How tall the letters of words along a link are, in the diagram's
    /// units.
    public let textSize: Double

    public struct Shape: Equatable, Sendable {
        public let frame: CGRect
        /// `rectangle`, `rounded`, `ellipse`, `diamond` or `cylinder`.
        public let outline: String
        public let lines: [String]
        /// The colour of each line, in the same order, `nil` for the usual;
        /// empty when every line is the usual.
        public let lineColours: [UInt32?]
        /// It holds other shapes: its words then sit at its top left.
        public let isGroup: Bool
        public let isDashed: Bool
        /// Colours are `0xRRGGBB`; `nil` means the usual.
        public let fill: UInt32?
        public let stroke: UInt32?
        /// How tall its letters are, in the diagram's units, for its words
        /// to fit inside it.
        public let textSize: Double
        /// Its fill is dark: words on it are written in white.
        public let hasLightWords: Bool
    }

    public struct Link: Equatable, Sendable {
        /// The points it passes through, start to end.
        public let route: [CGPoint]
        /// Where it has arrowheads: `none`, `end`, `start` or `both`.
        public let arrow: String
        public let isDashed: Bool
        public let text: String?
        /// The middle of its words, when the reader said where they are;
        /// otherwise they go on the middle of the line.
        public let textAt: CGPoint?
        /// The colour of the mark its words sit on, when they sit on one.
        public let textFill: UInt32?
        /// That mark is dark: the words on it are written in white.
        public let hasLightText: Bool
        public let stroke: UInt32?
    }

    public struct Label: Equatable, Sendable {
        public let at: CGPoint
        public let text: String
        public let colour: UInt32?
        /// How tall its letters are, in the diagram's units.
        public let size: Double
    }

    init(_ diagram: OmRust.Diagram) {
        let point = { (point: OmRust.Point) in CGPoint(x: Double(point.x), y: Double(point.y)) }
        size = CGSize(width: Double(diagram.width), height: Double(diagram.height))
        shapes = diagram.shapes.map {
            Shape(
                frame: CGRect(
                    x: Double($0.left), y: Double($0.top), width: Double($0.right - $0.left),
                    height: Double($0.bottom - $0.top)),
                outline: $0.outline, lines: $0.lines, lineColours: $0.lineColours, isGroup: $0.group, isDashed: $0.dashed, fill: $0.fill,
                stroke: $0.stroke, textSize: Double($0.textSize), hasLightWords: $0.lightWords)
        }
        textSize = Double(diagram.textSize)
        links = diagram.links.map {
            Link(
                route: $0.route.map(point), arrow: $0.arrow, isDashed: $0.dashed, text: $0.text,
                textAt: $0.textAt.map(point), textFill: $0.textFill, hasLightText: $0.lightText, stroke: $0.stroke)
        }
        labels = diagram.texts.map { Label(at: point($0.at), text: $0.text, colour: $0.colour, size: Double($0.size)) }
    }
}

/// Where a transcription job, or the reading of a picture, stands.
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

/// What an account keeps on the server and what was spent on it.
public struct Usage: Equatable, Sendable {
    /// The size of the files kept, in bytes.
    public let bytes: Int64
    public let pictures: Int64
    public let recordings: Int64
    public let notes: Int64
    /// The tokens spent reading pictures, in all and for each day since
    /// the first entry.
    public let tokens: Int64
    public let tokensPerDay: Int64
    /// When the first entry reached the server, if there is one.
    public let since: Date?

    init(_ usage: OmRust.Usage) {
        bytes = usage.bytes
        pictures = usage.pictures
        recordings = usage.recordings
        notes = usage.notes
        tokens = usage.tokens
        tokensPerDay = usage.tokensPerDay
        since = usage.since.map { Date(timeIntervalSince1970: Double($0) / 1000) }
    }
}

/// An address on the web and what is known of where it leads.
public struct WebLink: Equatable, Sendable {
    public let url: String
    /// What the page or video is called, when that is known.
    public let title: String?
    /// Who made it, when that is known.
    public let author: String?
}

/// A stretch of something that plays in time, such as a video, in
/// milliseconds from its start. With no end it is a single moment.
public struct Stretch: Equatable, Sendable {
    public let fromMs: UInt32
    public let toMs: UInt32?

    public init(fromMs: UInt32, toMs: UInt32? = nil) {
        self.fromMs = fromMs
        self.toMs = toMs
    }

    /// `1:23`, or `1:23 – 2:05` with an end.
    public var text: String {
        toMs.map { "\(OmRust.clock(ms: fromMs)) – \(OmRust.clock(ms: $0))" } ?? OmRust.clock(ms: fromMs)
    }
}

/// What the page a note is written in says.
/// What the buttons over a document ask of the editor, where the cursor is.
public enum Format: Equatable, Sendable, CaseIterable {
    case heading1, heading2, heading3, text, bullets, numbers, bold, table, row, column
    /// The row, the column or the whole table the cursor is in, taken away.
    case deleteRow, deleteColumn, deleteTable
}

public enum EditorHeard: Equatable, Sendable {
    /// It can be typed in.
    case ready
    /// The text, as Markdown, after a change.
    case changed(String)
    /// How tall the text is, in points.
    case height(Int)
}

/// The page a web view shows to play a video, and the address it is shown
/// as coming from.
public struct VideoPage: Equatable, Sendable {
    public let html: String
    public let origin: URL
}
