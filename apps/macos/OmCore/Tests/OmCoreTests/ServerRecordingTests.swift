import Foundation
import Testing

@testable import OmCore

/// The requests that carry a recording to the server and back.
@Suite struct ServerRecordingTests {
    private let hash = String(repeating: "ab", count: 32)

    @Test(arguments: [200, 201])
    func storingSendsTheFileUnderItsHash(status: Int) async throws {
        let transport = FakeTransport(.reply(status: status, body: ""))
        let server = Server(baseURL: serverURL, transport: transport)

        try await server.store(Data("fLaC…".utf8), hash: hash, token: "t0ken")

        let request = try #require(transport.requests.first)
        #expect(request.httpMethod == "PUT")
        #expect(request.url?.absoluteString == "http://server.test/blobs/\(hash)")
        #expect(request.value(forHTTPHeaderField: "Content-Type") == "audio/flac")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
        #expect(request.httpBody == Data("fLaC…".utf8))
    }

    @Test(arguments: [
        (401, "", ServerError.notSignedIn),
        (413, "", .tooLarge),
        (422, #"{"error":"not_flac"}"#, .notARecording),
        // Other refusals keep their status.
        (422, #"{"error":"hash_mismatch"}"#, .unexpected(status: 422)),
        (422, "", .unexpected(status: 422)),
        (415, #"{"error":"unsupported_type"}"#, .unexpected(status: 415)),
        (503, "", .unexpected(status: 503)),
    ])
    func storingReportsWhyItFailed(status: Int, body: String, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: body)))

        await #expect(throws: expected) { try await server.store(Data(), hash: hash, token: "t0ken") }
    }

    @Test func aFileOfExactlyTheLimitIsSentAndOneByteMoreIsNot() async throws {
        let transport = FakeTransport(.reply(status: 201, body: ""))
        let server = Server(baseURL: serverURL, transport: transport)

        try await server.store(Data(count: Server.largestRecording), hash: hash, token: "t0ken")
        await #expect(throws: ServerError.tooLarge) {
            try await server.store(Data(count: Server.largestRecording + 1), hash: hash, token: "t0ken")
        }

        // 64 MiB, the server's own limit.
        #expect(Server.largestRecording == 67_108_864)
        #expect(transport.requests.count == 1)
    }

    @Test(arguments: [200, 201])
    func creatingAnEntrySendsWhatTheServerAsksFor(status: Int) async throws {
        let transport = FakeTransport(.reply(status: status, body: entryJSON(7, transcription: "waiting", text: nil)))
        let server = Server(baseURL: serverURL, transport: transport)

        let entry = try await server.createEntry(
            id: entryID(7), occurredAt: Date(timeIntervalSince1970: 1_798_538_400.25), blobHash: hash, token: "t0ken")

        #expect(entry.id == entryID(7))
        #expect(entry.isBeingTranscribed)
        let request = try #require(transport.requests.first)
        #expect(request.httpMethod == "POST")
        #expect(request.url?.absoluteString == "http://server.test/entries")
        #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
        let sent = try JSONDecoder().decode([String: String].self, from: try #require(request.httpBody))
        #expect(
            sent == [
                "id": "019b0000-0000-7000-8000-000000000007",
                "kind": "voice",
                "occurred_at": "2026-12-29T10:00:00.250Z",
                "blob_hash": hash,
            ])
    }

    @Test(arguments: [
        (401, "", ServerError.notSignedIn),
        (409, #"{"error":"id_taken"}"#, .unexpected(status: 409)),
        (422, #"{"error":"unknown_blob"}"#, .unexpected(status: 422)),
        (201, "not an entry", .unexpected(status: 201)),
    ])
    func creatingAnEntryReportsWhyItFailed(status: Int, body: String, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: body)))

        await #expect(throws: expected) {
            try await server.createEntry(id: entryID(7), occurredAt: Date(), blobHash: hash, token: "t0ken")
        }
    }

    @Test func fetchingARecordingReturnsItsBytes() async throws {
        let transport = FakeTransport(.reply(status: 200, body: "fLaC…"))
        let server = Server(baseURL: serverURL, transport: transport)

        let audio = try await server.blob(hash: hash, token: "t0ken")

        #expect(audio == Data("fLaC…".utf8))
        let request = try #require(transport.requests.first)
        #expect(request.httpMethod == "GET")
        #expect(request.url?.absoluteString == "http://server.test/blobs/\(hash)")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
    }

    @Test(arguments: [(401, ServerError.notSignedIn), (404, .unexpected(status: 404))])
    func fetchingARecordingReportsWhyItFailed(status: Int, expected: ServerError) async {
        let server = Server(baseURL: serverURL, transport: FakeTransport(.reply(status: status, body: "")))

        await #expect(throws: expected) { try await server.blob(hash: hash, token: "t0ken") }
    }

    @Test func noAnswerMeansUnreachable() async {
        let server = Server(baseURL: serverURL, transport: FakeTransport())

        await #expect(throws: ServerError.unreachable) { try await server.store(Data(), hash: hash, token: "t") }
        await #expect(throws: ServerError.unreachable) {
            try await server.createEntry(id: entryID(1), occurredAt: Date(), blobHash: hash, token: "t")
        }
        await #expect(throws: ServerError.unreachable) { try await server.blob(hash: hash, token: "t") }
    }
}
