import Foundation
import OmRust
import OmStandIn
import Testing

@testable import OmCore

/// The app is tested end to end against a stand-in server, because the real
/// one cannot run where those tests run (ADR 0028). These tests are what
/// keeps the stand-in honest: everything the shared core's client and the
/// stand-in say to each other must have the shape the real server's own
/// description gives (ADR 0032).
@Suite struct StandInServerTests {
    private let audio = Data("fLaC, as far as the stand-in cares".utf8)

    private func described(_ exchange: StubServer.Exchange) -> APIDescription.Exchange {
        APIDescription.Exchange(
            method: exchange.method, path: exchange.path, query: exchange.query, requestType: exchange.requestType,
            requestBody: exchange.requestBody, status: exchange.status, answerType: exchange.answerType,
            answerBody: exchange.answerBody)
    }

    @Test func theClientAndTheStandInSpeakAsTheAPIIsDescribed() async throws {
        let description = try APIDescription()
        let stub = try StubServer()
        let server = Client(base: stub.url.absoluteString)
        let id = { (number: Int) in entryID(number) }

        // Signing in: refused, locked, accepted.
        await #expect(throws: OmRust.Error.WrongCode) { try await server.signIn(code: "111111") }
        await #expect(throws: OmRust.Error.Locked(retryAfterSeconds: 3600)) {
            try await server.signIn(code: StubServer.lockedCode)
        }
        let token = try await server.signIn(code: StubServer.rightCode)

        // An empty timeline, and no timeline without a session.
        #expect(try await server.entries(token: token, before: nil, search: nil) == Page(entries: [], next: nil))
        await #expect(throws: OmRust.Error.NotSignedIn) {
            try await server.entries(token: "not a session", before: nil, search: nil)
        }

        // A recording and its entry, each sent twice.
        let hash = try await server.store(file: audio, mime: "audio/flac", token: token)
        #expect(try await server.store(file: audio, mime: "audio/flac", token: token) == hash)
        let moment: Int64 = 1_798_538_400_250
        let voice = NewEntry(id: id(7), kind: "voice", occurredAt: moment, blobHash: hash, body: nil, parentId: nil)
        let created = try await server.createEntry(entry: voice, token: token)
        #expect(try await server.createEntry(entry: voice, token: token) == created)
        #expect(created.transcription == "waiting")
        #expect(created.occurredAt == moment)
        // A recording larger than the server accepts.
        stub.largestUpload = 8
        await #expect(throws: OmRust.Error.TooLarge) {
            try await server.store(file: audio, mime: "audio/flac", token: token)
        }
        stub.largestUpload = nil
        // An entry for a file that was never stored.
        await #expect(throws: OmRust.Error.self) {
            try await server.createEntry(
                entry: NewEntry(
                    id: id(8), kind: "voice", occurredAt: moment, blobHash: String(repeating: "0", count: 64),
                    body: nil, parentId: nil),
                token: token)
        }

        // The entry in the timeline.
        #expect(try await server.entries(token: token, before: nil, search: nil).entries == [created])

        // A picture and its entry; then a file that is not the picture it
        // says it is, and a picture entry made of the recording.
        let pictureHash = try await server.store(file: pngPicture, mime: "image/png", token: token)
        let picture = try await server.createEntry(
            entry: NewEntry(
                id: id(9), kind: "image", occurredAt: moment, blobHash: pictureHash, body: nil, parentId: nil),
            token: token)
        #expect(picture.kind == "image")
        #expect(picture.reading == "waiting" && picture.description == nil)
        #expect(picture.blob?.mime == "image/png")
        #expect(try await server.blob(hash: pictureHash, token: token) == pngPicture)
        await #expect(throws: OmRust.Error.self) {
            try await server.store(file: pngPicture, mime: "image/jpeg", token: token)
        }
        await #expect(throws: OmRust.Error.self) {
            try await server.createEntry(
                entry: NewEntry(id: id(10), kind: "image", occurredAt: moment, blobHash: hash, body: nil, parentId: nil),
                token: token)
        }

        // A typed note about the picture, with quotes and a new line in it;
        // then one about nothing that exists, and one with nothing typed.
        let words = "The \"error\" shows\nafter login."
        let note = try await server.createEntry(
            entry: NewEntry(id: id(11), kind: "text", occurredAt: moment, blobHash: nil, body: words, parentId: id(9)),
            token: token)
        #expect(note.body == words)
        #expect(note.parentId == id(9))
        #expect(note.blob == nil)
        await #expect(throws: OmRust.Error.self) {
            try await server.createEntry(
                entry: NewEntry(id: id(12), kind: "text", occurredAt: moment, blobHash: nil, body: "x", parentId: id(99)),
                token: token)
        }
        await #expect(throws: OmRust.Error.self) {
            try await server.createEntry(
                entry: NewEntry(id: id(12), kind: "text", occurredAt: moment, blobHash: nil, body: "  ", parentId: nil),
                token: token)
        }
        #expect(try await server.entries(token: token, before: nil, search: nil).entries == [note, picture, created])
        stub.finishTranscriptions(with: "This is a test recording.")
        let transcribed = try await server.entries(token: token, before: nil, search: nil).entries
        #expect(transcribed.map(\.transcript?.text) == [nil, nil, "This is a test recording."])

        // The picture is read: what it shows, with its diagram.
        stub.finishReadings()
        let read = try await server.entries(token: token, before: nil, search: nil).entries
        #expect(read.map(\.reading) == [nil, "done", nil])
        let shown = try #require(read[1].description)
        #expect(shown.text == StubServer.seen && shown.doubts == [StubServer.doubt])
        #expect(shown.diagram?.shapes.map(\.id) == ["kitchen", "kettle", "teapot"])
        #expect(shown.diagram?.shapes[1].fill == 0xFFF3C4)
        #expect(shown.diagram?.links.first?.text == "fills")
        #expect(shown.diagram?.texts.first?.colour == 0xCC0000)
        #expect(transcribed.last?.transcript?.language == "en")

        // Prepared entries, in pages, and a search.
        stub.show(pages: [
            [StubServer.entry(3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "waiting")],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done", text: "Remember to buy coffee.")
            ],
        ])
        let first = try await server.entries(token: token, before: nil, search: nil)
        #expect(first.entries.count == 4)
        let second = try await server.entries(token: token, before: try #require(first.next), search: nil)
        #expect(second.entries.map(\.id) == [id(1)])
        #expect(second.next == nil)
        #expect(try await server.entries(token: token, before: nil, search: "coffee").entries.map(\.id) == [id(1)])

        // Listening: the recording, and one that does not exist.
        #expect(try await server.blob(hash: hash, token: token) == audio)
        await #expect(throws: OmRust.Error.self) {
            try await server.blob(hash: String(repeating: "0", count: 64), token: token)
        }

        // Signing out, and trying to without a session.
        try await server.signOut(token: token)
        await #expect(throws: OmRust.Error.NotSignedIn) { try await server.signOut(token: "not a session") }

        // Every one of those exchanges is as the API is described.
        let exchanges = stub.exchanges.map(described)
        let problems = exchanges.flatMap { description.problems(in: $0) }
        #expect(problems.isEmpty, "\(problems.joined(separator: "\n"))")
        // And together they used every route the client has.
        #expect(
            Set(exchanges.compactMap { description.route(of: $0) }) == [
                "POST /session", "DELETE /session", "GET /entries", "POST /entries",
                "PUT /blobs/{hash}", "GET /blobs/{hash}",
            ])
        #expect(exchanges.count == 30)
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
