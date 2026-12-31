import Foundation

/// Where the few choices the person makes on this Mac are kept between
/// launches.
public protocol Preferences: Sendable {
    func text(for key: String) -> String?
    /// Keeps `text` under `key`, or forgets what was kept there.
    func keep(_ text: String?, for key: String)
}
