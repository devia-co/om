import OmCore
import SwiftUI

/// The timeline on the left, the selected entry on the right.
struct TimelineView: View {
    @Bindable var model: AppModel
    let refreshInterval: Duration

    var body: some View {
        NavigationSplitView {
            timeline
                .navigationSplitViewColumnWidth(min: 260, ideal: 320)
        } detail: {
            if let entry = model.selectedEntry {
                EntryDetailView(entry: entry)
            } else {
                Text("Select an entry")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.placeholder")
            }
        }
        .toolbar {
            ToolbarItem {
                Button("Refresh", systemImage: "arrow.clockwise") {
                    Task { await model.refresh() }
                }
                .accessibilityIdentifier("toolbar.refresh")
            }
            ToolbarItem {
                Button("Sign Out", systemImage: "rectangle.portrait.and.arrow.right") {
                    Task { await model.signOut() }
                }
                .accessibilityIdentifier("toolbar.signout")
            }
        }
        // While a transcript is on its way, look again every few seconds.
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: refreshInterval)
                if model.isWaitingForTranscripts {
                    await model.refresh()
                }
            }
        }
    }

    @ViewBuilder private var timeline: some View {
        VStack(spacing: 0) {
            if let problem = model.timelineProblem {
                Text(problem.message)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .padding(8)
                    .accessibilityIdentifier("timeline.problem")
            }
            if model.entries.isEmpty {
                ContentUnavailableView(
                    "No entries yet",
                    systemImage: "waveform",
                    description: Text("Voice notes you record will appear here.")
                )
                .accessibilityIdentifier("timeline.empty")
            } else {
                List(selection: $model.selection) {
                    ForEach(model.entries) { entry in
                        EntryRow(entry: entry)
                            .tag(entry.id)
                    }
                    if model.canLoadMore {
                        Button("Load older entries") {
                            Task { await model.loadMore() }
                        }
                        .disabled(model.isBusy)
                        .accessibilityIdentifier("timeline.more")
                    }
                }
                .accessibilityIdentifier("timeline.list")
            }
        }
    }
}

/// One line of the timeline: when, how long, and how the text begins.
private struct EntryRow: View {
    let entry: Entry

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(entry.occurredAt, format: .dateTime.day().month().year().hour().minute())
                    .font(.headline)
                Spacer()
                if let length = entry.lengthText {
                    Text(length)
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            if let transcript = entry.transcript {
                Text(transcript.text)
                    .lineLimit(2)
                    .foregroundStyle(.secondary)
            } else {
                Text(entry.statusText)
                    .italic()
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("timeline.entry")
    }
}

/// Everything about one entry.
private struct EntryDetailView: View {
    let entry: Entry

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(entry.occurredAt, format: .dateTime.weekday(.wide).day().month(.wide).year().hour().minute())
                    .font(.title2)
                    .accessibilityIdentifier("detail.date")
                if let length = entry.lengthText {
                    Label(length, systemImage: "waveform")
                        .foregroundStyle(.secondary)
                }
                Divider()
                if let transcript = entry.transcript {
                    Text(transcript.text)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail.transcript")
                    Text("Transcribed by \(transcript.model)")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                        .accessibilityIdentifier("detail.model")
                } else {
                    Text(entry.statusText)
                        .italic()
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("detail.status")
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

extension Entry {
    /// Shown in place of the text while there is none.
    fileprivate var statusText: LocalizedStringKey {
        switch transcription {
        case .waiting, .running: "Transcribing…"
        case .failed: "The transcription failed."
        case .done, .other, nil: "No transcript."
        }
    }

    /// The recording's length, as minutes and seconds.
    fileprivate var lengthText: String? {
        guard let milliseconds = blob?.durationMilliseconds else { return nil }
        return Duration.milliseconds(milliseconds).formatted(.time(pattern: .minuteSecond))
    }
}
