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
                // Outside the real thing (tests), nothing touches the
                // microphone, the speakers or the recordings kept on disk.
                let isReal = environment.audio == .microphone
                let microphone: any Microphone =
                    switch environment.audio {
                    case .microphone: EngineMicrophone()
                    case .fixture: FixtureMicrophone()
                    case .refused: RefusedMicrophone()
                    }
                // A folder of its own: the one named "Unsent" holds what
                // earlier versions kept, in a shape of their own (ADR 0048).
                let waiting =
                    isReal
                    ? URL.applicationSupportDirectory.appending(path: "Waiting")
                    : FileManager.default.temporaryDirectory.appending(path: "waiting-\(UUID().uuidString)")
                return AppModel(
                    server: environment.serverURL,
                    folder: waiting,
                    sessions: environment.keepsSessionInMemory ? MemorySessions() : KeychainSessions(),
                    microphone: microphone,
                    player: isReal ? SpeakerPlayer() : SilentPlayer(),
                    now: Date.init,
                    dateTaken: dateTaken(of:)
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
