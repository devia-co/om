import Foundation
import OmCore
import Security
import Synchronization

// The app's end of what OmCore leaves open: the place the session is kept.
// The network is the shared core's. This holds no decisions, so it is
// exercised by the end-to-end tests and by use, not by unit tests.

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

/// Keeps the person's choices in the app's defaults.
struct DefaultsPreferences: Preferences {
    func text(for key: String) -> String? { UserDefaults.standard.string(forKey: key) }
    func keep(_ text: String?, for key: String) { UserDefaults.standard.set(text, forKey: key) }
}

/// Keeps choices only while the app runs. For end-to-end tests, which must
/// not write to the person's folders.
final class MemoryPreferences: Preferences {
    private let kept = Mutex([String: String]())

    func text(for key: String) -> String? { kept.withLock { $0[key] } }
    func keep(_ text: String?, for key: String) { kept.withLock { $0[key] = text } }
}
