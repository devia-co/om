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

    /// Set to `memory` to keep the session only while the app runs, instead
    /// of in the Keychain. End-to-end tests use it so that each starts signed
    /// out and none touches the person's Keychain.
    public static let sessionVariable = "OM_SESSION"

    /// Seconds between two looks at the server while a transcript is awaited.
    /// End-to-end tests shorten it.
    public static let refreshVariable = "OM_REFRESH_SECONDS"

    /// Where recordings come from. Set to `fixture` and the app "records" a
    /// prepared file instead of the microphone, which end-to-end tests cannot
    /// be given; set to `refused` and it behaves as if the microphone had
    /// been refused.
    public static let audioVariable = "OM_AUDIO"

    /// Where added pictures come from. Set to `fixture` and "Add Pictures"
    /// adds a prepared picture instead of opening the system's file panel,
    /// which end-to-end tests should not depend on.
    public static let picturesVariable = "OM_PICTURES"

    /// Whether this Mac reads the pictures that wait. Set to `none` and it
    /// leaves them waiting, for end-to-end tests in which what a picture
    /// shows arriving would move what is being clicked.
    public static let readerVariable = "OM_READER"

    public enum Audio: Equatable, Sendable {
        case microphone, fixture, refused
    }

    public let serverURL: URL
    public let audio: Audio
    public let addsPreparedPicture: Bool
    public let readsPictures: Bool
    public let keepsSessionInMemory: Bool
    public let refreshInterval: Duration

    public enum ConfigurationError: Error, Equatable {
        /// The override is not an `http` or `https` address with a host.
        case invalidServerURL(String)
    }

    /// - Parameter variables: environment variables, normally
    ///   `ProcessInfo.processInfo.environment`.
    /// - Throws: if an override is present but unusable. Falling back to the
    ///   real server in that case could send test data to it.
    public init(variables: [String: String]) throws(ConfigurationError) {
        keepsSessionInMemory = variables[Self.sessionVariable] == "memory"
        audio =
            switch variables[Self.audioVariable] {
            case "fixture": .fixture
            case "refused": .refused
            default: .microphone
            }
        addsPreparedPicture = variables[Self.picturesVariable] == "fixture"
        readsPictures = variables[Self.readerVariable] != "none"
        let seconds = variables[Self.refreshVariable].flatMap(Int.init) ?? 10
        refreshInterval = .seconds(max(1, seconds))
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
