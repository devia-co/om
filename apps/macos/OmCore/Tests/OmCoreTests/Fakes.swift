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

/// What a recording made in tests contains.
let recordedAudio = Data("fLaC, as far as these tests care".utf8)

/// "Records" by writing `recordedAudio` to a new file.
@MainActor
final class FakeRecorder: Recorder {
    var startError: RecorderError?
    var stopError: RecorderError?
    /// Holds `start` back.
    var gate: Gate?
    private(set) var starts = 0
    private(set) var cancels = 0
    let level = 0.25

    func start() async throws(RecorderError) {
        starts += 1
        await gate?.arrive()
        if let startError { throw startError }
    }

    func stop() async throws(RecorderError) -> URL {
        if let stopError { throw stopError }
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        try! recordedAudio.write(to: file)
        return file
    }

    func cancel() {
        cancels += 1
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
