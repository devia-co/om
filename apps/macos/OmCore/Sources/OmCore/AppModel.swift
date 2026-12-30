import Foundation
import Observation
// Only these two: the core has an Entry, an Unsent and an Error of its own.
import func OmRust.hash
import func OmRust.isPlausible

/// Keeps the session token between launches. The Keychain in the app.
public protocol SessionStore: Sendable {
    func load() -> String?
    func save(_ token: String)
    func clear()
}

/// Everything the windows show, and what the buttons do.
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
        /// The recording could not be made, kept or read back.
        case recordingFailed
        case playbackFailed
        /// The recording is this large, more than the server accepts.
        /// Trying again cannot help.
        case tooLarge(megabytes: Int)
        /// The server could not read the file as a recording. Trying again
        /// cannot help.
        case notARecording
        /// The server did not accept a recording, and answered with this
        /// status.
        case refused(status: Int)
        /// A file that was chosen is not a picture the server takes.
        case notAPicture
        /// A picture could not be read or kept.
        case pictureFailed
    }

    /// Whether a voice note is being captured.
    public enum Capture: Equatable, Sendable {
        case idle
        /// Asked to start; the microphone is not running yet.
        case starting
        case recording(since: Date)
    }

    /// A recording that has not reached the server yet.
    public struct Unsent: Identifiable, Equatable, Sendable {
        public let id: UUID
        public let occurredAt: Date
        /// `voice` or `image`.
        public var kind = "voice"
        public var mime = "audio/flac"
        /// The entry a spoken annotation is about.
        public var parentID: UUID?
        public var isSending = false
        /// Why the last attempt failed.
        public var problem: Problem?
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
    public var selection: Entry.ID?
    /// What is typed in the search field. `applySearch` acts on it.
    public var searchText = ""
    public private(set) var capture: Capture = .idle
    /// Shown next to the Record button.
    public private(set) var recordingProblem: Problem?
    /// Recordings still on this Mac only, oldest first.
    public private(set) var unsent: [Unsent] = []
    /// The entry being listened to.
    public private(set) var playing: Entry.ID?
    public private(set) var playbackProblem: Problem?
    /// The entry the recording in progress is about, if it is an annotation.
    public private(set) var recordingAbout: Entry.ID?
    /// Shown where a note is typed, when saving it did not work.
    public private(set) var noteProblem: Problem?
    /// Shown above the timeline when adding pictures did not work.
    public private(set) var pictureProblem: Problem?
    /// Pictures fetched or just sent, by the hash of their file.
    public private(set) var pictures: [String: Data] = [:]
    /// Pictures that could not be fetched, by the hash of their file.
    public private(set) var missingPictures: Set<String> = []

    private let server: Server
    private let sessions: any SessionStore
    private let recorder: any Recorder
    private let player: any Player
    private let outbox: Outbox
    private let now: () -> Date
    private let newID: () -> UUID
    private let dateTaken: (Data) -> Date?
    /// The last typed note that was sent, kept so that trying the same note
    /// again is the same entry and cannot become two.
    private var lastNote: (id: UUID, text: String, parentID: UUID?, occurredAt: Date)?
    private var token: String?
    /// The search the entries on screen answer. Empty: the whole timeline.
    private var search = ""
    /// Counts requests to play, so that an older one ending does not undo a
    /// newer one.
    private var playbackTurn = 0
    /// Where the next, older page starts. `nil` when everything is loaded.
    private var next: String?

    public init(
        server: Server, sessions: any SessionStore, recorder: any Recorder, player: any Player, outbox: Outbox,
        now: @escaping () -> Date = Date.init, newID: @escaping () -> UUID = UUID.init,
        dateTaken: @escaping (Data) -> Date? = { _ in nil }
    ) {
        self.server = server
        self.sessions = sessions
        self.recorder = recorder
        self.player = player
        self.outbox = outbox
        self.now = now
        self.newID = newID
        self.dateTaken = dateTaken
    }

    /// How loud the microphone is right now, from 0 to 1.
    public var inputLevel: Double { recorder.level }

    public var selectedEntry: Entry? {
        entries.first { $0.id == selection }
    }

    public var canLoadMore: Bool { next != nil }

    /// The entries on screen are search results, not the whole timeline.
    public var isSearching: Bool { !search.isEmpty }

    /// Some text is still being produced, so the timeline should be read
    /// again in a while.
    public var isWaitingForTranscripts: Bool {
        entries.contains(where: \.isBeingTranscribed)
    }

    /// Six digits, ignoring spaces: worth sending to the server. The shared
    /// core's rule.
    public static func isPlausible(code: String) -> Bool {
        OmRust.isPlausible(code: code)
    }

    /// Call once at launch: goes straight to the timeline when a session was
    /// kept from last time.
    public func start() async {
        guard phase == .starting else { return }
        guard let kept = sessions.load() else {
            phase = .signedOut
            return
        }
        enter(with: kept)
        await refresh()
    }

    public func signIn(code: String) async {
        guard !isBusy, Self.isPlausible(code: code) else { return }
        isBusy = true
        signInProblem = nil
        do {
            let new = try await server.signIn(code: code.filter { !$0.isWhitespace })
            sessions.save(new)
            enter(with: new)
            isBusy = false
            await refresh()
        } catch {
            signInProblem = Self.problem(error)
            isBusy = false
        }
    }

    /// Reads the newest page again, keeping older pages already on screen.
    public func refresh() async {
        guard let token else { return }
        do {
            let page = try await server.entries(token: token, search: search)
            let fresh = Set(page.entries.map(\.id))
            let older = entries.filter { !fresh.contains($0.id) }
            if older.isEmpty {
                next = page.next
            }
            entries = page.entries + older
            timelineProblem = nil
        } catch {
            failed(error)
        }
    }

    /// Shows the entries that match what is typed in the search field, or
    /// the whole timeline again once the field is empty.
    public func applySearch() async {
        let wanted = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let token, wanted != search else { return }
        do {
            let page = try await server.entries(token: token, search: wanted)
            // Something else was typed while this was on its way.
            guard wanted == searchText.trimmingCharacters(in: .whitespacesAndNewlines) else { return }
            search = wanted
            entries = page.entries
            next = page.next
            if !entries.contains(where: { $0.id == selection }) {
                selection = nil
            }
            timelineProblem = nil
        } catch {
            failed(error)
        }
    }

    public func loadMore() async {
        guard let token, let before = next, !isBusy else { return }
        isBusy = true
        do {
            let page = try await server.entries(token: token, before: before, search: search)
            let shown = Set(entries.map(\.id))
            entries += page.entries.filter { !shown.contains($0.id) }
            next = page.next
            timelineProblem = nil
        } catch {
            failed(error)
        }
        isBusy = false
    }

    /// Ends the session here whatever the server says: a session that could
    /// not be ended there expires by itself.
    public func signOut() async {
        guard let token else { return }
        try? await server.signOut(token: token)
        forgetSession()
    }

    // MARK: Recording

    /// - Parameter parentID: the entry the recording is about, to make it an
    ///   annotation of that entry.
    public func startRecording(about parentID: Entry.ID? = nil) async {
        guard phase == .signedIn, capture == .idle else { return }
        recordingAbout = parentID
        capture = .starting
        recordingProblem = nil
        do {
            try await recorder.start()
            capture = .recording(since: now())
        } catch {
            capture = .idle
            recordingAbout = nil
            recordingProblem = error == .microphoneRefused ? .microphoneRefused : .recordingFailed
        }
    }

    /// Ends the recording, keeps it on disk and sends it.
    public func stopRecording() async {
        guard case .recording(let since) = capture else { return }
        capture = .idle
        let parentID = recordingAbout
        recordingAbout = nil
        let id = newID()
        do {
            try outbox.keep(try await recorder.stop(), id: id, occurredAt: since, parentID: parentID)
        } catch {
            recordingProblem = .recordingFailed
            return
        }
        unsent.append(Unsent(id: id, occurredAt: since, parentID: parentID))
        await send(id)
    }

    /// Throws the recording away. Nothing has become a fact yet.
    public func cancelRecording() {
        guard case .recording = capture else { return }
        recorder.cancel()
        capture = .idle
        recordingAbout = nil
    }

    /// Sends a recording kept on disk: the file first, then its entry. Both
    /// can be repeated safely, so this is also "try again".
    public func send(_ id: UUID) async {
        guard let token, let index = unsent.firstIndex(where: { $0.id == id }), !unsent[index].isSending else {
            return
        }
        unsent[index].isSending = true
        unsent[index].problem = nil
        let occurredAt = unsent[index].occurredAt
        let kind = unsent[index].kind
        let mime = unsent[index].mime
        let parentID = unsent[index].parentID
        guard let audio = try? outbox.contents(of: id) else {
            settle(id, with: .recordingFailed)
            return
        }
        let hash = OmRust.hash(bytes: audio)
        do {
            try await server.store(audio, hash: hash, mime: mime, token: token)
            let entry = try await server.createEntry(
                id: id, kind: kind, occurredAt: occurredAt, blobHash: hash, parentID: parentID, token: token)
            outbox.remove(id)
            if entry.isPicture {
                // Already here: no need to fetch it back to show it.
                pictures[hash] = audio
            }
            // Signed out meanwhile: the fact is on the server, and this
            // window no longer shows a timeline to add it to.
            guard unsent.contains(where: { $0.id == id }) else { return }
            unsent.removeAll { $0.id == id }
            let wasSearching = isSearching
            if wasSearching {
                // The new note may not match the search, and must not be
                // lost from view: back to the whole timeline.
                searchText = ""
                search = ""
                entries = []
                next = nil
            }
            show(entry)
            if wasSearching {
                await refresh()
            }
        } catch {
            if error == .notSignedIn {
                forgetSession()
            } else {
                settle(id, with: Self.sendingProblem(error, bytes: audio.count))
            }
        }
    }

    /// Throws away a recording that was never sent. It exists only on this
    /// Mac, so this is the end of it.
    public func discard(_ id: UUID) {
        guard let index = unsent.firstIndex(where: { $0.id == id }), !unsent[index].isSending else { return }
        outbox.remove(id)
        unsent.remove(at: index)
    }

    private func settle(_ id: UUID, with problem: Problem) {
        guard let index = unsent.firstIndex(where: { $0.id == id }) else { return }
        unsent[index].isSending = false
        unsent[index].problem = problem
    }

    // MARK: Typed notes and annotations

    /// What has been said or written about an entry, oldest first, among
    /// the entries that are loaded.
    public func annotations(of entry: Entry) -> [Entry] {
        entries.filter { $0.parentID == entry.id }.sorted { $0.occurredAt < $1.occurredAt }
    }

    /// Saves typed text as an entry of its own, or as an annotation of
    /// `parentID`. Returns whether it was saved, so that what was typed is
    /// cleared only then.
    public func addNote(_ typed: String, about parentID: Entry.ID? = nil) async -> Bool {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let token, !text.isEmpty else { return false }
        noteProblem = nil
        // The same words about the same entry, tried again: the same entry.
        let note =
            if let lastNote, lastNote.text == text, lastNote.parentID == parentID {
                lastNote
            } else {
                (id: newID(), text: text, parentID: parentID, occurredAt: now())
            }
        lastNote = note
        do {
            let entry = try await server.createEntry(
                id: note.id, kind: "text", occurredAt: note.occurredAt, blobHash: nil, body: text,
                parentID: parentID, token: token)
            lastNote = nil
            // Signed out meanwhile: no timeline to add it to.
            guard self.token != nil else { return false }
            show(entry)
            return true
        } catch {
            if error == .notSignedIn {
                forgetSession()
            } else {
                noteProblem = Self.problem(error)
            }
            return false
        }
    }

    /// Puts a new entry at the head of the timeline. An annotation leaves
    /// the entry it is about on screen, where it now appears; anything else
    /// is selected itself.
    private func show(_ entry: Entry) {
        entries.removeAll { $0.id == entry.id }
        entries.insert(entry, at: 0)
        if let parentID = entry.parentID, entries.contains(where: { $0.id == parentID }) {
            selection = parentID
        } else {
            selection = entry.id
        }
    }

    // MARK: Pictures

    /// Adds pictures to the log: each is kept on disk, then sent, like a
    /// recording. A picture counts as having happened when it was taken, if
    /// it says, and now otherwise.
    public func addPictures(_ files: [Data]) async {
        guard phase == .signedIn else { return }
        pictureProblem = nil
        for file in files {
            guard let mime = PictureType.mime(of: file) else {
                pictureProblem = .notAPicture
                continue
            }
            let id = newID()
            let occurredAt = dateTaken(file) ?? now()
            do {
                try outbox.keep(picture: file, mime: mime, id: id, occurredAt: occurredAt)
            } catch {
                pictureProblem = .pictureFailed
                continue
            }
            unsent.append(Unsent(id: id, occurredAt: occurredAt, kind: "image", mime: mime))
            await send(id)
        }
    }

    /// For the window to say that a chosen file could not even be read.
    public func pictureCouldNotBeRead() {
        pictureProblem = .pictureFailed
    }

    /// Fetches the picture of an entry, once, to be shown.
    public func loadPicture(of entry: Entry) async {
        guard let token, entry.isPicture, let hash = entry.blob?.hash, pictures[hash] == nil else { return }
        do {
            let picture = try await server.blob(hash: hash, token: token)
            // Signed out while it was on its way: nothing to show it in.
            guard self.token != nil else { return }
            pictures[hash] = picture
            missingPictures.remove(hash)
        } catch {
            if error == .notSignedIn {
                forgetSession()
            } else {
                missingPictures.insert(hash)
            }
        }
    }

    // MARK: Listening

    public func play(_ entry: Entry) async {
        guard let token, let hash = entry.blob?.hash else { return }
        player.stop()
        playbackTurn += 1
        let turn = playbackTurn
        playing = entry.id
        playbackProblem = nil

        let audio: Data
        do {
            audio = try await server.blob(hash: hash, token: token)
        } catch {
            if error == .notSignedIn {
                forgetSession()
            } else if turn == playbackTurn {
                playing = nil
                playbackProblem = Self.problem(error)
            }
            return
        }
        // Stopped, or something else chosen, while the file was on its way.
        guard turn == playbackTurn, playing == entry.id else { return }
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
        playing = nil
    }

    // MARK: Session

    private func enter(with token: String) {
        self.token = token
        phase = .signedIn
        unsent = outbox.all().map {
            Unsent(id: $0.id, occurredAt: $0.occurredAt, kind: $0.kind, mime: $0.mime, parentID: $0.parentID)
        }
    }

    private func failed(_ error: ServerError) {
        if error == .notSignedIn {
            forgetSession()
        } else {
            timelineProblem = Self.problem(error)
        }
    }

    private func forgetSession() {
        sessions.clear()
        // Recordings kept on disk stay there, and show again after sign-in.
        recorder.cancel()
        player.stop()
        capture = .idle
        unsent = []
        playing = nil
        recordingProblem = nil
        playbackProblem = nil
        pictureProblem = nil
        noteProblem = nil
        recordingAbout = nil
        lastNote = nil
        pictures = [:]
        missingPictures = []
        searchText = ""
        search = ""
        token = nil
        next = nil
        entries = []
        selection = nil
        timelineProblem = nil
        signInProblem = nil
        phase = .signedOut
    }

    private static func problem(_ error: ServerError) -> Problem {
        switch error {
        case .wrongCode: .wrongCode
        case .locked(let seconds): .locked(minutes: max(1, (seconds + 59) / 60))
        case .unreachable: .unreachable
        case .notSignedIn, .unexpected, .tooLarge, .notARecording: .unexpected
        }
    }

    /// Why a recording was not sent, as precisely as the server said.
    private static func sendingProblem(_ error: ServerError, bytes: Int) -> Problem {
        switch error {
        case .tooLarge: .tooLarge(megabytes: (bytes + 1_048_575) / 1_048_576)
        case .notARecording: .notARecording
        case .unexpected(let status): .refused(status: status)
        default: problem(error)
        }
    }
}
