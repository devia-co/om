import Foundation
import Synchronization

@testable import OmCore

/// Keeps the token in memory.
final class FakeSessions: SessionStore {
    private let kept: Mutex<String?>

    init(_ token: String? = nil) {
        kept = Mutex(token)
    }

    func load() -> String? { kept.withLock { $0 } }
    func save(_ token: String) { kept.withLock { $0 = token } }
    func clear() { kept.withLock { $0 = nil } }
}

/// The id the stand-in gives its prepared entry of this number.
func entryID(_ number: Int) -> String {
    "019b0000-0000-7000-8000-\(String(format: "%012d", number))"
}

/// A new, empty folder for what waits to be sent.
func temporaryFolder() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "waiting-\(UUID().uuidString)")
}

/// A little PNG and a little JPEG, as far as their first bytes say.
let pngPicture = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) + Data("a screenshot".utf8)
let jpegPicture = Data([0xFF, 0xD8, 0xFF, 0xE0]) + Data("a photograph".utf8)

/// Holds something back until a test lets it go, so that a test can act
/// while a request or a playback is under way.
final class Gate: Sendable {
    private let state = Mutex((reached: false, open: false))

    /// Called by the thing held back: waits here until opened.
    func arrive() async {
        state.withLock { $0.reached = true }
        await wait { $0.open }
    }

    /// Called by the test: returns once something is waiting at the gate.
    func reached() async {
        await wait { $0.reached }
    }

    /// Gives up after a few seconds, so that a mistake makes a test fail on
    /// what it expects next instead of never ending.
    private func wait(until done: @Sendable ((reached: Bool, open: Bool)) -> Bool) async {
        let deadline = ContinuousClock.now + .seconds(5)
        while !state.withLock({ done($0) }), ContinuousClock.now < deadline {
            await Task.yield()
        }
    }

    func open() {
        state.withLock { $0.open = true }
    }
}

/// Sees a kettle in every picture, and remembers what it was shown.
final class FakeReader: PictureReader {
    struct Shown {
        let picture: Data
        let type: String
        let instructions: String
        let schema: String
        let question: String
    }

    /// What it was asked to compare, or to put right.
    struct Compared {
        let picture: Data
        let drawing: Data
        let instructions: String
        let question: String
    }
    struct Corrected {
        let earlier: String
        let differences: [String]
        let question: String
    }

    private let state = Mutex(
        (shown: [Shown](), isBlind: false, compared: [Compared](), corrected: [Corrected](), verdicts: [String?]()))
    var shown: [Shown] { state.withLock { $0.shown } }
    var compared: [Compared] { state.withLock { $0.compared } }
    var corrected: [Corrected] { state.withLock { $0.corrected } }
    /// What it says each time it compares, in turn: an answer in the shape
    /// asked for, or `nil` for no answer. Once these run out it finds the
    /// two alike.
    var verdicts: [String?] {
        get { state.withLock { $0.verdicts } }
        set { state.withLock { $0.verdicts = newValue } }
    }
    private let giving = Mutex(true)
    /// Whether it answers when asked to put an earlier answer right.
    var correctsWhenAsked: Bool {
        get { giving.withLock { $0 } }
        set { giving.withLock { $0 = newValue } }
    }
    /// The answer it gives when asked to put its `n`th earlier answer right.
    static func better(_ n: Int) -> String {
        #"{"description":"A kettle and a teapot, read again \#(n).","is_diagram":true,"#
            + #""shapes":[{"id":"kettle","left":100,"top":400,"right":400,"bottom":600,"outline":"rectangle","#
            + #""lines":["Kettle"],"line_colours":[],"group":false,"dashed":false,"fill":"","stroke":""}],"#
            + #""links":[],"texts":[],"doubts":[]}"#
    }
    private let why = Mutex(ReadingTrouble.unknown)
    /// What it says stopped it, when it is unable to read.
    var stoppedBy: ReadingTrouble {
        get { why.withLock { $0 } }
        set { why.withLock { $0 = newValue } }
    }
    func trouble() async -> ReadingTrouble { stoppedBy }

    /// Makes it unable to read anything.
    var isBlind: Bool {
        get { state.withLock { $0.isBlind } }
        set { state.withLock { $0.isBlind = newValue } }
    }

    func read(_ picture: Data, type: String, asking: PictureAsking) async -> PictureAnswer? {
        let seen = Shown(
            picture: picture, type: type, instructions: asking.instructions, schema: asking.schema,
            question: asking.question(about: "/somewhere/picture.png"))
        state.withLock { $0.shown.append(seen) }
        if isBlind { return nil }
        let answer = #"""
            {"description":"A kettle and a teapot.","is_diagram":true,
             "shapes":[{"id":"kettle","left":100,"top":400,"right":400,"bottom":600,"outline":"rectangle",
                        "lines":["Kettle"],"line_colours":[],"group":false,"dashed":false,"fill":"","stroke":""}],
             "links":[],"texts":[],"doubts":["the lid"]}
            """#
        return PictureAnswer(text: answer, model: "fake reader", width: 800, height: 400, tokens: 100)
    }

    func read(
        _ picture: Data, type: String, asking: PictureAsking, correcting earlier: String, differences: [String]
    ) async -> PictureAnswer? {
        let asked = Corrected(
            earlier: earlier, differences: differences,
            question: asking.correction(
                about: "/somewhere/picture.png", earlier: "/somewhere/earlier.json", differences: differences))
        let count = state.withLock {
            $0.corrected.append(asked)
            return $0.corrected.count
        }
        if !correctsWhenAsked { return nil }
        return PictureAnswer(text: Self.better(count), model: "fake reader", width: 800, height: 400, tokens: 40)
    }

    func compare(_ picture: Data, with drawing: Data, asking: PictureAsking) async -> PictureAnswer? {
        let asked = Compared(
            picture: picture, drawing: drawing, instructions: asking.instructions,
            question: asking.comparison(of: "/somewhere/picture.png", with: "/somewhere/drawing.png"))
        let verdict = state.withLock {
            $0.compared.append(asked)
            return $0.verdicts.isEmpty ? #"{"same":true,"differences":[]}"# : $0.verdicts.removeFirst()
        }
        return verdict.map { PictureAnswer(text: $0, model: "fake checker", width: 0, height: 0, tokens: 10) }
    }
}

/// "Draws" a diagram as a few bytes that say how many shapes it has, and
/// counts how often it was asked.
final class FakeDrawer: DiagramDrawer {
    private let state = Mutex((drawn: 0, isBroken: false))
    var drawn: Int { state.withLock { $0.drawn } }
    /// Makes it unable to draw anything.
    var isBroken: Bool {
        get { state.withLock { $0.isBroken } }
        set { state.withLock { $0.isBroken = newValue } }
    }

    func picture(of diagram: Diagram) -> Data? {
        state.withLock { $0.drawn += 1 }
        return isBroken ? nil : Data("a drawing of \(diagram.shapes.count) shape(s)".utf8)
    }
}

/// A second of a steady tone, as the microphone would hand it over.
let aSecondOfTone: [Int16] = (0..<48_000).map { Int16(12_000 * sin(Double($0) * 2 * .pi * 440 / 48_000)) }

/// "Hears" what it was given, all at once, as soon as it starts.
@MainActor
final class FakeMicrophone: Microphone {
    var startError: RecorderError?
    /// Holds `start` back.
    var gate: Gate?
    var hears: [Int16] = aSecondOfTone
    private(set) var starts = 0
    private(set) var stops = 0

    func start(heard: @escaping @Sendable ([Int16]) -> Void) async throws(RecorderError) {
        starts += 1
        await gate?.arrive()
        if let startError { throw startError }
        heard(hears)
    }

    func stop() {
        stops += 1
    }
}

/// Remembers what it was asked to play.
@MainActor
final class FakePlayer: Player {
    struct Broken: Error {}

    var isBroken = false
    /// One per call to `play`, in order: that playback lasts until its gate
    /// opens, or until `stop`.
    var gates: [Gate] = []
    private var current: Gate?
    private(set) var played: [Data] = []
    private(set) var stops = 0

    func play(_ audio: Data) async throws {
        played.append(audio)
        if isBroken { throw Broken() }
        if !gates.isEmpty {
            let gate = gates.removeFirst()
            current = gate
            await gate.arrive()
        }
    }

    func stop() {
        stops += 1
        current?.open()
    }
}

/// Keeps choices in memory, as the defaults database would on disk.
final class FakePreferences: Preferences {
    private let kept = Mutex([String: String]())

    func text(for key: String) -> String? { kept.withLock { $0[key] } }
    func keep(_ text: String?, for key: String) { kept.withLock { $0[key] = text } }
}
