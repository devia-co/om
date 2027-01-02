import Foundation
import ImageIO
import OmCore
import UniformTypeIdentifiers

/// Reads pictures by starting Claude Code without a window, under the
/// sign-in of whoever uses this Mac (ADR 0058). No API key is used, and
/// one found in the environment is taken out, so that it never is.
struct ClaudeReader: PictureReader {
    /// The longest side of what the reader is shown, in pixels.
    private static let longestSide = 2000
    /// How long one picture may take.
    private static let patience: Duration = .seconds(180)
    /// Where Claude Code is usually installed.
    private static let places = [
        URL.homeDirectory.appending(path: ".local/bin/claude"),
        URL(filePath: "/opt/homebrew/bin/claude"),
        URL(filePath: "/usr/local/bin/claude"),
    ]

    /// Why the last picture got no answer. One picture is read at a time.
    private let stopped = Stopped()
    private final class Stopped: @unchecked Sendable {
        private let lock = NSLock()
        private var why = ReadingTrouble.unknown
        var by: ReadingTrouble {
            get { lock.withLock { why } }
            set { lock.withLock { why = newValue } }
        }
    }

    func trouble() async -> ReadingTrouble { stopped.by }

    func read(_ picture: Data, type: String, asking: PictureAsking) async -> PictureAnswer? {
        await ask(asking, about: picture) { folder in
            asking.question(about: Self.path(of: "picture.png", in: folder))
        }
    }

    func read(
        _ picture: Data, type: String, asking: PictureAsking, correcting earlier: String, differences: [String]
    ) async -> PictureAnswer? {
        await ask(asking, about: picture, with: ["earlier.json": Data(earlier.utf8)]) { folder in
            asking.correction(
                about: Self.path(of: "picture.png", in: folder), earlier: Self.path(of: "earlier.json", in: folder),
                differences: differences)
        }
    }

    func compare(_ picture: Data, with drawing: Data, asking: PictureAsking) async -> PictureAnswer? {
        await ask(asking, about: picture, with: ["drawing.png": drawing]) { folder in
            asking.comparison(
                of: Self.path(of: "picture.png", in: folder), with: Self.path(of: "drawing.png", in: folder))
        }
    }

    private static func path(of name: String, in folder: URL) -> String {
        folder.appending(path: name).path(percentEncoded: false)
    }

    /// Starts Claude Code in a folder that holds the picture as
    /// `picture.png` and the `others` under their names, asks it what
    /// `question` makes of that folder, and gives its answer in the shape
    /// `asking` asks for. The size given is the picture's as it was shown.
    private func ask(
        _ asking: PictureAsking, about picture: Data, with others: [String: Data] = [:], question: (URL) -> String
    ) async -> PictureAnswer? {
        stopped.by = .unknown
        guard let program = Self.places.first(where: { FileManager.default.isExecutableFile(atPath: $0.path(percentEncoded: false)) })
        else {
            stopped.by = .noReader
            return nil
        }
        guard let shown = Self.upright(picture) else { return nil }
        // A folder with nothing else in it, which is all the reader is
        // allowed to open.
        let folder = FileManager.default.temporaryDirectory.appending(path: "om-reading-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "picture.png")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try shown.png.write(to: file)
            for (name, other) in others {
                try other.write(to: folder.appending(path: name))
            }
        } catch {
            return nil
        }

        let process = Process()
        process.executableURL = program
        process.currentDirectoryURL = folder
        process.arguments = [
            "-p", question(folder),
            "--system-prompt", asking.instructions,
            // Only the tool that opens a file; none of the user's settings,
            // connectors or instructions, which would be carried along with
            // every picture.
            "--tools", "Read", "--allowedTools", "Read",
            "--strict-mcp-config", "--mcp-config", #"{"mcpServers":{}}"#,
            "--setting-sources", "project",
            "--output-format", "json", "--json-schema", asking.schema,
            "--no-session-persistence", "--max-turns", "6", "--model", "sonnet",
        ]
        var environment = ProcessInfo.processInfo.environment
        environment["ANTHROPIC_API_KEY"] = nil
        environment["ANTHROPIC_AUTH_TOKEN"] = nil
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let output = Pipe()
        process.standardOutput = output
        do {
            try process.run()
        } catch {
            return nil
        }
        let reading = Running(process: process, output: output.fileHandleForReading)
        let limit = Task {
            try await Task.sleep(for: Self.patience)
            reading.process.terminate()
        }
        let said = await Task.detached { try? reading.output.readToEnd() }.value
        limit.cancel()

        guard
            let said, let whole = try? JSONSerialization.jsonObject(with: said) as? [String: Any],
            whole["is_error"] as? Bool == false, let answer = whole["structured_output"] as? [String: Any],
            let text = try? JSONSerialization.data(withJSONObject: answer)
        else {
            // It says in its own words what stopped it.
            stopped.by = ReadingTrouble(said: String(decoding: said ?? Data(), as: UTF8.self))
            return nil
        }
        let model = (whole["modelUsage"] as? [String: Any])?.keys.sorted().first ?? "unknown model"
        // Everything read and written to give this answer, as the program
        // reports it.
        let usage = whole["usage"] as? [String: Any] ?? [:]
        let tokens = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]
            .reduce(0) { $0 + (usage[$1] as? Int ?? 0) }
        return PictureAnswer(
            text: String(decoding: text, as: UTF8.self), model: "\(model), through Claude Code", width: shown.width,
            height: shown.height, tokens: tokens)
    }

    /// A program under way and what it prints. Each is used from one place
    /// at a time.
    private struct Running: @unchecked Sendable {
        let process: Process
        let output: FileHandle
    }

    /// The picture the way it is looked at: turned the way its camera says,
    /// no larger than a reader makes use of, as PNG, which every reader
    /// opens.
    private static func upright(_ picture: Data) -> (png: Data, width: Int, height: Int)? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: longestSide,
        ]
        let png = NSMutableData()
        guard
            let source = CGImageSourceCreateWithData(picture as CFData, nil),
            let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
            let destination = CGImageDestinationCreateWithData(png, UTType.png.identifier as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(destination, image, nil)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return (png as Data, image.width, image.height)
    }
}

/// In tests: sees the same small sketch in every picture, after a moment,
/// and never starts a program.
struct StandInReader: PictureReader {
    func trouble() async -> ReadingTrouble { .unknown }

    func read(_ picture: Data, type: String, asking: PictureAsking) async -> PictureAnswer? {
        // Long enough for a journey to see "waiting to be read" on screen
        // before it goes.
        try? await Task.sleep(for: .seconds(6))
        let seen = #"""
            {"description":"A sketch of making tea: the kettle fills the teapot.","is_diagram":true,
             "shapes":[
              {"id":"kitchen","left":25,"top":42,"right":975,"bottom":958,"outline":"rounded","lines":["Kitchen"],"line_colours":[],"group":true,"dashed":true,"fill":"","stroke":""},
              {"id":"kettle","left":100,"top":375,"right":400,"bottom":667,"outline":"rectangle","lines":["Kettle"],"line_colours":[],"group":false,"dashed":false,"fill":"#fff3c4","stroke":""},
              {"id":"teapot","left":625,"top":375,"right":900,"bottom":667,"outline":"ellipse","lines":["Teapot"],"line_colours":[],"group":false,"dashed":false,"fill":"#fff3c4","stroke":""}],
             "links":[{"from":"kettle","to":"teapot","route":[{"x":400,"y":521},{"x":625,"y":521}],"arrow":"end","dashed":false,"text":"fills","text_x":512,"text_y":470,"text_fill":"#202020","stroke":""}],
             "texts":[{"left":425,"right":575,"y":854,"text":"5 minutes","colour":"#cc0000"}],
             "doubts":["a word under the teapot"]}
            """#
        return PictureAnswer(text: seen, model: "stand-in reader", width: 400, height: 240)
    }

    func read(
        _ picture: Data, type: String, asking: PictureAsking, correcting earlier: String, differences: [String]
    ) async -> PictureAnswer? {
        await read(picture, type: type, asking: asking)
    }

    /// Finds the drawing and the picture alike, at once.
    func compare(_ picture: Data, with drawing: Data, asking: PictureAsking) async -> PictureAnswer? {
        PictureAnswer(text: #"{"same":true,"differences":[]}"#, model: "stand-in checker", width: 0, height: 0)
    }
}
