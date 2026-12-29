import Foundation
import Testing

@testable import OmCore

@Suite struct ServerTests {
    @Test func signingInSendsTheCodeAndReturnsTheToken() async throws {
        let transport = FakeTransport(.reply(status: 201, body: #"{"token":"t0ken"}"#))
        let server = Server(baseURL: serverURL, transport: transport)

        let token = try await server.signIn(code: "123456")

        #expect(token == "t0ken")
        let request = try #require(transport.requests.first)
        #expect(request.httpMethod == "POST")
        #expect(request.url?.absoluteString == "http://server.test/session")
        #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
        #expect(request.value(forHTTPHeaderField: "Authorization") == nil)
        #expect(String(decoding: try #require(request.httpBody), as: UTF8.self) == #"{"code":"123456"}"#)
    }

    @Test(arguments: [
        (401, #"{"error":"wrong_code"}"#, ServerError.wrongCode),
        (429, #"{"error":"locked","retry_after_seconds":3600}"#, .locked(retryAfterSeconds: 3600)),
        (429, "not what was promised", .unexpected(status: 429)),
        (201, "no token here", .unexpected(status: 201)),
        (500, "", .unexpected(status: 500)),
    ])
    func signingInReportsWhyItFailed(status: Int, body: String, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: body)))

        await #expect(throws: expected) { try await server.signIn(code: "123456") }
    }

    @Test func noAnswerMeansUnreachable() async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.noAnswer))

        await #expect(throws: ServerError.unreachable) { try await server.signIn(code: "123456") }
    }

    @Test func signingOutEndsTheSessionItWasGiven() async throws {
        let transport = FakeTransport(.reply(status: 204, body: ""))
        let server = Server(baseURL: serverURL, transport: transport)

        try await server.signOut(token: "t0ken")

        let request = try #require(transport.requests.first)
        #expect(request.httpMethod == "DELETE")
        #expect(request.url?.absoluteString == "http://server.test/session")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
    }

    @Test(arguments: [(401, ServerError.notSignedIn), (500, .unexpected(status: 500))])
    func signingOutReportsWhyItFailed(status: Int, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: "")))

        await #expect(throws: expected) { try await server.signOut(token: "t0ken") }
    }

    @Test func readsAPageOfTheTimeline() async throws {
        let body = pageJSON(
            [entryJSON(2, transcription: "waiting", text: nil), entryJSON(1, transcription: "done", text: "Hello")],
            next: "cursor")
        let transport = FakeTransport(.reply(status: 200, body: body))
        let server = Server(baseURL: serverURL, transport: transport)

        let page = try await server.entries(token: "t0ken")

        #expect(page.next == "cursor")
        #expect(page.entries.map(\.id) == [entryID(2), entryID(1)])
        let newest = page.entries[0]
        #expect(newest.kind == "voice")
        #expect(newest.occurredAt == Date(timeIntervalSince1970: 1_798_452_000))
        #expect(newest.blob == Blob(hash: "abc", durationMilliseconds: 4030))
        #expect(newest.transcript == nil)
        #expect(newest.transcription == .waiting)
        #expect(newest.isBeingTranscribed)
        let older = page.entries[1]
        #expect(older.transcript == Transcript(text: "Hello", model: "whisper.cpp test", language: "en"))
        // To the microsecond the server wrote: 2026-12-28T10:00:01.123456Z.
        #expect(abs(older.recordedAt.timeIntervalSince1970 - 1_798_452_001.123456) < 0.001)
        #expect(older.transcription == .done)
        #expect(!older.isBeingTranscribed)

        let request = try #require(transport.requests.first)
        #expect(request.url?.absoluteString == "http://server.test/entries")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
    }

    @Test func asksForOlderEntriesWithTheCursor() async throws {
        let transport = FakeTransport(.reply(status: 200, body: pageJSON([])))
        let server = Server(baseURL: serverURL, transport: transport)

        let page = try await server.entries(token: "t0ken", before: "a b")

        #expect(page == Page(entries: [], next: nil))
        #expect(transport.requests.first?.url?.absoluteString == "http://server.test/entries?before=a%20b")
    }

    @Test(arguments: [
        ("running", Transcription.running), ("failed", .failed), ("brand new", .other("brand new")),
    ])
    func readsEveryTranscriptionState(name: String, expected: Transcription) async throws {
        let body = pageJSON([entryJSON(1, transcription: name, text: nil)])
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: 200, body: body)))

        let entry = try #require(try await server.entries(token: "t").entries.first)

        #expect(entry.transcription == expected)
        #expect(entry.isBeingTranscribed == (expected == .running))
    }

    @Test(arguments: ["10:00:00.5Z", "10:00:00.500000Z", "11:00:00.5+01:00"])
    func readsTimesWithFractionsOfASecond(time: String) async throws {
        let body = pageJSON([entryJSON(1)]).replacing("10:00:00Z", with: time)
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: 200, body: body)))

        let entry = try #require(try await server.entries(token: "t").entries.first)

        #expect(entry.occurredAt == Date(timeIntervalSince1970: 1_798_452_000.5))
    }

    @Test(arguments: [
        (401, "", ServerError.notSignedIn),
        (503, "", .unexpected(status: 503)),
        (200, "not a page", .unexpected(status: 200)),
        (200, #"{"entries":[{"id":"019b0000-0000-7000-8000-000000000001","kind":"voice","occurred_at":"yesterday"}]}"#, .unexpected(status: 200)),
        (200, #"{"entries":[{"id":"019b0000-0000-7000-8000-000000000001","kind":"voice","occurred_at":"2026-12-28"}]}"#, .unexpected(status: 200)),
    ])
    func readingTheTimelineReportsWhyItFailed(status: Int, body: String, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: body)))

        await #expect(throws: expected) { try await server.entries(token: "t0ken") }
    }
}
