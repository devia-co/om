import OmCore
import SwiftUI

/// The main window: the timeline on the left, the selected entry on the right.
struct ContentView: View {
    let environment: AppEnvironment

    var body: some View {
        NavigationSplitView {
            ContentUnavailableView(
                "No entries yet",
                systemImage: "waveform",
                description: Text("Voice notes you record will appear here.")
            )
            .accessibilityIdentifier("timeline.empty")
            .navigationSplitViewColumnWidth(min: 260, ideal: 320)
        } detail: {
            Text("Select an entry")
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("detail.placeholder")
        }
        .navigationTitle("om")
        // Shows which server this window talks to, so a test run is never
        // mistaken for the real log.
        .navigationSubtitle(environment.serverURL.host() ?? "")
        .frame(minWidth: 720, minHeight: 420)
    }
}
