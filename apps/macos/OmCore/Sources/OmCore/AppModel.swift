import Foundation
import Observation
import OmRust

/// Keeps the session token between launches. The Keychain in the app.
public protocol SessionStore: Sendable {
    func load() -> String?
    func save(_ token: String)
    func clear()
}

/// Everything the windows show, and what the buttons do.
///
/// The rules are the shared core's (ADR 0039, ADR 0048): the session, the
/// timeline, searching, and what is added and waits to be sent. This holds
/// what belongs to a Mac and its windows: what is selected, the microphone,
/// the speakers, and the pictures fetched to be shown.
@MainActor
@Observable
public final class AppModel {
    public enum Phase: Equatable, Sendable {
        /// Not known yet whether there is a session.
        case starting
        case signedOut
        case signedIn
    }

    /// What to tell the person when something did not work.
    public enum Problem: Equatable, Sendable {
        case wrongCode
        /// Sign-in is closed for about this many minutes.
        case locked(minutes: Int)
        case unreachable
        case unexpected
        case microphoneRefused
        /// The recording could not be made or read back.
        case recordingFailed
        case playbackFailed
        /// A recording could not be fetched to be played.
        case notFetched
        /// The file is this large, more than the server accepts. Trying
        /// again cannot help.
        case tooLarge(megabytes: Int)
        /// The server could not read the file as a recording. Trying again
        /// cannot help.
        case notARecording
        /// The server did not accept it, and answered with this status.
        case refused(status: Int)
        /// A file that was chosen is not a picture the server takes.
        case notAPicture
        /// A picture could not be read.
        case pictureFailed
        /// It could not be written to this Mac's disk.
        case couldNotKeep
        /// Its file is gone from this Mac's disk.
        case missing

        init(_ problem: OmRust.Problem) {
            self =
                switch problem {
                case .wrongCode: .wrongCode
                case .locked(let minutes): .locked(minutes: Int(minutes))
                case .unreachable: .unreachable
                case .unexpected: .unexpected
                case .tooLarge(let megabytes): .tooLarge(megabytes: Int(megabytes))
                case .notAPicture: .notAPicture
                case .notARecording: .notARecording
                case .refused(let status): .refused(status: Int(status))
                case .couldNotKeep: .couldNotKeep
                case .missing: .missing
                }
        }
    }

    /// Whether a voice note is being captured.
    public enum Capture: Equatable, Sendable {
        case idle
        /// Asked to start; the microphone is not running yet.
        case starting
        case recording(since: Date)
    }

    /// A voice note that was stopped and is not in the log yet: it can be
    /// listened to, and is then added or thrown away (ADR 0053).
    public struct Stopped: Equatable, Sendable {
        /// How long it is, in whole seconds.
        public let seconds: Int
        /// The entry it is said about, for an annotation.
        public let about: Entry.ID?
    }

    /// Something that has not reached the server yet.
    public struct Unsent: Identifiable, Equatable, Sendable {
        public let id: String
        public let occurredAt: Date
        /// `voice`, `image` or `text`.
        public let kind: String
        /// The entry it is about, for an annotation.
        public let parentID: String?
        /// Typed words.
        public let body: String?
        public let isSending: Bool
        /// Why the last attempt failed.
        public let problem: Problem?

        init(_ unsent: OmRust.Unsent) {
            id = unsent.id
            occurredAt = Date(milliseconds: unsent.occurredAt)
            kind = unsent.kind
            parentID = unsent.parentId
            body = unsent.body
            isSending = unsent.sending
            problem = unsent.problem.map(Problem.init)
        }
    }

    public private(set) var phase: Phase = .starting
    /// Shown on the sign-in screen.
    public private(set) var signInProblem: Problem?
    /// Shown above the timeline.
    public private(set) var timelineProblem: Problem?
    /// A request is on its way.
    public private(set) var isBusy = false
    /// Newest first.
    public private(set) var entries: [Entry] = []
    /// What the timeline lists: the entries, without the notes about another
    /// entry, which are shown with it. The core says which.
    public private(set) var rows: [Entry] = []
    public private(set) var canLoadMore = false
    /// The entries on screen are search results, not the whole timeline.
    public private(set) var isSearching = false
    /// Some text is still being produced, so the timeline should be read
    /// again in a while.
    public private(set) var isWaitingForTranscripts = false
    /// What is still on this Mac only, oldest first.
    public private(set) var unsent: [Unsent] = []
    public var selection: Entry.ID?
    /// What is typed in the search field. `applySearch` acts on it.
    public var searchText = ""
    public private(set) var capture: Capture = .idle
    /// How loud the microphone is right now, from 0 to 1.
    public private(set) var inputLevel = 0.0
    /// Shown next to the Record button.
    public private(set) var recordingProblem: Problem?
    /// The voice note waiting to be added or thrown away, if one is.
    public private(set) var stopped: Stopped?
    /// Whether the voice note that is waiting is being listened to.
    public private(set) var isPlayingStopped = false
    /// The entry being listened to.
    public private(set) var playing: Entry.ID?
    public private(set) var playbackProblem: Problem?
    /// The entry the recording in progress is about, if it is an annotation.
    public private(set) var recordingAbout: Entry.ID?
    /// Shown where a note is typed, when it could not even be kept.
    public private(set) var noteProblem: Problem?
    /// Shown above the timeline when adding pictures did not work.
    public private(set) var pictureProblem: Problem?
    /// A picture taken from the clipboard, shown for its words to be typed
    /// before it is added. `nil` when none is waiting.
    public private(set) var pastedPicture: Data?
    /// Pictures chosen or dropped, shown before they are added. Empty when
    /// none are waiting.
    public private(set) var offeredPictures: [Data] = []
    /// Pictures fetched to be shown, by the hash of their file.
    public private(set) var pictures: [String: Data] = [:]
    /// Pictures that could not be fetched, by the hash of their file.
    public private(set) var missingPictures: Set<String> = []
    /// What the account keeps and what was spent on it, as last asked.
    /// Nothing when it was not asked, or could not be had.
    public private(set) var usage: Usage?
    public private(set) var isAskingUsage = false
    /// The names of the scopes entries are in, as last read.
    public private(set) var scopes: [String] = []
    /// The scope the timeline shows, and searches. None: all of them.
    public private(set) var shownScope: String?
    /// The scope whose entries are copied to this Mac's disk, and the folder
    /// they are copied to. Nothing is written unless there are both.
    public private(set) var copiedScope: String?
    public private(set) var copyFolder: URL?

    private let core: OmRust.App
    private let watching: Watching
    private let microphone: any Microphone
    private let player: any Player
    private let now: () -> Date
    private let dateTaken: (Data) -> Date?
    /// Whether videos are played by a stand-in that needs no network.
    private let standInVideos: Bool
    private let reader: (any PictureReader)?
    private let drawer: (any DiagramDrawer)?
    private let preferences: (any Preferences)?
    static let copiedScopeKey = "copy.scope"
    static let copyFolderKey = "copy.folder"
    /// The search the entries on screen answer.
    private var search = ""
    /// Counts requests to play, so that an older one ending does not undo a
    /// newer one.
    private var playbackTurn = 0

    /// - Parameters:
    ///   - server: the server's address.
    ///   - folder: a folder of the app's own, where what has not been sent
    ///     yet is kept.
    ///   - dateTaken: when a picture says it was taken, if it says.
    ///   - reader: what reads pictures, if this device has something that
    ///     can.
    ///   - drawer: what draws a diagram as a picture, for a reading to be
    ///     checked by. Without one, readings are kept unchecked.
    ///   - preferences: where the choice of what to copy to disk is kept.
    public init(
        server: URL, folder: URL, sessions: any SessionStore, microphone: any Microphone, player: any Player,
        now: @escaping () -> Date, dateTaken: @escaping (Data) -> Date?, reader: (any PictureReader)? = nil,
        drawer: (any DiagramDrawer)? = nil, preferences: (any Preferences)? = nil, standInVideos: Bool = false
    ) {
        self.standInVideos = standInVideos
        let watching = Watching()
        var address = server.absoluteString
        if address.hasSuffix("/") { address.removeLast() }
        core = OmRust.App(
            server: address, folder: folder.path(percentEncoded: false), sessions: Sessions(kept: sessions),
            watcher: watching)
        self.watching = watching
        // Tests depend on nothing outside them: what a video is called is
        // asked of their own server, not of YouTube.
        if standInVideos { core.lookUpVideosAt(place: address) }
        self.microphone = microphone
        self.player = player
        self.now = now
        self.dateTaken = dateTaken
        self.reader = reader
        self.drawer = drawer
        self.preferences = preferences
        // What was chosen last time is copied this time too.
        copiedScope = preferences?.text(for: Self.copiedScopeKey)
        copyFolder = preferences?.text(for: Self.copyFolderKey).map { URL(filePath: $0, directoryHint: .isDirectory) }
        core.copyScope(scope: copiedScope, folder: copyFolder?.path(percentEncoded: false))
        // The core says so from threads of its own, whenever something
        // changes; what it says is read here, on the main thread.
        watching.attach { [weak self] in
            Task { @MainActor in self?.sync() }
        }
    }


    public var selectedEntry: Entry? {
        entries.first { $0.id == selection }
    }

    /// The core says how loud the microphone is as a share of the loudest it
    /// can be. A meter reads better in decibels: anything under -50 shows as
    /// silence, and the loudest as full.
    static func meter(_ level: Float) -> Double {
        guard level > 0 else { return 0 }
        return min(1, max(0, (20 * log10(Double(level)) + 50) / 50))
    }

    /// Six digits, ignoring spaces: worth sending to the server.
    public static func isPlausible(code: String) -> Bool {
        OmRust.isPlausible(code: code)
    }

    /// Call once at launch: goes straight to the timeline when a session was
    /// kept from last time.
    public func start() async {
        await core.start()
        sync()
        await core.copyWholeScope()
    }

    public func signIn(code: String) async {
        await core.signIn(code: code)
        sync()
        await core.copyWholeScope()
    }

    /// Reads the newest page again, keeping older pages already on screen.
    public func refresh() async {
        await core.refresh()
        sync()
    }

    /// Shows the entries that match what is typed in the search field, or
    /// the whole timeline again once the field is empty.
    public func applySearch() async {
        await core.search(words: searchText)
        sync()
    }

    public func loadMore() async {
        await core.loadMore()
        sync()
    }

    /// Ends the session here whatever the server says.
    public func signOut() async {
        await core.signOut()
        sync()
    }

    /// Has each picture that waits to be read read, newest first, and
    /// tells the server what it shows (ADR 0058). A picture that could not
    /// be read is left until the app starts again. Does nothing on a device
    /// with no reader, and nothing while it is already at it: a picture is
    /// never read twice at once, however often this is asked.
    private var isReadingPictures = false

    /// Why a picture got no answer from the reader, by entry, for as long
    /// as the app is open: what to put right on this Mac before asking
    /// again.
    public private(set) var readingTroubles: [String: ReadingTrouble] = [:]

    public func readPictures() async {
        guard let reader, !isReadingPictures else { return }
        isReadingPictures = true
        defer { isReadingPictures = false }
        while let next = core.nextToRead(), let blob = next.blob {
            var answer: PictureAnswer?
            var check: OmRust.Check?
            var spent = 0
            if let picture = await core.file(hash: blob.hash) {
                answer = await reader.read(picture, type: blob.mime, asking: .standard)
                readingTroubles[next.id] = answer == nil ? await reader.trouble() : nil
                if let first = answer {
                    (answer, check, spent) = await checked(first, of: picture, type: blob.mime, by: reader)
                }
            }
            // What it cost goes with it, for the server to add up.
            await core.readCounted(
                id: next.id, model: answer?.model ?? "", answer: answer?.text,
                width: UInt32(answer?.width ?? 0), height: UInt32(answer?.height ?? 0), check: check,
                tokens: spent > 0 ? UInt32(clamping: spent) : nil)
            sync()
        }
    }

    /// Checks a reader's answer about a diagram: draws the diagram from the
    /// answer, has the drawing compared with the picture, and has the
    /// picture read again with what differed, for as long as the core says
    /// to (ADR 0063). Gives the answer to keep and how it held up; no check
    /// when the picture is no diagram, nothing here draws, or the last
    /// answer could not be compared.
    private func checked(
        _ first: PictureAnswer, of picture: Data, type: String, by reader: any PictureReader
    ) async -> (PictureAnswer, OmRust.Check?, Int) {
        var answer = first
        var check: OmRust.Check?
        var corrections: UInt32 = 0
        // Every answer was paid for: the first, each comparison, each
        // correction.
        var spent = first.tokens
        while let drawer,
            let diagram = OmRust.drawing(answer: answer.text, width: UInt32(answer.width), height: UInt32(answer.height)),
            let drawn = drawer.picture(of: Diagram(diagram)),
            let said = await reader.compare(picture, with: drawn, asking: .checking),
            let found = OmRust.verdict(answer: said.text)
        {
            spent += said.tokens
            check = OmRust.Check(
                matches: found.matches, differences: found.differences, model: said.model, corrections: corrections)
            guard
                OmRust.corrects(found: found, corrections: corrections),
                let better = await reader.read(
                    picture, type: type, asking: .standard, correcting: answer.text, differences: found.differences)
            else { break }
            // What was found was about the earlier answer, not this one.
            answer = better
            spent += better.tokens
            check = nil
            corrections += 1
        }
        return (answer, check, spent)
    }

    // MARK: Recording

    /// - Parameter parentID: the entry the recording is about, to make it an
    ///   annotation of that entry.
    public func startRecording(about parentID: Entry.ID? = nil) async {
        guard phase == .signedIn, capture == .idle, stopped == nil else { return }
        recordingAbout = parentID
        capture = .starting
        recordingProblem = nil
        // The core is ready before the microphone speaks, so that nothing
        // of what is heard is lost.
        core.startRecording(sampleRate: microphoneSampleRate, about: parentID)
        do {
            try await microphone.start { [core] samples in core.heard(samples: samples) }
        } catch {
            core.cancelRecording()
            capture = .idle
            recordingAbout = nil
            recordingProblem = error == .microphoneRefused ? .microphoneRefused : .recordingFailed
            return
        }
        // Signed out while the microphone was starting.
        guard capture == .starting else { return microphone.stop() }
        capture = .recording(since: now())
        sync()
    }

    /// Starts a recording, or stops the one under way: what the key
    /// combination that works from any app does.
    public func toggleRecording() async {
        if case .recording = capture {
            stopRecording()
        } else {
            await startRecording()
        }
    }

    /// Ends the recording. It is not in the log yet: it waits, to be
    /// listened to, and then added or thrown away.
    public func stopRecording() {
        guard case .recording = capture else { return }
        capture = .idle
        recordingAbout = nil
        microphone.stop()
        core.finishRecording()
        sync()
        if stopped == nil {
            // Nothing was heard, so there is nothing to add.
            recordingProblem = .recordingFailed
        }
    }

    /// Plays the voice note that is waiting.
    public func playStopped() async {
        guard stopped != nil, let audio = core.reviewed() else { return }
        stopPlaying()
        playbackTurn += 1
        let turn = playbackTurn
        isPlayingStopped = true
        playbackProblem = nil
        do {
            try await player.play(audio)
        } catch {
            playbackProblem = .playbackFailed
        }
        if turn == playbackTurn {
            isPlayingStopped = false
        }
    }

    /// Adds the voice note that is waiting to the log.
    public func addStopped() async {
        guard stopped != nil else { return }
        stopPlaying()
        await core.keepReviewed()
        sync()
        if core.state().addingProblem != nil {
            recordingProblem = .couldNotKeep
        }
    }

    /// Throws away the voice note that is waiting. Nothing has become a
    /// fact yet.
    public func discardStopped() {
        guard stopped != nil else { return }
        stopPlaying()
        core.discardReviewed()
        sync()
    }

    /// Throws the recording away. Nothing has become a fact yet.
    public func cancelRecording() {
        guard case .recording = capture else { return }
        microphone.stop()
        core.cancelRecording()
        capture = .idle
        recordingAbout = nil
        sync()
    }

    /// Tries again to send something that is waiting.
    public func send(_ id: Unsent.ID) async {
        await core.send(id: id)
        sync()
    }

    /// Throws away something that was never sent. It exists only on this
    /// Mac, so this is the end of it.
    public func discard(_ id: Unsent.ID) {
        core.discard(id: id)
        sync()
    }

    // MARK: Typed notes and annotations

    /// What has been said or written about an entry, oldest first, among
    /// the entries that are loaded.
    public func annotations(of entry: Entry) -> [Entry] {
        // The core answers, but it is the entries here that a window watches:
        // reading them is what has it ask again when a note arrives.
        _ = entries
        return core.notesAbout(id: entry.id).map(Entry.init)
    }

    /// Adds typed text as an entry of its own, or as an annotation of
    /// `parentID`. Returns whether it was taken, so that what was typed is
    /// cleared only then. Taken is not yet sent: until the server has it, it
    /// shows among what is waiting.
    /// - Parameter stretch: the stretch of `parentID` the note is about,
    ///   for a video.
    public func addNote(_ typed: String, about parentID: Entry.ID? = nil, stretch: Stretch? = nil) async -> Bool {
        guard phase == .signedIn, !typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return false
        }
        noteProblem = nil
        let span = stretch.map { OmRust.Span(fromMs: $0.fromMs, toMs: $0.toMs) }
        await core.addNoteAbout(words: typed, about: parentID, span: span)
        sync()
        if core.state().addingProblem != nil {
            noteProblem = .couldNotKeep
            return false
        }
        return true
    }

    // MARK: Documents

    /// Starts a document and shows it. Nothing when it could not be
    /// started, which the timeline's problem says.
    @discardableResult
    public func startDocument() async -> Entry.ID? {
        guard phase == .signedIn else { return nil }
        let id = await core.startDocument()
        sync()
        if let id { selection = id }
        return id
    }

    /// Makes a document say `text`. Says whether the server has it.
    public func saveDocument(_ id: Entry.ID, text: String) async -> Bool {
        let saved = await core.writeDocument(id: id, text: text)
        sync()
        return saved
    }

    /// How long after the typing stops a document is saved.
    public var documentSaveDelay: Duration {
        .milliseconds(Int(OmRust.documentSaveDelayMs()))
    }

    /// The words the editor's page runs to format where the cursor is.
    public func editorWords(for format: Format) -> String {
        let ask: OmRust.EditorAsk =
            switch format {
            case .heading1: .heading(level: 1)
            case .heading2: .heading(level: 2)
            case .heading3: .heading(level: 3)
            case .text: .text
            case .bullets: .bullets
            case .numbers: .numbers
            case .bold: .bold
            case .table: .table
            case .row: .row
            case .column: .column
            case .deleteRow: .deleteRow
            case .deleteColumn: .deleteColumn
            case .deleteTable: .deleteTable
            }
        return OmRust.editorAsk(ask: ask)
    }

    // MARK: Links

    /// Whether what was typed is an address on the web, which is for the
    /// shared core to say.
    public func isWebAddress(_ typed: String) -> Bool {
        OmRust.webAddress(text: typed) != nil
    }

    /// The address on the web in a piece of text, such as what was last
    /// copied: for the shared core to find.
    public func address(in text: String) -> String? {
        OmRust.sharedAddress(text: text)
    }

    /// Adds an address on the web, such as a video, with words about it if
    /// any were typed. Returns whether it was taken.
    public func addLink(_ address: String, words: String) async -> Bool {
        guard phase == .signedIn else { return false }
        let added = await core.addLink(address: address, words: words)
        sync()
        return added
    }

    /// The page a note is written in when `editable`, or shown in as it
    /// looks: Markdown, drawn by the shared core's editor. In light ink
    /// when `dark`.
    public func notePage(_ text: String, editable: Bool, dark: Bool) -> VideoPage? {
        URL(string: OmRust.playerOrigin()).map {
            VideoPage(html: OmRust.editorPage(text: text, editable: editable, dark: dark), origin: $0)
        }
    }

    /// What the note's page said, which is for the shared core to read.
    public func heardFromEditor(_ said: String) -> EditorHeard? {
        switch OmRust.editorSaid(message: said) {
        case .ready: .ready
        case .changed(let text): .changed(text)
        case .height(let tall): .height(Int(tall))
        case nil: nil
        }
    }

    /// The page that plays the video a link leads to, when it leads to one.
    public func videoPage(for entry: Entry) -> VideoPage? {
        guard let address = entry.link?.url, let video = OmRust.video(address: address),
            let origin = URL(string: OmRust.playerOrigin())
        else { return nil }
        let html =
            standInVideos
            ? OmRust.standInPlayerPage(video: video, lengthMs: 120_000) : OmRust.playerPage(video: video)
        return VideoPage(html: html, origin: origin)
    }

    // MARK: Pictures

    /// Takes pictures that were chosen, or dropped on the window. They are
    /// not added yet: the window shows them first (ADR 0053).
    public func offer(_ files: [Data]) {
        guard phase == .signedIn, !files.isEmpty else { return }
        pictureProblem = nil
        offeredPictures = files
    }

    /// Adds the pictures being shown to the log. A picture counts as having
    /// happened when it was taken, if it says, and now otherwise.
    /// - Parameter described: whether a reader is to say what they show.
    ///   Otherwise they are kept and shown to no reader, until that is asked
    ///   for, picture by picture, with `readAgain`.
    public func addOffered(described: Bool) async {
        let files = offeredPictures
        offeredPictures = []
        for file in files {
            await add(picture: file, words: nil, described: described)
        }
    }

    /// Lets go of the pictures being shown without adding them.
    public func discardOffered() {
        offeredPictures = []
    }

    /// Takes what the clipboard holds as a picture to add. It is not added
    /// yet: the window shows it and asks for its words first.
    /// - `picture`: `nil` when the clipboard held none that could be read.
    public func paste(_ picture: Data?) {
        guard phase == .signedIn else { return }
        pictureProblem = picture == nil ? .pictureFailed : nil
        pastedPicture = picture
    }

    /// Adds the pasted picture to the log, with the words typed about it.
    /// - Parameter described: whether a reader is to say what it shows.
    public func addPastedPicture(words: String, described: Bool) async {
        guard let picture = pastedPicture else { return }
        pastedPicture = nil
        await add(picture: picture, words: words, described: described)
    }

    /// Lets go of the pasted picture without adding it.
    public func cancelPaste() {
        pastedPicture = nil
    }

    private func add(picture: Data, words: String?, described: Bool) async {
        let takenAt = dateTaken(picture)?.milliseconds
        if described {
            await core.addPicture(file: picture, takenAt: takenAt, words: words)
        } else {
            await core.addPictureUnread(file: picture, takenAt: takenAt, words: words)
        }
        sync()
        // Kept past the next picture, which may go well.
        if let problem = core.state().addingProblem {
            pictureProblem = Problem(problem)
        }
    }

    /// For the window to say that a chosen file could not even be read.
    public func pictureCouldNotBeRead() {
        pictureProblem = .pictureFailed
    }

    /// Fetches the picture of an entry, once, to be shown.
    public func loadPicture(of entry: Entry) async {
        guard phase == .signedIn, entry.isPicture, let hash = entry.blob?.hash, pictures[hash] == nil else { return }
        let picture = await core.file(hash: hash)
        sync()
        // Signed out while it was on its way: nothing to show it in.
        guard phase == .signedIn else { return }
        if let picture {
            pictures[hash] = picture
            missingPictures.remove(hash)
        } else {
            missingPictures.insert(hash)
        }
    }

    // MARK: Listening

    public func play(_ entry: Entry) async {
        guard phase == .signedIn, let hash = entry.blob?.hash else { return }
        stopPlaying()
        playbackTurn += 1
        let turn = playbackTurn
        playing = entry.id
        playbackProblem = nil

        let audio = await core.file(hash: hash)
        sync()
        // Stopped, signed out, or something else chosen, while the file was
        // on its way.
        guard turn == playbackTurn, playing == entry.id else { return }
        guard let audio else {
            playing = nil
            playbackProblem = .notFetched
            return
        }
        do {
            try await player.play(audio)
        } catch {
            playbackProblem = .playbackFailed
        }
        if turn == playbackTurn {
            playing = nil
        }
    }

    public func stopPlaying() {
        player.stop()
        playbackTurn += 1
        playing = nil
        isPlayingStopped = false
    }

    // MARK: What the core says

    /// Takes what the core says the screens should show.
    private func sync() {
        let state = core.state()
        let wasSignedIn = phase == .signedIn
        phase =
            switch state.phase {
            case .starting: .starting
            case .signedOut: .signedOut
            case .signedIn: .signedIn
            }
        signInProblem = state.signInProblem.map(Problem.init)
        timelineProblem = state.timelineProblem.map(Problem.init)
        isBusy = state.busy
        shownScope = state.scope
        canLoadMore = state.canLoadMore
        isWaitingForTranscripts = state.waitingForTranscripts
        inputLevel = Self.meter(state.recording?.level ?? 0)
        stopped = state.review.map { Stopped(seconds: Int($0.seconds), about: $0.about) }

        // The core leaves a search when something new arrives, so that it
        // is not lost from view. The field follows.
        if state.search.isEmpty, !search.isEmpty,
            searchText.trimmingCharacters(in: .whitespacesAndNewlines) == search
        {
            searchText = ""
        }
        search = state.search
        isSearching = !search.isEmpty

        entries = state.entries.map(Entry.init)
        rows = core.rows().map(Entry.init)
        unsent = state.unsent.map(Unsent.init)
        if let id = watching.arrived(in: state), let entry = entries.first(where: { $0.id == id }) {
            // An annotation leaves the entry it is about on screen, where it
            // now appears; anything else is selected itself.
            let parent = entry.parentID.flatMap { parentID in entries.first { $0.id == parentID } }
            selection = (parent ?? entry).id
        } else if !entries.contains(where: { $0.id == selection }) {
            selection = nil
        }

        if wasSignedIn, phase != .signedIn {
            leave()
        }
    }

    /// Has a picture read again, by this Mac's reader if it has one. Until
    /// the new reading arrives, the picture shows what it showed.
    public func readAgain(_ entry: Entry) async {
        await core.readAgain(id: entry.id)
        sync()
        await readPictures()
    }

    // MARK: Scopes

    /// Asks the server what the account keeps and what was spent on it.
    public func askUsage() async {
        isAskingUsage = true
        usage = (await core.usage()).map(Usage.init)
        isAskingUsage = false
    }

    /// Reads the names of the scopes in use.
    public func loadScopes() async {
        scopes = await core.scopes()
    }

    /// Shows only the entries in a scope, or all of them when none is
    /// named. What is searched for stays, within the scope.
    public func show(scope: String?) async {
        await core.showScope(scope: scope)
        sync()
    }

    /// Puts an entry in a scope, or in none. The entry itself is not
    /// changed: the server is told with a mark about it.
    public func put(_ entry: Entry, in scope: String?) async {
        await core.putInScope(id: entry.id, scope: scope)
        sync()
        await loadScopes()
    }

    /// Chooses the scope whose entries are copied to this Mac's disk, and
    /// the folder they go to. From then on, entries read from the server
    /// that are in that scope are written there as plain text, and no
    /// others. Without a scope or without a folder, nothing more is written.
    ///
    /// Everything already in the scope is written at once, whether it has
    /// been on screen or not, and again each time the app opens.
    public func copy(scope: String?, to folder: URL?) async {
        let name = scope?.trimmingCharacters(in: .whitespacesAndNewlines)
        copiedScope = name.flatMap { $0.isEmpty ? nil : $0 }
        copyFolder = folder
        let path = folder?.path(percentEncoded: false)
        preferences?.keep(copiedScope, for: Self.copiedScopeKey)
        preferences?.keep(path, for: Self.copyFolderKey)
        core.copyScope(scope: copiedScope, folder: path)
        await core.copyWholeScope()
    }

    /// The session ended: nothing of it stays in this window.
    private func leave() {
        microphone.stop()
        core.cancelRecording()
        stopPlaying()
        capture = .idle
        stopped = nil
        recordingProblem = nil
        playbackProblem = nil
        pictureProblem = nil
        pastedPicture = nil
        offeredPictures = []
        noteProblem = nil
        recordingAbout = nil
        pictures = [:]
        missingPictures = []
        scopes = []
        usage = nil
        searchText = ""
    }
}

/// Hands the core the place where the session is kept.
private final class Sessions: OmRust.SessionStore {
    private let kept: any SessionStore

    init(kept: any SessionStore) {
        self.kept = kept
    }

    func load() -> String? { kept.load() }
    func save(token: String) { kept.save(token) }
    func clear() { kept.clear() }
}

/// Told by the core, on its own threads, that something changed. It also
/// remembers what was waiting to be sent, so that the window can turn to it
/// when it arrives, however quickly that happens.
private final class Watching: OmRust.Watcher, @unchecked Sendable {
    private let lock = NSLock()
    private var told: (@Sendable () -> Void)?
    private var waited: Set<String> = []

    func attach(_ told: @escaping @Sendable () -> Void) {
        lock.withLock { self.told = told }
    }

    func changed(state: OmRust.State) {
        let told = lock.withLock {
            waited.formUnion(state.unsent.map(\.id))
            return self.told
        }
        told?()
    }

    /// Something that was waiting and is now an entry, if there is one.
    ///
    /// Only what has arrived is forgotten. `state` may be older than what
    /// the core has said since, on its own threads: something noted as
    /// waiting a moment ago can be missing from it altogether, and is still
    /// on its way. What is discarded never becomes an entry, so keeping
    /// its name does no harm.
    func arrived(in state: OmRust.State) -> String? {
        lock.withLock {
            let stillWaiting = Set(state.unsent.map(\.id))
            let here = state.entries.filter { waited.contains($0.id) && !stillWaiting.contains($0.id) }
            waited.subtract(here.map(\.id))
            return here.last?.id
        }
    }
}
