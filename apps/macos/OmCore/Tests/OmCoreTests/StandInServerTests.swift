import CryptoKit
import Foundation
import OmStandIn
import Synchronization
import Testing

@testable import OmCore

/// Sends requests for real and remembers each one with its answer.
private final class RecordingTransport: Transport {
    private let session = URLSession(configuration: .ephemeral)
    private let kept = Mutex<[APIDescription.Exchange]>([])

    var exchanges: [APIDescription.Exchange] { kept.withLock { $0 } }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let (body, response) = try await session.data(for: request)
        let answer = response as! HTTPURLResponse
        let url = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!
        kept.withLock {
            $0.append(
                APIDescription.Exchange(
                    method: request.httpMethod ?? "GET", path: url.path,
                    query: (url.queryItems ?? []).map(\.name),
                    requestType: request.value(forHTTPHeaderField: "Content-Type"),
                    requestBody: request.httpBody ?? Data(),
                    status: answer.statusCode,
                    answerType: answer.value(forHTTPHeaderField: "Content-Type"),
                    answerBody: body))
        }
        return (body, answer)
    }
}

/// The app is tested end to end against a stand-in server, because the real
/// one cannot run where those tests run (ADR 0028). These tests are what
/// keeps the stand-in honest: everything the app's client and the stand-in
/// say to each other must have the shape the real server's own description
/// gives (ADR 0032).
@Suite struct StandInServerTests {
    private let audio = Data("fLaC, as far as the stand-in cares".utf8)
    private var hash: String { SHA256.hash(data: audio).map { String(format: "%02x", $0) }.joined() }

    @Test func theClientAndTheStandInSpeakAsTheAPIIsDescribed() async throws {
        let description = try APIDescription()
        let stub = try StubServer()
        let transport = RecordingTransport()
        let server = Server(baseURL: stub.url, transport: transport)

        // Signing in: refused, locked, accepted.
        await #expect(throws: ServerError.wrongCode) { try await server.signIn(code: "111111") }
        await #expect(throws: ServerError.locked(retryAfterSeconds: 3600)) {
            try await server.signIn(code: StubServer.lockedCode)
        }
        let token = try await server.signIn(code: StubServer.rightCode)

        // An empty timeline, and no timeline without a session.
        #expect(try await server.entries(token: token) == Page(entries: [], next: nil))
        await #expect(throws: ServerError.notSignedIn) { try await server.entries(token: "not a session") }

        // A recording and its entry, each sent twice.
        try await server.store(audio, hash: hash, token: token)
        try await server.store(audio, hash: hash, token: token)
        let moment = Date(timeIntervalSince1970: 1_798_538_400.25)
        let created = try await server.createEntry(id: entryID(7), occurredAt: moment, blobHash: hash, token: token)
        let again = try await server.createEntry(id: entryID(7), occurredAt: moment, blobHash: hash, token: token)
        #expect(created == again)
        #expect(created.isBeingTranscribed)
        // A recording larger than the server accepts.
        stub.largestUpload = 8
        await #expect(throws: ServerError.tooLarge) { try await server.store(audio, hash: hash, token: token) }
        stub.largestUpload = nil
        // An entry for a file that was never stored.
        await #expect(throws: ServerError.unexpected(status: 422)) {
            try await server.createEntry(
                id: entryID(8), occurredAt: moment, blobHash: String(repeating: "0", count: 64), token: token)
        }

        // The entry in the timeline, before and after its transcript.
        #expect(try await server.entries(token: token).entries == [created])

        // A picture and its entry; then a file that is not the picture it
        // says it is, and a picture entry made of the recording.
        let pictureHash = SHA256.hash(data: pngPicture).map { String(format: "%02x", $0) }.joined()
        try await server.store(pngPicture, hash: pictureHash, mime: "image/png", token: token)
        let picture = try await server.createEntry(
            id: entryID(9), kind: "image", occurredAt: moment, blobHash: pictureHash, token: token)
        #expect(picture.isPicture)
        #expect(picture.blob?.mime == "image/png")
        #expect(try await server.blob(hash: pictureHash, token: token) == pngPicture)
        await #expect(throws: ServerError.unexpected(status: 422)) {
            try await server.store(pngPicture, hash: pictureHash, mime: "image/jpeg", token: token)
        }
        await #expect(throws: ServerError.unexpected(status: 422)) {
            try await server.createEntry(id: entryID(10), kind: "image", occurredAt: moment, blobHash: hash, token: token)
        }
        #expect(try await server.entries(token: token).entries == [picture, created])

        // A typed note about the picture, with quotes and a new line in it;
        // then one about nothing that exists, and one with nothing typed.
        let words = "The \"error\" shows\nafter login."
        let note = try await server.createEntry(
            id: entryID(11), kind: "text", occurredAt: moment, blobHash: nil, body: words, parentID: entryID(9),
            token: token)
        #expect(note.isText)
        #expect(note.body == words)
        #expect(note.parentID == entryID(9))
        #expect(note.blob == nil)
        await #expect(throws: ServerError.unexpected(status: 422)) {
            try await server.createEntry(
                id: entryID(12), kind: "text", occurredAt: moment, blobHash: nil, body: "x", parentID: entryID(99),
                token: token)
        }
        await #expect(throws: ServerError.unexpected(status: 422)) {
            try await server.createEntry(
                id: entryID(12), kind: "text", occurredAt: moment, blobHash: nil, body: "  ", token: token)
        }
        #expect(try await server.entries(token: token).entries == [note, picture, created])
        stub.finishTranscriptions(with: "This is a test recording.")
        let transcribed = try await server.entries(token: token).entries
        #expect(transcribed.map(\.transcript?.text) == [nil, nil, "This is a test recording."])

        // Prepared entries, in pages, and a search.
        stub.show(pages: [
            [StubServer.entry(3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "waiting")],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done", text: "Remember to buy coffee.")
            ],
        ])
        let first = try await server.entries(token: token)
        #expect(first.entries.count == 4)
        let second = try await server.entries(token: token, before: try #require(first.next))
        #expect(second.entries.map(\.id) == [entryID(1)])
        #expect(second.next == nil)
        #expect(try await server.entries(token: token, search: "coffee").entries.map(\.id) == [entryID(1)])

        // Listening: the recording, and one that does not exist.
        #expect(try await server.blob(hash: hash, token: token) == audio)
        await #expect(throws: ServerError.unexpected(status: 404)) {
            try await server.blob(hash: String(repeating: "0", count: 64), token: token)
        }

        // Signing out, and trying to without a session.
        try await server.signOut(token: token)
        await #expect(throws: ServerError.notSignedIn) { try await server.signOut(token: "not a session") }

        // Every one of those exchanges is as the API is described.
        let problems = transport.exchanges.flatMap { description.problems(in: $0) }
        #expect(problems.isEmpty, "\(problems.joined(separator: "\n"))")
        // And together they used every route the app's client has.
        #expect(
            Set(transport.exchanges.compactMap { description.route(of: $0) }) == [
                "POST /session", "DELETE /session", "GET /entries", "POST /entries",
                "PUT /blobs/{hash}", "GET /blobs/{hash}",
            ])
        #expect(transport.exchanges.count == 30)
    }

    // The check above is worth something only if it can fail. These give it
    // exchanges that are wrong in one way each.

    private func exchange(
        _ method: String, _ path: String, query: [String] = [], send: String = "", sendAs: String? = nil,
        status: Int, answer: String = "", answerAs: String? = "application/json"
    ) -> APIDescription.Exchange {
        APIDescription.Exchange(
            method: method, path: path, query: query, requestType: sendAs, requestBody: Data(send.utf8),
            status: status, answerType: answer.isEmpty ? nil : answerAs, answerBody: Data(answer.utf8))
    }

    private let goodEntry = #"""
        {"id":"019b0000-0000-7000-8000-000000000001","kind":"voice","occurred_at":"2026-12-28T10:00:00Z",
         "recorded_at":"2026-12-28T10:00:01.123456Z",
         "blob":{"hash":"abc","mime":"audio/flac","bytes":10,"duration_ms":null},
         "transcript":{"text":"Hello","model":"m","detail":{"language":"en","anything":[1,2.5,true]}},
         "transcription":"done"}
        """#

    @Test func aGoodExchangeHasNoProblems() throws {
        let description = try APIDescription()

        let page = exchange("GET", "/entries", query: ["before", "q"], status: 200, answer: #"{"entries":[\#(goodEntry)],"next":null}"#)
        let signOut = exchange("DELETE", "/session", status: 204)

        #expect(description.problems(in: page) == [])
        #expect(description.problems(in: signOut) == [])
    }

    @Test(arguments: [
        // A field the server does not send.
        (#""kind":"voice""#, #""kind":"voice","duration":3"#, "`duration` is not a described field"),
        // A field the server always sends, left out.
        (#""kind":"voice","#, "", "`kind` is missing"),
        // The wrong kind of value.
        (#""bytes":10"#, #""bytes":"10""#, "is string, described as integer"),
        (#""bytes":10"#, #""bytes":10.5"#, "is number, described as integer"),
        (#""transcription":"done""#, #""transcription":true"#, "is boolean, described as string or null"),
        // Text that is not what its format says.
        (#""id":"019b0000-0000-7000-8000-000000000001""#, #""id":"seven""#, "is not a uuid"),
        (#""occurred_at":"2026-12-28T10:00:00Z""#, #""occurred_at":"yesterday""#, "is not a date-time"),
        // Something where a file or nothing was described.
        (#""blob":{"hash":"abc","mime":"audio/flac","bytes":10,"duration_ms":null}"#, #""blob":"abc""#, "fits none of the described alternatives"),
    ])
    func aWrongAnswerIsNoticed(right: String, wrong: String, complaint: String) throws {
        let description = try APIDescription()
        #expect(goodEntry.contains(right))
        let entry = goodEntry.replacingOccurrences(of: right, with: wrong)

        let problems = description.problems(
            in: exchange("GET", "/entries", status: 200, answer: #"{"entries":[\#(entry)],"next":null}"#))

        #expect(problems.count == 1)
        #expect(problems.first?.contains(complaint) == true, "\(problems)")
    }

    @Test func otherMistakesAreNoticedToo() throws {
        let description = try APIDescription()
        let complaints = { (exchange: APIDescription.Exchange) in description.problems(in: exchange).joined() }
        let token = #"{"token":"t"}"#
        let code = #"{"code":"123456"}"#

        // A route, a status or a parameter that does not exist.
        #expect(complaints(exchange("GET", "/notes", status: 200)).contains("no such route"))
        #expect(complaints(exchange("PATCH", "/entries", status: 200)).contains("no such route"))
        #expect(complaints(exchange("DELETE", "/session", status: 200)).contains("not one this route gives"))
        #expect(complaints(exchange("GET", "/entries", query: ["search"], status: 200, answer: #"{"entries":[]}"#))
            .contains("`search` is not a parameter"))
        // A request the server would not understand.
        #expect(complaints(exchange("POST", "/session", send: #"{"digits":"123456"}"#, sendAs: "application/json", status: 201, answer: token))
            .contains("`code` is missing"))
        #expect(complaints(exchange("POST", "/session", send: code, sendAs: "text/plain", status: 201, answer: token))
            .contains("request: is `text/plain`"))
        #expect(complaints(exchange("PUT", "/blobs/abc", send: "fLaC", sendAs: "audio/mpeg", status: 201))
            .contains("request: is `audio/mpeg`"))
        // An answer of the wrong sort.
        #expect(complaints(exchange("POST", "/session", send: code, sendAs: "application/json", status: 201, answer: "welcome"))
            .contains("is not JSON"))
        #expect(complaints(exchange("POST", "/session", send: code, sendAs: "application/json", status: 201, answer: token, answerAs: "text/html"))
            .contains("answer: is `text/html`"))
        #expect(complaints(exchange("DELETE", "/session", status: 204, answer: "bye")).contains("where none is described"))
        // The timeline's parameters are optional and go in the address.
        #expect(complaints(exchange("GET", "/entries", query: ["before", "limit", "q"], status: 200, answer: #"{"entries":[]}"#)).isEmpty)
        #expect(complaints(exchange("GET", "/blobs/abc", status: 200, answer: "fLaC", answerAs: "audio/flac")).isEmpty)
    }
}
