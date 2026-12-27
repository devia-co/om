import OmCore
import SwiftUI

@main
struct OmApp: App {
    /// Read once at launch. `nil` means the configuration was unusable.
    private let environment = try? AppEnvironment(variables: ProcessInfo.processInfo.environment)

    var body: some Scene {
        WindowGroup {
            if let environment {
                ContentView(environment: environment)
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
