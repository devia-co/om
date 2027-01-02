import CryptoKit
import Foundation
import Network
import Synchronization

/// A stand-in for the om server, on this machine, for the length of one test.
///
/// It answers the routes the app uses in the shapes `docs/api/openapi.json`
/// describes. The tests never reach the real server, and the real backend
/// cannot run on a macOS runner (it needs Docker), so the app is tested
/// against this, and the backend against its own tests (ADR 0028).
public final class StubServer: Sendable {
    /// The code the stub accepts.
    public static let rightCode = "123456"
    /// A code that finds sign-in locked.
    public static let lockedCode = "000000"
    private static let token = "stub-session-token"

    private let listener: NWListener
    /// What `GET /entries` returns: entries as JSON, newest first, by page.
    private let pages = Mutex<[[String]]>([])
    private let signOuts = Mutex(0)
    /// What the app has sent: recordings by hash, and the entries made for
    /// them, newest first.
    private let uploads = Mutex(Uploads())

    /// An entry the app created.
    private struct Created {
        let id: String
        let kind: String
        let occurredAt: String
        /// Empty for typed text, which has no file.
        let hash: String
        let mime: String
        /// What the transcript says, once there is one.
        var text: String?
        /// What a reader saw in it, for a picture, as the server says it.
        var description: String?
        var body: String?
        var parentID: String?
        /// A picture the app asked to be left unread.
        var isLeftUnread = false
        /// The scope it was last put in.
        var scope: String?
        /// How many times a reader has said what it shows.
        var readings = 0
        /// Asked to be read again, and not read since.
        var isToBeReadAgain = false
        /// For a link: its address and what is known of it, as JSON.
        var link: String?
        /// The stretch of its parent it is about, as JSON.
        var span: String?
    }

    private struct Uploads {
        var refused = false
        var largest: Int?
        var attempts = 0
        var blobs: [String: Data] = [:]
        var fetches = 0
        /// The media type each stored file came with.
        var types: [String: String] = [:]
        var entries: [Created] = []
        /// What the readings sent said they cost, added up.
        var tokens = 0
    }

    /// One request and its answer, as they went over the network.
    public struct Exchange: Sendable {
        public let method: String
        public let path: String
        /// The names of what the address asked for after its `?`.
        public let query: [String]
        public let requestType: String?
        public let requestBody: Data
        public let status: Int
        public let answerType: String?
        public let answerBody: Data
    }

    private let kept = Mutex<[Exchange]>([])
    /// Everything asked and answered so far, in order. The tests that keep
    /// the stand-in honest compare it with the API's description (ADR 0032).
    public var exchanges: [Exchange] { kept.withLock { $0 } }

    private let held = Mutex<String?>(nil)
    /// While set, requests whose path starts with this are answered only
    /// once it is cleared: each has arrived, and is in `exchanges`, but
    /// nothing goes back. For tests that act while a request is under way.
    public var holdsPath: String? {
        get { held.withLock { $0 } }
        set { held.withLock { $0 = newValue } }
    }

    /// The address to give the app.
    public let url: URL

    /// Set once it has stopped: whoever still gets through is hung up on.
    private let gone = Mutex(false)
    /// Signalled when the system has closed the port.
    private let closed: DispatchSemaphore

    public init() throws {
        listener = try NWListener(using: .tcp, on: .any)
        let ready = DispatchSemaphore(value: 0)
        let closed = DispatchSemaphore(value: 0)
        self.closed = closed
        listener.stateUpdateHandler = { state in
            if case .ready = state { ready.signal() }
            if case .cancelled = state { closed.signal() }
        }
        listener.newConnectionHandler = { _ in }
        listener.start(queue: .global())
        guard ready.wait(timeout: .now() + 5) == .success, let port = listener.port else {
            throw URLError(.cannotConnectToHost)
        }
        url = URL(string: "http://127.0.0.1:\(port.rawValue)")!
        listener.newConnectionHandler = { [self] connection in
            if gone.withLock({ $0 }) {
                connection.cancel()
                return
            }
            connection.start(queue: .global())
            receive(on: connection, so: Data())
        }
    }

    deinit { listener.cancel() }

    /// Stops answering, as a server that has gone away.
    ///
    /// The port is closed by the time this returns. Closing is not
    /// immediate, and a request made right after used to be answered now
    /// and then, which failed a test on a CI machine.
    public func stop() {
        gone.withLock { $0 = true }
        listener.cancel()
        _ = closed.wait(timeout: .now() + 5)
    }

    /// Sets what the timeline holds from now on.
    public func show(pages new: [[String]]) {
        pages.withLock { $0 = new }
    }

    /// How many times the app ended its session.
    public var signOutCount: Int { signOuts.withLock { $0 } }

    /// While true, storing a recording fails, as if the server were unwell.
    public var refusesUploads: Bool {
        get { uploads.withLock { $0.refused } }
        set { uploads.withLock { $0.refused = newValue } }
    }

    /// When set, a recording of more bytes than this is refused as too
    /// large, as the server does past its own limit.
    public var largestUpload: Int? {
        get { uploads.withLock { $0.largest } }
        set { uploads.withLock { $0.largest = newValue } }
    }

    /// How many times the app tried to store a recording.
    public var uploadAttempts: Int { uploads.withLock { $0.attempts } }
    /// The recordings that arrived whole.
    public var storedRecordings: [Data] { uploads.withLock { Array($0.blobs.values) } }
    /// How many entries the app created.
    /// The media types of the files received, in no particular order.
    public var storedTypes: [String] { uploads.withLock { Array($0.types.values) } }
    /// The kinds of the entries the app created, newest first.
    public var createdKinds: [String] { uploads.withLock { $0.entries.map(\.kind) } }
    /// What the documents the app started say now, newest first.
    public var documents: [String] {
        uploads.withLock { $0.entries.filter { $0.kind == "document" }.compactMap(\.body) }
    }
    /// How many times the app has said what a picture shows, over all
    /// pictures.
    public var readingCount: Int { uploads.withLock { $0.entries.map(\.readings).reduce(0, +) } }
    /// The scopes the entries the app created are in now, in order.
    public var scopesInUse: [String] { uploads.withLock { Set($0.entries.compactMap(\.scope)).sorted() } }
    /// The words of the entries the app created, newest first.
    public var createdBodies: [String?] { uploads.withLock { $0.entries.map(\.body) } }
    /// How many of the entries the app created are about another entry.
    public var createdAnnotationCount: Int { uploads.withLock { $0.entries.count { $0.parentID != nil } } }
    public var createdEntryCount: Int { uploads.withLock { $0.entries.count } }
    /// How many times the app fetched a recording to play it.
    public var recordingFetches: Int { uploads.withLock { $0.fetches } }

    /// Gives every entry the app created its transcript, as the server does
    /// once the background job has run.
    public func finishTranscriptions(with text: String) {
        uploads.withLock { state in
            for index in state.entries.indices where state.entries[index].kind == "voice" {
                state.entries[index].text = text
            }
        }
    }

    /// Has every picture the app sent read, as the server does once the
    /// background job has run. The reader here sees the same small sketch
    /// in every picture.
    public func finishReadings() {
        uploads.withLock { state in
            for index in state.entries.indices where state.entries[index].kind == "image" {
                state.entries[index].description = Self.description
            }
        }
    }

    /// What the stand-in's reader sees in a picture.
    public static let seen = "A sketch of making tea: the kettle fills the teapot."
    public static let doubt = "a word under the teapot"

    private static let description = #"""
        {"text":"\#(seen)","model":"stand-in reader","doubts":["\#(doubt)"],
         "diagram":{"size":[400.0,240.0],
          "shapes":[
           {"id":"kitchen","at":[10.0,10.0,390.0,230.0],"outline":"rounded","lines":["Kitchen"],"group":true,"dashed":true,"fill":null,"stroke":null},
           {"id":"kettle","at":[40.0,90.0,160.0,160.0],"outline":"rectangle","lines":["Kettle"],"group":false,"dashed":false,"fill":"#fff3c4","stroke":null},
           {"id":"teapot","at":[250.0,90.0,360.0,160.0],"outline":"ellipse","lines":["Teapot"],"group":false,"dashed":false,"fill":"#fff3c4","stroke":null}],
          "links":[{"from":"kettle","to":"teapot","route":[[160.0,125.0],[250.0,125.0]],"arrow":"end","dashed":false,"text":"fills","text_at":[205.0,112.0],"text_fill":"#202020","stroke":null}],
          "texts":[{"at":[200.0,205.0],"width":60.0,"text":"5 minutes","colour":"#cc0000"}]}}
        """#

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
            let answer = respond(
                method: String(request[0]), target: String(request[1]), headers: headers, body: Data(body))
            let target = URLComponents(string: String(request[1]))
            kept.withLock {
                $0.append(
                    Exchange(
                        method: String(request[0]), path: target?.path ?? String(request[1]),
                        query: (target?.queryItems ?? []).map(\.name), requestType: headers["content-type"],
                        requestBody: Data(body), status: Int(answer.status.prefix(3)) ?? 0, answerType: answer.type,
                        answerBody: answer.body))
            }
            var reply = Data(
                "HTTP/1.1 \(answer.status)\r\nContent-Type: \(answer.type)\r\nContent-Length: \(answer.body.count)\r\nConnection: close\r\n\r\n"
                    .utf8)
            reply.append(answer.body)
            deliver(reply, for: target?.path ?? "", on: connection)
        }
    }

    private func deliver(_ reply: Data, for path: String, on connection: NWConnection) {
        if let holdsPath, path.hasPrefix(holdsPath) {
            DispatchQueue.global().asyncAfter(deadline: .now() + .milliseconds(5)) { [self] in
                deliver(reply, for: path, on: connection)
            }
            return
        }
        connection.send(content: reply, completion: .contentProcessed { _ in connection.cancel() })
    }

    // MARK: Answering

    private struct Answer {
        let status: String
        var type = "application/json"
        let body: Data
    }

    private func respond(method: String, target: String, headers: [String: String], body: Data) -> Answer {
        let parts = target.split(separator: "?", maxSplits: 1)
        let path = String(parts[0])
        let query = parts.count > 1 ? String(parts[1]) : ""
        let authorized = headers["authorization"] == "Bearer \(Self.token)"

        if path.hasPrefix("/blobs/") {
            guard authorized else { return Answer(status: "401 Unauthorized", body: Data(#"{"error":"not_signed_in"}"#.utf8)) }
            let hash = String(path.dropFirst("/blobs/".count))
            if method == "PUT" { return store(body, as: hash, type: headers["content-type"]) }
            let found = uploads.withLock { state -> (Data, String)? in
                state.fetches += 1
                return state.blobs[hash].flatMap { file in state.types[hash].map { (file, $0) } }
            }
            guard method == "GET", let found else {
                return Answer(status: "404 Not Found", body: Data(#"{"error":"not_found"}"#.utf8))
            }
            return Answer(status: "200 OK", type: found.1, body: found.0)
        }
        let (status, text) = respondInText(
            method: method, path: path, query: query, authorized: authorized,
            body: String(decoding: body, as: UTF8.self))
        return Answer(status: status, body: Data(text.utf8))
    }

    /// `PUT /blobs/{hash}`: accepts a FLAC file whose contents match its address.
    private func store(_ body: Data, as hash: String, type: String?) -> Answer {
        let (refused, largest) = uploads.withLock { state -> (Bool, Int?) in
            state.attempts += 1
            return (state.refused, state.largest)
        }
        if refused {
            return Answer(status: "503 Service Unavailable", body: Data())
        }
        if let largest, body.count > largest {
            return Answer(status: "413 Content Too Large", body: Data())
        }
        let starts: [String: [UInt8]] = [
            "audio/flac": Array("fLaC".utf8), "image/png": [0x89, 0x50, 0x4E, 0x47], "image/jpeg": [0xFF, 0xD8, 0xFF],
        ]
        guard let type, let start = starts[type] else {
            return Answer(status: "415 Unsupported Media Type", body: Data(#"{"error":"unsupported_type"}"#.utf8))
        }
        let actual = SHA256.hash(data: body).map { String(format: "%02x", $0) }.joined()
        guard actual == hash else {
            return Answer(status: "422 Unprocessable Content", body: Data(#"{"error":"hash_mismatch"}"#.utf8))
        }
        guard body.starts(with: start) else {
            let reason = type == "audio/flac" ? "not_flac" : "not_an_image"
            return Answer(status: "422 Unprocessable Content", body: Data(#"{"error":"\#(reason)"}"#.utf8))
        }
        let isNew = uploads.withLock { state in
            state.types[hash] = type
            return state.blobs.updateValue(body, forKey: hash) == nil
        }
        return Answer(status: isNew ? "201 Created" : "200 OK", body: Data())
    }

    /// `PUT /entries/{id}/description`: keeps what an app's reader saw in a
    /// picture, and says it back the way the server does.
    /// `PUT /entries/{id}/document`: the document says what was sent.
    private func write(_ id: String, with body: String) -> (String, String) {
        guard
            let sent = try? JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any],
            let text = sent["body"] as? String
        else {
            return ("422 Unprocessable Content", "")
        }
        return uploads.withLock { state in
            guard let index = state.entries.firstIndex(where: { $0.id == id && $0.kind == "document" }) else {
                return ("404 Not Found", #"{"error":"not_found"}"#)
            }
            state.entries[index].body = text
            return ("200 OK", Self.entry(state.entries[index]))
        }
    }

    private func describe(_ id: String, with body: String) -> (String, String) {
        guard
            let sent = try? JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any],
            let model = sent["model"] as? String, let text = sent["description"] as? String
        else {
            return ("422 Unprocessable Content", "")
        }
        var kept: [String: Any] = [
            "text": text, "model": model, "diagram": sent["diagram"] ?? NSNull(), "doubts": sent["doubts"] ?? [String](),
        ]
        kept["check"] = sent["check"]
        let description = String(decoding: try! JSONSerialization.data(withJSONObject: kept), as: UTF8.self)
        return uploads.withLock { state in
            guard let index = state.entries.firstIndex(where: { $0.id == id && $0.kind == "image" }) else {
                return ("404 Not Found", #"{"error":"not_found"}"#)
            }
            state.entries[index].description = description
            state.tokens += sent["tokens"] as? Int ?? 0
            state.entries[index].readings += 1
            state.entries[index].isToBeReadAgain = false
            return ("204 No Content", "")
        }
    }

    /// `POST /entries/{id}/reading`: the picture waits to be read again.
    private func readAgain(_ id: String) -> (String, String) {
        uploads.withLock { state in
            guard let index = state.entries.firstIndex(where: { $0.id == id && $0.kind == "image" }) else {
                return ("404 Not Found", #"{"error":"not_found"}"#)
            }
            state.entries[index].isToBeReadAgain = true
            state.entries[index].isLeftUnread = false
            return ("204 No Content", "")
        }
    }

    /// `POST /entries`: creates the entry once, however often it is asked.
    private func createEntry(from body: String) -> (String, String) {
        guard
            let sent = try? JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any],
            case let new = sent.compactMapValues({ $0 as? String }),
            let id = new["id"], let occurredAt = new["occurred_at"],
            let kind = new["kind"], ["voice", "image", "text", "scope", "link", "document"].contains(kind)
        else {
            return ("422 Unprocessable Content", #"{"error":"invalid"}"#)
        }
        // A link is its address; a stretch is kept as it was sent.
        let written = { (name: String) -> String? in
            guard let value = sent[name] as? [String: Any],
                let json = try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])
            else { return nil }
            return String(decoding: json, as: UTF8.self)
        }
        let link = written("link")
        guard (kind == "link") == (link != nil) else {
            return ("422 Unprocessable Content", #"{"error":"bad_link"}"#)
        }
        let typed = new["body"].flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
        let parentID = new["parent_id"]
        return uploads.withLock { state in
            if kind == "scope" {
                // A mark: the entry it is about is in that scope from now
                // on, and the mark itself is not a row of the timeline.
                guard let index = state.entries.firstIndex(where: { $0.id == parentID }) else {
                    return ("422 Unprocessable Content", #"{"error":"unknown_parent"}"#)
                }
                state.entries[index].scope = typed
                let mark = Created(
                    id: id, kind: "text", occurredAt: occurredAt, hash: "", mime: "", text: nil, body: typed,
                    parentID: parentID)
                return ("201 Created", Self.entry(mark).replacing(#""kind":"text""#, with: #""kind":"scope""#))
            }
            var mime = ""
            var typed = typed
            if kind == "document" {
                // A document may say nothing yet; what it says can change.
                guard new["blob_hash"] == nil else {
                    return ("422 Unprocessable Content", #"{"error":"wrong_blob_type"}"#)
                }
                typed = new["body"] ?? ""
            } else if kind == "link" {
                guard new["blob_hash"] == nil else {
                    return ("422 Unprocessable Content", #"{"error":"wrong_blob_type"}"#)
                }
            } else if kind == "text" {
                guard new["blob_hash"] == nil else {
                    return ("422 Unprocessable Content", #"{"error":"wrong_blob_type"}"#)
                }
                guard typed != nil else {
                    return ("422 Unprocessable Content", #"{"error":"empty_text"}"#)
                }
            } else {
                guard let stored = new["blob_hash"].flatMap({ state.types[$0] }) else {
                    return ("422 Unprocessable Content", #"{"error":"unknown_blob"}"#)
                }
                guard stored.hasPrefix(kind == "voice" ? "audio/" : "image/") else {
                    return ("422 Unprocessable Content", #"{"error":"wrong_blob_type"}"#)
                }
                mime = stored
            }
            if let parentID, !state.entries.contains(where: { $0.id == parentID }) {
                return ("422 Unprocessable Content", #"{"error":"unknown_parent"}"#)
            }
            let existed = state.entries.contains { $0.id == id }
            if !existed {
                state.entries.insert(
                    Created(
                        id: id, kind: kind, occurredAt: occurredAt, hash: new["blob_hash"] ?? "", mime: mime,
                        text: nil, body: typed, parentID: parentID,
                        isLeftUnread: sent["read"] as? Bool == false, link: link, span: written("span")),
                    at: 0)
            }
            let entry = state.entries.first { $0.id == id }!
            return (existed ? "200 OK" : "201 Created", Self.entry(entry))
        }
    }

    private func respondInText(
        method: String, path: String, query: String, authorized: Bool, body: String
    ) -> (String, String) {
        if method == "POST", path == "/session" {
            if body.contains("\"\(Self.rightCode)\"") {
                return ("201 Created", #"{"token":"\#(Self.token)"}"#)
            }
            if body.contains("\"\(Self.lockedCode)\"") {
                return ("429 Too Many Requests", #"{"error":"locked","retry_after_seconds":3600}"#)
            }
            return ("401 Unauthorized", #"{"error":"wrong_code"}"#)
        }
        if method == "GET", path == "/oembed" {
            // What a video is called, as the place that knows videos says it.
            return ("200 OK", #"{"title":"How a harbour works","author_name":"Tide Films"}"#)
        }
        guard authorized else {
            return ("401 Unauthorized", #"{"error":"not_signed_in"}"#)
        }
        if method == "POST", path == "/entries" {
            return createEntry(from: body)
        }
        if method == "PUT", path.hasPrefix("/entries/"), path.hasSuffix("/document") {
            return write(String(path.dropFirst("/entries/".count).dropLast("/document".count)), with: body)
        }
        if method == "PUT", path.hasPrefix("/entries/"), path.hasSuffix("/description") {
            return describe(String(path.dropFirst("/entries/".count).dropLast("/description".count)), with: body)
        }
        if method == "POST", path.hasPrefix("/entries/"), path.hasSuffix("/reading") {
            return readAgain(String(path.dropFirst("/entries/".count).dropLast("/reading".count)))
        }
        if method == "GET", path == "/scopes" {
            let names = scopesInUse
            return ("200 OK", #"{"scopes":\#(String(decoding: try! JSONEncoder().encode(names), as: UTF8.self))}"#)
        }
        if method == "DELETE", path == "/session" {
            signOuts.withLock { $0 += 1 }
            return ("204 No Content", "")
        }
        if method == "GET", path == "/entries" {
            let items = URLComponents(string: "?\(query)")?.queryItems ?? []
            let all = pages.withLock { $0 }
            let words = items.first(where: { $0.name == "q" })?.value
            let scope = items.first(where: { $0.name == "scope" })?.value
            if words != nil || scope != nil {
                // A search, one scope, or a search in one scope: everything
                // that fits, on one page. The real server's matching is
                // tested with the backend.
                var found =
                    if let scope {
                        uploads.withLock { $0.entries.filter { $0.scope == scope }.map(Self.entry) }
                    } else {
                        uploads.withLock { $0.entries.map(Self.entry) } + all.joined()
                    }
                if let words {
                    found = found.filter { $0.localizedCaseInsensitiveContains(words) }
                }
                return ("200 OK", #"{"entries":[\#(found.joined(separator: ","))],"next":null}"#)
            }
            // The cursor is simply the number of the page that comes next.
            let index = items.first { $0.name == "before" }.flatMap { Int($0.value ?? "") } ?? 0
            // What the app recorded is newer than anything prepared.
            let recorded = index == 0 ? uploads.withLock { $0.entries.map(Self.entry) } : []
            let entries = recorded + (index < all.count ? all[index] : [])
            let next = index + 1 < all.count ? "\"\(index + 1)\"" : "null"
            return ("200 OK", #"{"entries":[\#(entries.joined(separator: ","))],"next":\#(next)}"#)
        }
        if method == "GET", path == "/usage" {
            // The sums, with every day being the first one.
            return uploads.withLock { state in
                let kinds = state.entries.map(\.kind)
                let count = { (kind: String) in kinds.filter { $0 == kind }.count }
                let bytes = state.blobs.values.reduce(0) { $0 + $1.count }
                let since = kinds.isEmpty ? "null" : #""2026-12-29T10:00:00Z""#
                return (
                    "200 OK",
                    """
                    {"bytes":\(bytes),"pictures":\(count("image")),"recordings":\(count("voice")),\
                    "notes":\(count("text")),"tokens":\(state.tokens),"tokens_per_day":\(state.tokens),"since":\(since)}
                    """
                )
            }
        }
        return ("404 Not Found", #"{"error":"not_found"}"#)
    }

    // MARK: Entries

    /// An entry the app created, as the server describes it.
    private static func entry(_ entry: Created) -> String {
        // Typed text goes through a JSON encoder, for its quotes and lines.
        let quoted = { (text: String?) in
            text.map { String(decoding: try! JSONEncoder().encode($0), as: UTF8.self) } ?? "null"
        }
        let start = #"""
            {"id":"\#(entry.id)","kind":"\#(entry.kind)","occurred_at":"\#(entry.occurredAt)",
             "recorded_at":"\#(entry.occurredAt)","body":\#(quoted(entry.body)),"parent_id":\#(quoted(entry.parentID)),
             "scope":\#(quoted(entry.scope)),"link":\#(entry.link ?? "null"),"span":\#(entry.span ?? "null"),
             "changed_at":\#(entry.kind == "document" ? quoted(entry.occurredAt) : "null"),
            """#
        if entry.kind == "text" || entry.kind == "link" || entry.kind == "document" {
            return start + #""blob":null,"transcript":null,"transcription":null,"description":null,"reading":null}"#
        }
        if entry.kind == "image" {
            return start + #"""
                "blob":{"hash":"\#(entry.hash)","mime":"\#(entry.mime)","bytes":1000,"duration_ms":null},
                "transcript":null,"transcription":null,
                "description":\#(entry.description ?? "null"),"reading":\#(entry.isLeftUnread ? "null" : entry.description == nil || entry.isToBeReadAgain ? #""waiting""# : #""done""#)}
                """#
        }
        let transcript =
            entry.text.map { #"{"text":"\#($0)","model":"whisper.cpp ggml-medium-q5_0","detail":{"language":"en"}}"# }
            ?? "null"
        return start + #"""
            "blob":{"hash":"\#(entry.hash)","mime":"audio/flac","bytes":1000,"duration_ms":1542},
            "transcript":\#(transcript),"transcription":"\#(entry.text == nil ? "waiting" : "done")",
            "description":null,"reading":null}
            """#
    }

    /// A link as the server describes it.
    public static func link(_ number: Int, at time: String, url: String) -> String {
        #"""
        {"id":"00000000-0000-7000-8000-\#(String(format: "%012d", number))","kind":"link","occurred_at":"\#(time)",
         "recorded_at":"\#(time)","body":null,"parent_id":null,"scope":null,"link":{"url":"\#(url)"},"span":null,
         "blob":null,"transcript":null,"transcription":null,"description":null,"reading":null}
        """#
    }

    /// An entry as the server describes it.
    public static func entry(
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
