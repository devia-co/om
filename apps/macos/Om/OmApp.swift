import OmCore
import SwiftUI

@main
struct OmApp: App {
    /// Read once at launch. `nil` means the configuration was unusable.
    private let environment: AppEnvironment?
    @State private var model: AppModel?

    init() {
        let environment = try? AppEnvironment(variables: ProcessInfo.processInfo.environment)
        self.environment = environment
        _model = State(
            initialValue: environment.map { environment in
                AppModel(
                    server: Server(baseURL: environment.serverURL, transport: URLSession(configuration: .ephemeral)),
                    sessions: environment.keepsSessionInMemory ? MemorySessions() : KeychainSessions()
                )
            })
    }

    var body: some Scene {
        WindowGroup {
            if let environment, let model {
                ContentView(environment: environment, model: model)
            } else {
                ContentUnavailableView(
                    "Invalid configuration",
                    systemImage: "exclamationmark.triangle",
                    description: Text("The server address given to the app is not valid.")
                )
                .accessibilityIdentifier("configuration.invalid")
            }
        }
    }
}
