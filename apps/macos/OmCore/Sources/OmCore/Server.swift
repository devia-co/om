import Foundation

/// Sends one HTTP request. `URLSession` in the app; a fake in tests.
public protocol Transport: Sendable {
    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse)
}

/// Why the server did not do what was asked.
public enum ServerError: Error, Equatable, Sendable {
    /// The session is missing, ended or expired.
    case notSignedIn
    /// The six digits were not the right ones.
    case wrongCode
    /// Too many wrong codes: sign-in is closed for a while.
    case locked(retryAfterSeconds: Int)
    /// No answer at all: no network, or the server is down.
    case unreachable
    /// An answer this app does not understand.
    case unexpected(status: Int)
    /// The recording is larger than the server accepts.
    case tooLarge
    /// The server could not read the file as a recording.
    case notARecording
}

/// The om server's API, as much of it as the app uses.
public struct Server: Sendable {
    private let baseURL: URL
    private let transport: any Transport

    public init(baseURL: URL, transport: any Transport) {
        self.baseURL = baseURL
        self.transport = transport
    }

    /// Exchanges the authenticator's six digits for a session token.
    public func signIn(code: String) async throws(ServerError) -> String {
        struct Request: Encodable { let code: String }
        struct Session: Decodable { let token: String }
        struct Locked: Decodable { let retry_after_seconds: Int }

        var request = URLRequest(url: baseURL.appending(path: "session"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try? JSONEncoder().encode(Request(code: code))

        let (body, status) = try await send(request)
        switch status {
        case 201:
            return try decode(Session.self, from: body, status: status).token
        case 401:
            throw .wrongCode
        case 429:
            throw .locked(
                retryAfterSeconds: try decode(Locked.self, from: body, status: status).retry_after_seconds)
        default:
            throw .unexpected(status: status)
        }
    }

    /// Ends the session on the server.
    public func signOut(token: String) async throws(ServerError) {
        var request = URLRequest(url: baseURL.appending(path: "session"))
        request.httpMethod = "DELETE"
        let (_, status) = try await send(request, token: token)
        guard status == 204 else { throw Self.refusal(status) }
    }

    /// One page of the timeline, newest first.
    /// - Parameters:
    ///   - before: `next` from the previous page, for older entries.
    ///   - search: words to look for; empty for the whole timeline.
    public func entries(token: String, before: String? = nil, search: String = "") async throws(ServerError) -> Page {
        var url = baseURL.appending(path: "entries")
        if let before {
            url.append(queryItems: [URLQueryItem(name: "before", value: before)])
        }
        if !search.isEmpty {
            url.append(queryItems: [URLQueryItem(name: "q", value: search)])
        }
        let (body, status) = try await send(URLRequest(url: url), token: token)
        guard status == 200 else { throw Self.refusal(status) }
        return try decode(Page.self, from: body, status: status)
    }

    /// Stores a recording under the SHA-256 of its contents. Storing the same
    /// file twice is harmless.
    /// The largest recording the server accepts, in bytes: 64 MiB.
    public static let largestRecording = 64 * 1024 * 1024

    public func store(
        _ audio: Data, hash: String, mime: String = "audio/flac", token: String
    ) async throws(ServerError) {
        var request = URLRequest(url: baseURL.appending(path: "blobs").appending(path: hash))
        request.httpMethod = "PUT"
        request.setValue(mime, forHTTPHeaderField: "Content-Type")
        request.httpBody = audio
        // Not sent at all when it cannot be accepted: a server may hang up
        // on a file this large before saying why.
        guard audio.count <= Self.largestRecording else { throw .tooLarge }
        let (body, status) = try await send(request, token: token)
        guard status == 200 || status == 201 else {
            struct Refusal: Decodable { let error: String }
            if status == 413 { throw .tooLarge }
            if status == 422, (try? JSONDecoder().decode(Refusal.self, from: body))?.error == "not_flac" {
                throw .notARecording
            }
            throw Self.refusal(status)
        }
    }

    /// Creates the entry for a stored recording or picture. The id is chosen by
    /// the app, so asking twice gives the same entry, not two.
    ///
    /// `body` is typed text; `parentID` names the earlier entry this one is
    /// about. What is `nil` is left out of the request.
    public func createEntry(
        id: UUID, kind: String = "voice", occurredAt: Date, blobHash: String?, body: String? = nil,
        parentID: UUID? = nil, token: String
    ) async throws(ServerError) -> Entry {
        struct NewEntry: Encodable {
            let id: String
            let kind: String
            let occurred_at: String
            let blob_hash: String?
            let body: String?
            let parent_id: String?
        }
        let new = NewEntry(
            id: id.uuidString.lowercased(), kind: kind,
            occurred_at: occurredAt.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true)),
            blob_hash: blobHash, body: body, parent_id: parentID?.uuidString.lowercased())

        var request = URLRequest(url: baseURL.appending(path: "entries"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        // The same entry is always written the same way, so that a second
        // attempt is the very same request.
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        request.httpBody = try? encoder.encode(new)
        let (body, status) = try await send(request, token: token)
        guard status == 200 || status == 201 else { throw Self.refusal(status) }
        return try decode(Entry.self, from: body, status: status)
    }

    /// The recording itself, to listen to.
    public func blob(hash: String, token: String) async throws(ServerError) -> Data {
        let request = URLRequest(url: baseURL.appending(path: "blobs").appending(path: hash))
        let (body, status) = try await send(request, token: token)
        guard status == 200 else { throw Self.refusal(status) }
        return body
    }

    private func send(_ request: URLRequest, token: String? = nil) async throws(ServerError) -> (Data, Int) {
        var request = request
        if let token {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        do {
            let (body, response) = try await transport.send(request)
            return (body, response.statusCode)
        } catch {
            throw .unreachable
        }
    }

    private func decode<T: Decodable>(_ type: T.Type, from body: Data, status: Int) throws(ServerError) -> T {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom(Self.date)
        do {
            return try decoder.decode(type, from: body)
        } catch {
            throw .unexpected(status: status)
        }
    }

    private static func refusal(_ status: Int) -> ServerError {
        status == 401 ? .notSignedIn : .unexpected(status: status)
    }

    /// The server writes times as RFC 3339, with or without fractions of a
    /// second. This reads both, which the tests check.
    private static func date(from decoder: any Decoder) throws -> Date {
        let container = try decoder.singleValueContainer()
        let text = try container.decode(String.self)
        if let date = try? Date(text, strategy: .iso8601) {
            return date
        }
        throw DecodingError.dataCorruptedError(in: container, debugDescription: "not a time: \(text)")
    }
}
