import Foundation
import Synchronization

@testable import OmCore

/// Answers requests from a prepared list, in order, and remembers what was
/// asked.
final class FakeTransport: Transport {
    enum Answer {
        case reply(status: Int, body: String)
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
