import OmCore
import ImageIO
import SwiftUI

/// The timeline on the left, the selected entry on the right.
struct TimelineView: View {
    @Bindable var model: AppModel
    let refreshInterval: Duration
    let addsPreparedPicture: Bool
    /// Whether a video is being watched with the timeline out of the way.
    @State private var isWatching = false
    /// Whether the timeline is shown: as the person left it with the
    /// button at the top of the window, and away while a video has the
    /// window.
    @State private var columns = NavigationSplitViewVisibility.all
    /// How it was before a video took the window, to go back to.
    @State private var columnsBefore = NavigationSplitViewVisibility.all

    var body: some View {
        let watching = isWatching && model.selectedEntry?.link != nil
        // A document with the timeline out of the way is being written and
        // nothing else: the buttons of the toolbar go, and what is over the
        // text is only what writing needs (issue 156).
        let writing = columns == .detailOnly && model.selectedEntry?.isDocument == true
        NavigationSplitView(columnVisibility: $columns) {
            timeline
                .navigationSplitViewColumnWidth(min: 260, ideal: 320)
        } detail: {
            if let entry = model.selectedEntry, entry.isDocument {
                DocumentView(model: model, entry: entry, isAlone: writing)
                    .id(entry.id)
            } else if let entry = model.selectedEntry {
                EntryDetailView(model: model, entry: entry, isWatching: $isWatching)
                    // Each entry its own: a video's place and marks are
                    // not another's.
                    .id(entry.id)
            } else {
                Text("Select an entry")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("detail.placeholder")
            }
        }
        .toolbar {
          if !writing {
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
            ToolbarItem {
                NewDocumentButton(model: model)
            }
            ToolbarItem {
                // In a test nothing is read from what the person copied.
                AddLinkButton(model: model, offersWhatWasCopied: !addsPreparedPicture)
            }
            ToolbarItemGroup {
                AddPicturesButtons(model: model, addsPreparedPicture: addsPreparedPicture)
                PastePictureButton(model: model, addsPreparedPicture: addsPreparedPicture)
            }
            ToolbarItem {
                Button("Refresh", systemImage: "arrow.clockwise") {
                    Task { await model.refresh() }
                }
                .keyboardShortcut("r")
                .help("Look for new entries (⌘R). The timeline also looks by itself every few seconds.")
                .accessibilityIdentifier("toolbar.refresh")
            }
            ToolbarItem {
                Button("Sign Out", systemImage: "rectangle.portrait.and.arrow.right") {
                    Task { await model.signOut() }
                }
                .accessibilityIdentifier("toolbar.signout")
            }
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
        // Over the timeline, which is what it searches, and away with it.
        .searchable(text: $model.searchText, placement: .sidebar, prompt: "Search")
        // Searches a moment after the typing stops, not at every letter.
        .task(id: model.searchText) {
            do {
                try await Task.sleep(for: .milliseconds(300))
            } catch {
                return
            }
            await model.applySearch()
        }
        // A video given the window sends the timeline away, and taking
        // the window back puts the timeline as it was. The timeline
        // brought back by hand ends the watching (issues 127 and 129).
        .onChange(of: watching) { _, now in
            if now {
                columnsBefore = columns
                columns = .detailOnly
            } else {
                columns = columnsBefore
            }
        }
        .onChange(of: columns) { _, now in
            if watching, now != .detailOnly {
                columnsBefore = now
                isWatching = false
            }
        }
        // What is playing belongs to the entry that was on screen.
        .onChange(of: model.selection) { model.stopPlaying() }
        // Look again every few seconds: for a transcript on its way, and for
        // what was added from another device.
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: refreshInterval)
                await model.refresh()
                // Pictures that wait are read here, by this Mac.
                await model.readPictures()
            }
        }
    }

    @ViewBuilder private var timeline: some View {
        VStack(spacing: 0) {
            // One scope at a time, or all of them. Nothing to choose from
            // while no entry is in a scope.
            if !model.scopes.isEmpty || model.shownScope != nil {
                ShownScopePicker(model: model)
            }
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
            if model.rows.isEmpty, model.isSearching {
                ContentUnavailableView.search
                    .accessibilityIdentifier("timeline.noresults")
            } else if model.rows.isEmpty {
                ContentUnavailableView(
                    "No entries yet",
                    systemImage: "waveform",
                    description: Text("Voice notes you record and pictures you add will appear here.")
                )
                .accessibilityIdentifier("timeline.empty")
            } else {
                List(selection: $model.selection) {
                    ForEach(model.rows) { entry in
                        EntryRow(model: model, entry: entry)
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

/// One entry in the timeline: what it is at a glance, what it says, and
/// when, in that order of weight.
private struct EntryRow: View {
    let model: AppModel
    let entry: Entry

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            EntryGlance(model: model, entry: entry)
            VStack(alignment: .leading, spacing: 3) {
                words
                    .lineLimit(2)
                HStack(spacing: 6) {
                    Text(entry.occurredAt, format: .dateTime.day().month().year().hour().minute())
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    // Only among search results: a note about another entry.
                    if entry.parentID != nil {
                        Image(systemName: "arrowshape.turn.up.left")
                            .font(.caption)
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
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("timeline.entry")
    }

    /// What was typed with it, or what was heard in it; failing both, what
    /// it is or what it waits for.
    @ViewBuilder private var words: some View {
        if let link = entry.link {
            // A link is what it is called, then what was written about it.
            Text([link.title ?? link.url, entry.body].compactMap(\.self).joined(separator: "\n"))
        } else if entry.isDocument {
            Text(entry.title ?? String(localized: "(untitled)"))
        } else if let words = entry.rowWords {
            Text(words)
        } else if let transcript = entry.transcript {
            Text(transcript.text)
        } else if entry.isPicture {
            Text("Picture")
                .foregroundStyle(.secondary)
        } else {
            Text(entry.statusText)
                .italic()
                .foregroundStyle(.tertiary)
        }
    }
}

/// What kind of entry a row is, seen before it is read: the picture itself,
/// small, or a mark for something said or written.
private struct EntryGlance: View {
    let model: AppModel
    let entry: Entry

    private static let side: CGFloat = 44

    var body: some View {
        Group {
            if let hash = entry.blob?.hash, entry.isPicture, let data = model.pictures[hash],
                let small = Thumbnails.image(for: hash, from: data, side: Self.side)
            {
                Image(nsImage: small)
                    .resizable()
                    .scaledToFill()
                    .accessibilityIdentifier("timeline.picture")
            } else {
                Image(systemName: mark)
                    .font(.title3)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(.quaternary)
            }
        }
        .frame(width: Self.side, height: Self.side)
        .clipShape(RoundedRectangle(cornerRadius: 6))
        .accessibilityHidden(true)
        // Fetched when the row comes on screen, once.
        .task(id: entry.blob?.hash) { await model.loadPicture(of: entry) }
    }

    private var mark: String {
        if entry.isPicture {
            "photo"
        } else if entry.kind == "voice" {
            "waveform"
        } else if entry.isVideo {
            "play.rectangle"
        } else if entry.link != nil {
            // An address that is kept, and is nothing to play (issue 159).
            "link"
        } else if entry.isDocument {
            "doc.text"
        } else {
            "text.alignleft"
        }
    }
}

/// Small versions of pictures for the timeline, made once each: a row is
/// drawn often, and decoding a whole photograph each time is slow.
@MainActor
private enum Thumbnails {
    private static let kept = NSCache<NSString, NSImage>()

    static func image(for hash: String, from data: Data, side: CGFloat) -> NSImage? {
        if let small = kept.object(forKey: hash as NSString) { return small }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            // Three times the side: sharp on a dense screen.
            kCGImageSourceThumbnailMaxPixelSize: side * 3,
        ]
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
            let drawn = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        let small = NSImage(cgImage: drawn, size: NSSize(width: side, height: side))
        kept.setObject(small, forKey: hash as NSString)
        return small
    }
}

/// Everything about one entry.
private struct EntryDetailView: View {
    let model: AppModel
    let entry: Entry
    /// Whether the video has the window, with the timeline out of the way.
    @Binding var isWatching: Bool
    /// The video being watched, for a link that leads to one.
    @State private var viewing = Viewing()

    /// What is being typed about the entry: kept here, so that it is still
    /// there when the video is made larger or smaller.
    @State private var draft = ""

    var body: some View {
        // The notes about a video are right under it, where the marks for
        // a stretch are made (issue 165); the rest about the entry comes
        // after them, or beside the video once the window was given to it.
        // One layout or the other around the same views, so that the video
        // goes on playing when the person changes between them.
        let page = entry.link == nil ? nil : model.videoPage(for: entry)
        let wide = isWatching && page != nil
        let layout = wide ? AnyLayout(HStackLayout(alignment: .top, spacing: 0)) : AnyLayout(VStackLayout(spacing: 0))
        GeometryReader { room in
            layout {
                if let link = entry.link, let page {
                    VStack(spacing: 0) {
                        // The video takes up to half of the height there
                        // is, a little more once it has the window, and
                        // leaves the rest to the notes.
                        VideoSection(
                            page: page, address: link.url, viewing: viewing, isWatching: $isWatching,
                            tallest: max(240, room.size.height * (wide ? 0.62 : 0.5)))
                        if wide {
                            Divider()
                            ScrollView {
                                notes
                                    .padding(20)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                        }
                    }
                    Divider()
                        .padding(wide ? .leading : .top, wide ? 10 : 0)
                }
                about(isVideo: page != nil, narrow: wide)
                    .frame(maxWidth: wide ? 320 : .infinity)
            }
            .frame(width: room.size.width, height: room.size.height, alignment: .top)
        }
    }

    private var notes: some View {
        AnnotationsSection(
            model: model, entry: entry, viewing: entry.link == nil ? nil : viewing, draft: $draft)
    }

    private func about(isVideo: Bool, narrow: Bool) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if isVideo && !narrow {
                    notes
                    Divider()
                }
                // The scope shares the date's line, so that it takes no
                // room from what is under it.
                // Beside a large video the column is narrow, and the two
                // go one over the other (issue 132).
                let line =
                    narrow
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                    : AnyLayout(HStackLayout(alignment: .firstTextBaseline))
                line {
                    Text(entry.occurredAt, format: .dateTime.weekday(.wide).day().month(.wide).year().hour().minute())
                        .font(narrow ? .headline : .title2)
                        .accessibilityIdentifier("detail.date")
                    if !narrow { Spacer() }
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
                if let link = entry.link {
                    LinkSection(link: link)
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
                if let body = entry.body, entry.isText {
                    // A written note is Markdown: shown as it looks. What
                    // it says is read out as it was typed.
                    NoteShown(model: model, text: body)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(Text(verbatim: body))
                        .accessibilityIdentifier("detail.body")
                } else if let body = entry.body {
                    Text(body)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail.body")
                }
                if entry.isPicture {
                    PictureDescription(model: model, entry: entry)
                } else if entry.isText || entry.link != nil {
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
                if !isVideo {
                    Divider()
                    notes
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
