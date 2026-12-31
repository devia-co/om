import OmCore
import SwiftUI

/// The timeline on the left, the selected entry on the right.
struct TimelineView: View {
    @Bindable var model: AppModel
    let refreshInterval: Duration
    let addsPreparedPicture: Bool

    var body: some View {
        NavigationSplitView {
            timeline
                .navigationSplitViewColumnWidth(min: 260, ideal: 320)
        } detail: {
            if let entry = model.selectedEntry {
                EntryDetailView(model: model, entry: entry)
            } else {
                Text("Select an entry")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.placeholder")
            }
        }
        .toolbar {
            ToolbarItem {
                Button("Record", systemImage: "record.circle") {
                    Task { await model.startRecording() }
                }
                .disabled(model.capture != .idle || model.stopped != nil)
                .accessibilityIdentifier("toolbar.record")
            }
            ToolbarItem {
                WriteNoteButton(model: model)
            }
            ToolbarItemGroup {
                AddPicturesButtons(model: model, addsPreparedPicture: addsPreparedPicture)
                PastePictureButton(model: model, addsPreparedPicture: addsPreparedPicture)
            }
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
        // Pictures dragged in from the Finder or from another app.
        .dropDestination(for: URL.self) { files, _ in
            Task { await addPictures(at: files, to: model) }
            return true
        }
        // A pasted picture is shown, for its words to be typed, before it is added.
        .sheet(
            isPresented: Binding(get: { model.pastedPicture != nil }, set: { if !$0 { model.cancelPaste() } })
        ) {
            if let picture = model.pastedPicture {
                PastedPictureSheet(model: model, picture: picture)
            }
        }
        .sheet(isPresented: Binding(get: { !model.offeredPictures.isEmpty }, set: { if !$0 { model.discardOffered() } })) {
            OfferedPicturesSheet(model: model, pictures: model.offeredPictures)
        }
        .searchable(text: $model.searchText, prompt: "Search")
        // Searches a moment after the typing stops, not at every letter.
        .task(id: model.searchText) {
            do {
                try await Task.sleep(for: .milliseconds(300))
            } catch {
                return
            }
            await model.applySearch()
        }
        // What is playing belongs to the entry that was on screen.
        .onChange(of: model.selection) { model.stopPlaying() }
        // While a transcript is on its way, look again every few seconds.
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: refreshInterval)
                if model.isWaitingForTranscripts {
                    await model.refresh()
                }
                // Pictures that wait are read here, by this Mac.
                await model.readPictures()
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
            if case .recording(let since) = model.capture {
                RecordingBar(model: model, since: since)
            }
            if let stopped = model.stopped {
                StoppedBar(model: model, stopped: stopped)
            }
            if let problem = model.recordingProblem {
                Text(problem.message)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .padding(8)
                    .accessibilityIdentifier("recording.problem")
            }
            if let problem = model.pictureProblem {
                Text(problem.message)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .padding(8)
                    .accessibilityIdentifier("picture.problem")
            }
            ForEach(model.unsent) { recording in
                UnsentRow(model: model, recording: recording)
            }
            if model.entries.isEmpty, model.isSearching {
                ContentUnavailableView.search
                    .accessibilityIdentifier("timeline.noresults")
            } else if model.entries.isEmpty {
                ContentUnavailableView(
                    "No entries yet",
                    systemImage: "waveform",
                    description: Text("Voice notes you record and pictures you add will appear here.")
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

/// Shown while a voice note is being recorded.
/// A voice note that was stopped: it is listened to, and then added to the
/// log, which keeps everything, or thrown away.
private struct StoppedBar: View {
    let model: AppModel
    let stopped: AppModel.Stopped

    var body: some View {
        HStack {
            Image(systemName: "waveform")
            Text(Duration.seconds(stopped.seconds).formatted(.time(pattern: .minuteSecond)))
                .font(.body.monospacedDigit())
                .accessibilityIdentifier("stopped.length")
            Button(model.isPlayingStopped ? "Stop" : "Play") {
                if model.isPlayingStopped {
                    model.stopPlaying()
                } else {
                    Task { await model.playStopped() }
                }
            }
            .accessibilityIdentifier("stopped.play")
            Spacer()
            Button("Discard", role: .destructive) {
                model.discardStopped()
            }
            .accessibilityIdentifier("stopped.discard")
            Button("Add") {
                Task { await model.addStopped() }
            }
            .keyboardShortcut(.defaultAction)
            .accessibilityIdentifier("stopped.add")
        }
        .padding(8)
    }
}

private struct RecordingBar: View {
    let model: AppModel
    let since: Date

    var body: some View {
        // Redrawn several times a second, for the clock and the level.
        SwiftUI.TimelineView(.periodic(from: since, by: 0.1)) { moment in
            HStack {
                Image(systemName: "record.circle.fill")
                    .foregroundStyle(.red)
                Text(Duration.seconds(max(0, moment.date.timeIntervalSince(since))).formatted(.time(pattern: .minuteSecond)))
                    .font(.body.monospacedDigit())
                    .accessibilityIdentifier("recording.elapsed")
                ProgressView(value: model.inputLevel)
                    .accessibilityIdentifier("recording.level")
                Button("Stop") {
                    model.stopRecording()
                }
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("recording.stop")
                Button("Cancel", role: .cancel) {
                    model.cancelRecording()
                }
                .accessibilityIdentifier("recording.cancel")
            }
        }
        .padding(8)
    }
}

/// Something that has not reached the server: being sent, or waiting to be
/// tried again.
private struct UnsentRow: View {
    let model: AppModel
    let recording: AppModel.Unsent
    @State private var isAskingToDiscard = false

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text(recording.occurredAt, format: .dateTime.day().month().year().hour().minute())
                    .font(.headline)
                if let words = recording.body {
                    Text(words)
                        .lineLimit(2)
                        .accessibilityIdentifier("unsent.words")
                }
                Group {
                    if recording.isSending {
                        Text("Sending…")
                    } else if let problem = recording.problem {
                        Text("Not sent. \(Text(problem.message))")
                    } else if recording.kind == "image" {
                        Text("Picture not sent yet.")
                    } else if recording.kind == "text" {
                        Text("Note not sent yet.")
                    } else {
                        Text("Not sent yet.")
                    }
                }
                .font(.callout)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("unsent.status")
            }
            Spacer()
            if !recording.isSending {
                Button("Try Again") {
                    Task { await model.send(recording.id) }
                }
                .accessibilityIdentifier("unsent.retry")
                Button("Discard", role: .destructive) {
                    isAskingToDiscard = true
                }
                .accessibilityIdentifier("unsent.discard")
            }
        }
        .padding(8)
        .confirmationDialog(discardQuestion, isPresented: $isAskingToDiscard) {
            Button(discardAnswer, role: .destructive) {
                model.discard(recording.id)
            }
            .accessibilityIdentifier("unsent.discard.confirm")
        } message: {
            if recording.kind == "image" {
                Text("om forgets its copy. Your own file stays where it is.")
            } else {
                Text("It exists only on this Mac. Discarding it deletes it for good.")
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
                if entry.parentID != nil {
                    Image(systemName: "arrowshape.turn.up.left")
                        .foregroundStyle(.secondary)
                        .accessibilityLabel("Note about another entry")
                }
                if let scope = entry.scope {
                    Text(scope)
                        .font(.caption)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .background(.quaternary, in: Capsule())
                }
                Spacer()
                if let length = entry.lengthText {
                    Text(length)
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            if entry.isPicture {
                Label(entry.body ?? String(localized: "Picture"), systemImage: "photo")
                    .lineLimit(2)
                    .foregroundStyle(.secondary)
            } else if let transcript = entry.transcript {
                Text(transcript.text)
                    .lineLimit(2)
                    .foregroundStyle(.secondary)
            } else if let body = entry.body {
                Text(body)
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
    let model: AppModel
    let entry: Entry

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                // The scope shares the date's line, so that it takes no
                // room from what is under it.
                HStack(alignment: .firstTextBaseline) {
                    Text(entry.occurredAt, format: .dateTime.weekday(.wide).day().month(.wide).year().hour().minute())
                        .font(.title2)
                        .accessibilityIdentifier("detail.date")
                    Spacer()
                    ScopeRow(model: model, entry: entry)
                }
                if let parentID = entry.parentID {
                    Button("Show the Entry This Is About", systemImage: "arrowshape.turn.up.left") {
                        model.selection = parentID
                    }
                    .disabled(!model.entries.contains { $0.id == parentID })
                    .accessibilityIdentifier("detail.parent")
                }
                if let length = entry.lengthText {
                    Label(length, systemImage: "waveform")
                        .foregroundStyle(.secondary)
                }
                if entry.isPicture {
                    EntryPicture(model: model, entry: entry)
                } else if entry.blob != nil {
                    if model.playing == entry.id {
                        Button("Stop", systemImage: "stop.fill") {
                            model.stopPlaying()
                        }
                        .accessibilityIdentifier("detail.stop")
                    } else {
                        Button("Play", systemImage: "play.fill") {
                            Task { await model.play(entry) }
                        }
                        .accessibilityIdentifier("detail.play")
                    }
                }
                if let problem = model.playbackProblem {
                    Text(problem.message)
                        .font(.callout)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("detail.playproblem")
                }
                Divider()
                if let body = entry.body {
                    Text(body)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail.body")
                }
                if entry.isPicture {
                    PictureDescription(model: model, entry: entry)
                } else if entry.isText {
                    // Nothing to transcribe.
                } else if let transcript = entry.transcript {
                    Text(transcript.text)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail.transcript")
                    Text("Transcribed by \(transcript.model)")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                        .accessibilityIdentifier("detail.model")
                    if let language = transcript.language {
                        Text("Language heard: \(Locale.current.localizedString(forLanguageCode: language) ?? language)")
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                            .accessibilityIdentifier("detail.language")
                    }
                } else {
                    Text(entry.statusText)
                        .italic()
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("detail.status")
                }
                Text(
                    "Reached the server on \(entry.recordedAt, format: .dateTime.day().month().year().hour().minute().second())"
                )
                .font(.caption)
                .foregroundStyle(.tertiary)
                .accessibilityIdentifier("detail.arrived")
                Divider()
                AnnotationsSection(model: model, entry: entry)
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

extension UnsentRow {
    fileprivate var discardQuestion: LocalizedStringKey {
        switch recording.kind {
        case "image": "Discard this picture?"
        case "text": "Discard this note?"
        default: "Discard this recording?"
        }
    }

    fileprivate var discardAnswer: LocalizedStringKey {
        switch recording.kind {
        case "image": "Discard Picture"
        case "text": "Discard Note"
        default: "Discard Recording"
        }
    }
}
