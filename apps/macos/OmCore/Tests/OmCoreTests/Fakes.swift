import Foundation
import Synchronization

@testable import OmCore

/// Answers requests from a prepared list, in order, and remembers what was
/// asked.
final class FakeTransport: Transport {
    enum Answer {
        case reply(status: Int, body: String)
        /// Answers only once the gate is opened.
        case held(Gate, status: Int, body: String)
        case noAnswer
    }

    private let answers: Mutex<[Answer]>
    private let asked = Mutex<[URLRequest]>([])

    init(_ answers: Answer...) {
        self.answers = Mutex(answers)
    }

    var requests: [URLRequest] { asked.withLock { $0 } }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        asked.withLock { $0.append(request) }
        let answer = answers.withLock { $0.isEmpty ? Answer.noAnswer : $0.removeFirst() }
        switch answer {
        case .held(let gate, let status, let body):
            await gate.arrive()
            let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
            return (Data(body.utf8), response)
        case .reply(let status, let body):
            let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
            return (Data(body.utf8), response)
        case .noAnswer:
            throw URLError(.cannotConnectToHost)
        }
    }
}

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

let serverURL = URL(string: "http://server.test")!

/// The JSON the server sends for an entry.
func entryJSON(_ number: Int, transcription: String? = "done", text: String? = "Hello") -> String {
    let transcript = text.map { #"{"text":"\#($0)","model":"whisper.cpp test","detail":{"language":"en"}}"# } ?? "null"
    let state = transcription.map { "\"\($0)\"" } ?? "null"
    return #"""
        {"id":"\#(entryID(number))","kind":"voice","occurred_at":"2026-12-28T10:00:00Z",
         "recorded_at":"2026-12-28T10:00:01.123456Z",
         "blob":{"hash":"abc","mime":"audio/flac","bytes":10,"duration_ms":4030},
         "transcript":\#(transcript),"transcription":\#(state)}
        """#
}

func entryID(_ number: Int) -> UUID {
    UUID(uuidString: "019b0000-0000-7000-8000-\(String(format: "%012d", number))")!
}

func pageJSON(_ entries: [String], next: String? = nil) -> String {
    #"{"entries":[\#(entries.joined(separator: ","))],"next":\#(next.map { "\"\($0)\"" } ?? "null")}"#
}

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

/// A new, empty place for recordings awaiting upload.
func temporaryOutbox() -> Outbox {
    Outbox(directory: temporaryOutboxDirectory())
}

func temporaryOutboxDirectory() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "outbox-\(UUID().uuidString)")
}
