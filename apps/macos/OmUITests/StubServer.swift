import Foundation
import Network
import Synchronization

/// A stand-in for the om server, on this machine, for the length of one test.
///
/// It answers the routes the app uses in the shapes `docs/api/openapi.json`
/// describes. The tests never reach the real server, and the real backend
/// cannot run on a macOS runner (it needs Docker), so the app is tested
/// against this, and the backend against its own tests (ADR 0028).
final class StubServer: Sendable {
    /// The code the stub accepts.
    static let rightCode = "123456"
    /// A code that finds sign-in locked.
    static let lockedCode = "000000"
    private static let token = "stub-session-token"

    private let listener: NWListener
    /// What `GET /entries` returns: entries as JSON, newest first, by page.
    private let pages = Mutex<[[String]]>([])
    private let signOuts = Mutex(0)

    /// The address to give the app.
    let url: URL

    init() throws {
        listener = try NWListener(using: .tcp, on: .any)
        let ready = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { state in
            if case .ready = state { ready.signal() }
        }
        listener.newConnectionHandler = { _ in }
        listener.start(queue: .global())
        guard ready.wait(timeout: .now() + 5) == .success, let port = listener.port else {
            throw URLError(.cannotConnectToHost)
        }
        url = URL(string: "http://127.0.0.1:\(port.rawValue)")!
        listener.newConnectionHandler = { [self] connection in
            connection.start(queue: .global())
            receive(on: connection, so: Data())
        }
    }

    deinit { listener.cancel() }

    /// Sets what the timeline holds from now on.
    func show(pages new: [[String]]) {
        pages.withLock { $0 = new }
    }

    /// How many times the app ended its session.
    var signOutCount: Int { signOuts.withLock { $0 } }

    // MARK: Reading a request

    private func receive(on connection: NWConnection, so far: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { [self] data, _, _, error in
            var all = far
            all.append(data ?? Data())
            guard let headEnd = all.firstRange(of: Data("\r\n\r\n".utf8)) else {
                if error == nil { receive(on: connection, so: all) } else { connection.cancel() }
                return
            }
            let head = String(decoding: all[..<headEnd.lowerBound], as: UTF8.self)
            let lines = head.components(separatedBy: "\r\n")
            var headers: [String: String] = [:]
            for line in lines.dropFirst() {
                let parts = line.split(separator: ":", maxSplits: 1)
                if parts.count == 2 {
                    headers[parts[0].lowercased()] = parts[1].trimmingCharacters(in: .whitespaces)
                }
            }
            let body = all[headEnd.upperBound...]
            if body.count < Int(headers["content-length"] ?? "0") ?? 0 {
                receive(on: connection, so: all)
                return
            }
            let request = lines[0].split(separator: " ")
            let (status, answer) = respond(
                method: String(request[0]), target: String(request[1]),
                authorization: headers["authorization"], body: String(decoding: body, as: UTF8.self))
            let reply =
                "HTTP/1.1 \(status)\r\nContent-Type: application/json\r\nContent-Length: \(answer.utf8.count)\r\nConnection: close\r\n\r\n\(answer)"
            connection.send(content: Data(reply.utf8), completion: .contentProcessed { _ in connection.cancel() })
        }
    }

    // MARK: Answering

    private func respond(method: String, target: String, authorization: String?, body: String) -> (String, String) {
        let parts = target.split(separator: "?", maxSplits: 1)
        let path = String(parts[0])
        let query = parts.count > 1 ? String(parts[1]) : ""

        if method == "POST", path == "/session" {
            if body.contains("\"\(Self.rightCode)\"") {
                return ("201 Created", #"{"token":"\#(Self.token)"}"#)
            }
            if body.contains("\"\(Self.lockedCode)\"") {
                return ("429 Too Many Requests", #"{"error":"locked","retry_after_seconds":3600}"#)
            }
            return ("401 Unauthorized", #"{"error":"wrong_code"}"#)
        }
        guard authorization == "Bearer \(Self.token)" else {
            return ("401 Unauthorized", #"{"error":"not_signed_in"}"#)
        }
        if method == "DELETE", path == "/session" {
            signOuts.withLock { $0 += 1 }
            return ("204 No Content", "")
        }
        if method == "GET", path == "/entries" {
            // The cursor is simply the number of the page that comes next.
            let index = query.hasPrefix("before=") ? Int(query.dropFirst("before=".count)) ?? 0 : 0
            let all = pages.withLock { $0 }
            let entries = index < all.count ? all[index] : []
            let next = index + 1 < all.count ? "\"\(index + 1)\"" : "null"
            return ("200 OK", #"{"entries":[\#(entries.joined(separator: ","))],"next":\#(next)}"#)
        }
        return ("404 Not Found", #"{"error":"not_found"}"#)
    }

    // MARK: Entries

    /// An entry as the server describes it.
    static func entry(
        _ number: Int, at time: String, seconds: Int, transcription: String, text: String? = nil
    ) -> String {
        let transcript =
            text.map { #"{"text":"\#($0)","model":"whisper.cpp ggml-medium-q5_0","detail":{"language":"en"}}"# } ?? "null"
        let id = "019b0000-0000-7000-8000-\(String(format: "%012d", number))"
        return #"""
            {"id":"\#(id)","kind":"voice","occurred_at":"\#(time)","recorded_at":"\#(time)",
             "blob":{"hash":"\#(String(repeating: "a", count: 64))","mime":"audio/flac","bytes":1000,"duration_ms":\#(seconds * 1000)},
             "transcript":\#(transcript),"transcription":"\#(transcription)"}
            """#
    }
}
