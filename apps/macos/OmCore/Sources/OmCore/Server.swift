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
    /// - Parameter before: `next` from the previous page, for older entries.
    public func entries(token: String, before: String? = nil) async throws(ServerError) -> Page {
        var url = baseURL.appending(path: "entries")
        if let before {
            url.append(queryItems: [URLQueryItem(name: "before", value: before)])
        }
        let (body, status) = try await send(URLRequest(url: url), token: token)
        guard status == 200 else { throw Self.refusal(status) }
        return try decode(Page.self, from: body, status: status)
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
