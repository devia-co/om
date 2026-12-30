import OmCore
import SwiftUI

/// The main window: sign-in first, then the timeline on the left and the
/// selected entry on the right.
struct ContentView: View {
    let environment: AppEnvironment
    @Bindable var model: AppModel

    var body: some View {
        Group {
            switch model.phase {
            case .starting:
                ProgressView()
            case .signedOut:
                SignInView(model: model)
            case .signedIn:
                TimelineView(
                    model: model, refreshInterval: environment.refreshInterval,
                    addsPreparedPicture: environment.addsPreparedPicture)
            }
        }
        .navigationTitle("om")
        // Shows which server this window talks to, so a test run is never
        // mistaken for the real log.
        .navigationSubtitle(environment.serverURL.host() ?? "")
        .frame(minWidth: 720, minHeight: 420)
        .task { await model.start() }
    }
}

extension AppModel.Problem {
    /// What the person reads when something did not work.
    var message: LocalizedStringKey {
        switch self {
        case .wrongCode:
            "That code is not right. Wait for the next one and try again."
        case .locked(let minutes):
            "Too many wrong codes. Sign-in is closed for about \(minutes) minutes."
        case .unreachable:
            "The server cannot be reached. Check the connection and try again."
        case .unexpected:
            "Something went wrong on the server. Try again in a moment."
        case .microphoneRefused:
            "om is not allowed to use the microphone. Allow it in System Settings, under Privacy & Security."
        case .recordingFailed:
            "The recording could not be saved."
        case .playbackFailed:
            "This recording could not be played."
        case .tooLarge(let megabytes):
            "It is \(megabytes) MB and the server accepts up to 64 MB, so trying again will not help."
        case .notARecording:
            "The server could not read the file as a recording, so trying again will not help."
        case .refused(let status):
            "The server did not accept it (code \(status))."
        case .notAPicture:
            "Some files were left out: om takes JPEG, PNG, HEIC and WebP pictures."
        case .pictureFailed:
            "A picture could not be read or kept."
        case .notFetched:
            "The recording could not be fetched. Try again."
        case .couldNotKeep:
            "It could not be kept on this Mac, so it was not added."
        case .missing:
            "Its file is no longer on this Mac, so it cannot be sent."
        }
    }
}
