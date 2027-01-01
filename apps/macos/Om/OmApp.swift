import OmCore
import SwiftUI

@main
struct OmApp: App {
    /// Read once at launch. `nil` means the configuration was unusable.
    private let environment: AppEnvironment?
    @State private var model: AppModel?
    /// Kept for as long as the app runs.
    private let shortcut: GlobalShortcut?
    static let windowID = "main"

    init() {
        let environment = try? AppEnvironment(variables: ProcessInfo.processInfo.environment)
        self.environment = environment
        let model: AppModel? =
            environment.map { environment in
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
                let reader: (any PictureReader)? =
                    if !environment.readsPictures { nil } else if isReal { ClaudeReader() } else { StandInReader() }
                return AppModel(
                    server: environment.serverURL,
                    folder: waiting,
                    sessions: environment.keepsSessionInMemory ? MemorySessions() : KeychainSessions(),
                    microphone: microphone,
                    player: isReal ? SpeakerPlayer() : SilentPlayer(),
                    now: Date.init,
                    dateTaken: dateTaken(of:),
                    reader: reader,
                    drawer: CanvasDrawer(),
                    preferences: isReal ? DefaultsPreferences() : MemoryPreferences(),
                    // Tests depend on nothing outside them, YouTube included.
                    standInVideos: !isReal
                )
            }
        _model = State(initialValue: model)
        shortcut = model.map { model in
            GlobalShortcut { Task { await model.toggleRecording() } }
        }
    }

    var body: some Scene {
        WindowGroup(id: Self.windowID) {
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
        // What is copied to this Mac's disk, and where.
        Settings {
            if let model {
                TabView {
                    CopySettings(model: model)
                    UsageSettings(model: model)
                }
            }
        }
        // Recording without opening the window.
        MenuBarExtra {
            if let model {
                MenuBarMenu(model: model)
            }
        } label: {
            MenuBarIcon(model: model)
        }
    }
}
