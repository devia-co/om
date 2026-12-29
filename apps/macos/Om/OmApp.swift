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
                let recorder: any Recorder =
                    switch environment.audio {
                    case .microphone: MicrophoneRecorder()
                    case .fixture: FixtureRecorder()
                    case .refused: RefusedRecorder()
                    }
                let unsent =
                    isReal
                    ? URL.applicationSupportDirectory.appending(path: "Unsent")
                    : FileManager.default.temporaryDirectory.appending(path: "unsent-\(UUID().uuidString)")
                return AppModel(
                    server: Server(baseURL: environment.serverURL, transport: URLSession(configuration: .ephemeral)),
                    sessions: environment.keepsSessionInMemory ? MemorySessions() : KeychainSessions(),
                    recorder: recorder,
                    player: isReal ? SpeakerPlayer() : SilentPlayer(),
                    outbox: Outbox(directory: unsent),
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
