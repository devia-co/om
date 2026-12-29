import Foundation
import OmCore
import Security
import Synchronization

// The app's ends of what OmCore leaves open: the network and the place the
// session is kept. They hold no decisions, so they are exercised by the
// end-to-end tests and by use, not by unit tests.

extension URLSession: @retroactive Transport {
    public func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let (body, response) = try await data(for: request)
        guard let response = response as? HTTPURLResponse else {
            throw URLError(.badServerResponse)
        }
        return (body, response)
    }
}

/// Keeps the session token in the person's Keychain, so that the app stays
/// signed in between launches.
struct KeychainSessions: SessionStore {
    private var item: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: "co.devia.om",
            kSecAttrAccount: "session",
        ]
    }

    func load() -> String? {
        var query = item
        query[kSecReturnData] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    func save(_ token: String) {
        clear()
        var new = item
        new[kSecValueData] = Data(token.utf8)
        SecItemAdd(new as CFDictionary, nil)
    }

    func clear() {
        SecItemDelete(item as CFDictionary)
    }
}

/// Keeps the session only while the app runs. For end-to-end tests.
final class MemorySessions: SessionStore {
    private let kept = Mutex<String?>(nil)

    func load() -> String? { kept.withLock { $0 } }
    func save(_ token: String) { kept.withLock { $0 = token } }
    func clear() { kept.withLock { $0 = nil } }
}
