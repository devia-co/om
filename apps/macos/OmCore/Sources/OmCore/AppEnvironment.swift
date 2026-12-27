import Foundation

/// Where the app is running: which server it talks to.
///
/// Built from the process's environment variables so that end-to-end tests can
/// point the app at a test server without touching the real one.
public struct AppEnvironment: Equatable, Sendable {
    /// The real server.
    public static let productionServerURL = URL(string: "https://om.devia.co")!

    /// Name of the environment variable that overrides the server address.
    public static let serverURLVariable = "OM_SERVER_URL"

    public let serverURL: URL

    public enum ConfigurationError: Error, Equatable {
        /// The override is not an `http` or `https` address with a host.
        case invalidServerURL(String)
    }

    /// - Parameter variables: environment variables, normally
    ///   `ProcessInfo.processInfo.environment`.
    /// - Throws: if an override is present but unusable. Falling back to the
    ///   real server in that case could send test data to it.
    public init(variables: [String: String]) throws(ConfigurationError) {
        guard let override = variables[Self.serverURLVariable] else {
            serverURL = Self.productionServerURL
            return
        }
        guard
            let url = URL(string: override),
            let scheme = url.scheme, ["http", "https"].contains(scheme),
            let host = url.host(), !host.isEmpty
        else {
            throw .invalidServerURL(override)
        }
        serverURL = url
    }
}
