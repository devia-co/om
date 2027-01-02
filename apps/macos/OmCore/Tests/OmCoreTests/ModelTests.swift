import Foundation
import Observation
import Synchronization
import class OmRust.Client
import OmStandIn
import Testing

@testable import OmCore

/// The session the stand-in gives out.
private let standInToken = "stub-session-token"

/// A model and what it is connected to: the stand-in server, and a
/// microphone, speakers and Keychain that only pretend.
@MainActor
private struct World {
    let stub: StubServer
    let sessions: FakeSessions
    let microphone = FakeMicrophone()
    let player = FakePlayer()
    let model: AppModel
    /// What the model's clock says.
    static let now = Date(timeIntervalSince1970: 1_798_538_400)

    init(
        session: String? = nil, folder: URL = temporaryFolder(), dateTaken: @escaping (Data) -> Date? = { _ in nil },
        reader: (any PictureReader)? = nil, drawer: (any DiagramDrawer)? = nil,
        preferences: (any Preferences)? = nil, stub: StubServer? = nil, standInVideos: Bool = true
    ) throws {
        self.stub = try stub ?? StubServer()
        sessions = FakeSessions(session)
        model = AppModel(
            server: self.stub.url, folder: folder, sessions: sessions, microphone: microphone, player: player,
            now: { World.now }, dateTaken: dateTaken, reader: reader, drawer: drawer, preferences: preferences,
            standInVideos: standInVideos)
    }

    /// A model that has signed in.
    static func signedIn(
        folder: URL = temporaryFolder(), dateTaken: @escaping (Data) -> Date? = { _ in nil },
        reader: (any PictureReader)? = nil, drawer: (any DiagramDrawer)? = nil,
        preferences: (any Preferences)? = nil, stub: StubServer? = nil
    ) async throws -> World {
        let world = try World(
            folder: folder, dateTaken: dateTaken, reader: reader, drawer: drawer, preferences: preferences,
            stub: stub)
        await world.model.start()
        await world.model.signIn(code: StubServer.rightCode)
        return world
    }

    /// Two prepared pages: a recording still waiting for its text, and an
    /// older one that says something about coffee.
    func showTwoPages() {
        stub.show(pages: [
            [StubServer.entry(3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "waiting")],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done", text: "Remember to buy coffee.")
            ],
        ])
    }
}

/// Waits, for a few seconds at most, for something that happens on another
/// thread. What it waited for is asserted by the caller afterwards.
@MainActor
private func eventually(_ done: () -> Bool) async {
    let deadline = ContinuousClock.now + .seconds(5)
    while !done(), ContinuousClock.now < deadline {
        try? await Task.sleep(for: .milliseconds(5))
    }
}

/// A picture entry as the server describes it.
private func pictureJSON(_ number: Int, hash: String) -> String {
    #"""
    {"id":"\#(entryID(number))","kind":"image","occurred_at":"2026-12-28T10:00:00Z",
     "recorded_at":"2026-12-28T10:00:00Z","body":null,"parent_id":null,
     "blob":{"hash":"\#(hash)","mime":"image/png","bytes":10,"duration_ms":null},
     "transcript":null,"transcription":null}
    """#
}

/// A folder that cannot be one: its path is taken by a file.
private func impossibleFolder() -> URL {
    let file = FileManager.default.temporaryDirectory.appending(path: "not-a-folder-\(UUID().uuidString)")
    try! Data("x".utf8).write(to: file)
    return file
}

extension AppModel {
    /// Stops the recording and adds it at once, as someone who does not
    /// listen to it first does.
    /// Offers pictures and adds them at once.
    fileprivate func offerAndAdd(_ files: [Data], described: Bool = true) async {
        offer(files)
        await addOffered(described: described)
    }

    fileprivate func stopAndAdd() async {
        stopRecording()
        await addStopped()
    }
}

@MainActor
@Suite struct SessionTests {
    @Test func startsSignedOutWhenNoSessionWasKept() async throws {
        let world = try World()
        #expect(world.model.phase == .starting)

        await world.model.start()

        #expect(world.model.phase == .signedOut)
        #expect(world.stub.exchanges.isEmpty)
    }

    @Test func untilItHasStartedItIsNeitherSignedInNorOut() async throws {
        let world = try World(session: standInToken)

        // Whatever is asked of it first, the session is not decided here.
        world.model.discard("nothing")
        await world.model.refresh()

        #expect(world.model.phase == .starting)
        #expect(world.model.entries.isEmpty)
        #expect(world.stub.exchanges.isEmpty)
    }

    @Test func goesStraightToTheTimelineWhenASessionWasKept() async throws {
        let world = try World(session: standInToken)
        world.showTwoPages()

        await world.model.start()

        #expect(world.model.phase == .signedIn)
        #expect(world.model.entries.map(\.id) == [entryID(3)])
        #expect(world.model.canLoadMore)
    }

    @Test func aKeptSessionTheServerNoLongerKnowsEndsHere() async throws {
        let world = try World(session: "a session from long ago")

        await world.model.start()

        #expect(world.model.phase == .signedOut)
        #expect(world.sessions.load() == nil)
    }

    @Test func onlyAPlausibleCodeIsSent() async throws {
        let world = try World()
        await world.model.start()

        await world.model.signIn(code: "12345")
        await world.model.signIn(code: "six digits")

        #expect(world.stub.exchanges.isEmpty)
        #expect(world.model.phase == .signedOut)
        #expect(AppModel.isPlausible(code: "123 456"))
        #expect(!AppModel.isPlausible(code: "1234567"))
    }

    @Test func aWrongCodeAndALockedSignInAreSaid() async throws {
        let world = try World()
        await world.model.start()

        await world.model.signIn(code: "111111")
        #expect(world.model.signInProblem == .wrongCode)
        #expect(world.model.phase == .signedOut)

        await world.model.signIn(code: StubServer.lockedCode)
        #expect(world.model.signInProblem == .locked(minutes: 60))
        #expect(!world.model.isBusy)
    }

    @Test func theRightCodeOpensTheTimelineAndKeepsTheSession() async throws {
        let world = try World()
        world.showTwoPages()
        await world.model.start()
        await world.model.signIn(code: "111111")

        await world.model.signIn(code: " 123 456 ")

        #expect(world.model.phase == .signedIn)
        #expect(world.model.signInProblem == nil)
        #expect(world.sessions.load() == standInToken)
        #expect(world.model.entries.map(\.id) == [entryID(3)])
    }

    @Test func saysWhenTheServerCannotBeReached() async throws {
        // Nothing listens there. The address ends in a stroke, which the
        // core must not be given twice.
        let model = AppModel(
            server: URL(string: "http://127.0.0.1:1/")!, folder: temporaryFolder(), sessions: FakeSessions(),
            microphone: FakeMicrophone(), player: FakePlayer(), now: Date.init, dateTaken: { _ in nil })
        await model.start()

        await model.signIn(code: StubServer.rightCode)

        #expect(model.signInProblem == .unreachable)
        #expect(model.phase == .signedOut)
    }

    @Test func signingOutEndsTheSessionAndEmptiesTheWindow() async throws {
        let world = try await World.signedIn()
        world.stub.show(pages: [[pictureJSON(5, hash: "none")]])
        await world.model.offerAndAdd([pngPicture])
        let picture = try #require(world.model.entries.first)
        await world.model.loadPicture(of: picture)
        world.model.searchText = "anything"
        #expect(world.model.pictures.count == 1)

        await world.model.signOut()

        #expect(world.model.phase == .signedOut)
        #expect(world.stub.signOutCount == 1)
        #expect(world.sessions.load() == nil)
        #expect(world.model.entries.isEmpty)
        #expect(world.model.pictures.isEmpty)
        #expect(world.model.searchText.isEmpty)
        #expect(world.model.selection == nil)
        #expect(world.microphone.stops == 1)
        #expect(world.player.stops == 1)
    }

    @Test func everyProblemTheCoreNamesHasItsOwnHere() {
        #expect(AppModel.Problem(.wrongCode) == .wrongCode)
        #expect(AppModel.Problem(.locked(minutes: 2)) == .locked(minutes: 2))
        #expect(AppModel.Problem(.unreachable) == .unreachable)
        #expect(AppModel.Problem(.unexpected) == .unexpected)
        #expect(AppModel.Problem(.tooLarge(megabytes: 70)) == .tooLarge(megabytes: 70))
        #expect(AppModel.Problem(.notAPicture) == .notAPicture)
        #expect(AppModel.Problem(.notARecording) == .notARecording)
        #expect(AppModel.Problem(.refused(status: 422)) == .refused(status: 422))
        #expect(AppModel.Problem(.couldNotKeep) == .couldNotKeep)
        #expect(AppModel.Problem(.missing) == .missing)
    }
}

@MainActor
@Suite struct TimelineTests {
    @Test func showsEntriesAsTheServerDescribesThem() async throws {
        let world = try await World.signedIn()
        world.stub.show(pages: [
            [
                StubServer.entry(4, at: "2026-12-28T18:30:00.250Z", seconds: 62, transcription: "waiting"),
                StubServer.entry(3, at: "2026-12-28T17:00:00Z", seconds: 5, transcription: "running"),
                StubServer.entry(2, at: "2026-12-28T16:00:00Z", seconds: 5, transcription: "failed"),
                StubServer.entry(1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done", text: "Coffee."),
                StubServer.entry(0, at: "2026-12-27T20:00:00Z", seconds: 1, transcription: "paused"),
            ]
        ])

        await world.model.refresh()

        let entries = world.model.entries
        #expect(entries.map(\.transcription) == [.waiting, .running, .failed, .done, .other("paused")])
        #expect(entries.map(\.isBeingTranscribed) == [true, true, false, false, false])
        #expect(entries[0].occurredAt == Date(timeIntervalSince1970: 1_798_482_600.25))
        #expect(entries[0].recordedAt == entries[0].occurredAt)
        #expect(entries[0].blob?.durationMilliseconds == 62_000)
        #expect(entries[0].blob?.mime == "audio/flac")
        #expect(entries[0].transcript == nil)
        #expect(entries[3].transcript == Transcript(text: "Coffee.", model: "whisper.cpp ggml-medium-q5_0", language: "en"))
        #expect(!entries[0].isText && !entries[0].isPicture)
        #expect(world.model.isWaitingForTranscripts)
        #expect(!world.model.canLoadMore)
    }

    @Test func olderPagesAreAddedBelowAndKeptWhenTheNewestIsReadAgain() async throws {
        let world = try await World.signedIn()
        world.showTwoPages()
        await world.model.refresh()
        #expect(world.model.canLoadMore)

        await world.model.loadMore()

        #expect(world.model.entries.map(\.id) == [entryID(3), entryID(1)])
        #expect(!world.model.canLoadMore)

        await world.model.refresh()
        #expect(world.model.entries.map(\.id) == [entryID(3), entryID(1)])
        #expect(world.model.timelineProblem == nil)
    }

    @Test func choosingAnEntryMakesItTheSelectedOne() async throws {
        let world = try await World.signedIn()
        world.showTwoPages()
        await world.model.refresh()
        #expect(world.model.selectedEntry == nil)

        world.model.selection = entryID(3)

        #expect(world.model.selectedEntry?.id == entryID(3))
    }

    @Test func saysAboveTheTimelineWhenTheServerGoesAway() async throws {
        let stub = try StubServer()
        let sessions = FakeSessions(standInToken)
        let model = AppModel(
            server: stub.url, folder: temporaryFolder(), sessions: sessions, microphone: FakeMicrophone(),
            player: FakePlayer(), now: Date.init, dateTaken: { _ in nil })
        await model.start()
        #expect(model.timelineProblem == nil)
        stub.stop()

        await model.refresh()

        #expect(model.timelineProblem == .unreachable)
        // Still signed in: the session is not the problem.
        #expect(model.phase == .signedIn)
        #expect(sessions.load() == standInToken)
    }

    @Test func searchingShowsWhatMatchesAndClearingShowsEverythingAgain() async throws {
        let world = try await World.signedIn()
        world.showTwoPages()
        await world.model.refresh()
        world.model.selection = entryID(3)

        world.model.searchText = " coffee "
        await world.model.applySearch()

        #expect(world.model.isSearching)
        #expect(world.model.entries.map(\.id) == [entryID(1)])
        // What was selected is not among the results.
        #expect(world.model.selection == nil)

        world.model.searchText = ""
        await world.model.applySearch()

        #expect(!world.model.isSearching)
        #expect(world.model.entries.map(\.id) == [entryID(3)])
    }

    @Test func aNoteAddedDuringASearchEndsTheSearchSoThatItIsSeen() async throws {
        let world = try await World.signedIn()
        world.showTwoPages()
        world.model.searchText = "coffee"
        await world.model.applySearch()
        #expect(world.model.isSearching)

        #expect(await world.model.addNote("Tea, for a change."))

        #expect(!world.model.isSearching)
        #expect(world.model.searchText.isEmpty)
        #expect(world.model.selectedEntry?.body == "Tea, for a change.")
    }
}

@MainActor
@Suite struct RecordingTests {
    @Test func recordsAVoiceNoteAndSendsIt() async throws {
        let world = try await World.signedIn()

        await world.model.startRecording()
        #expect(world.model.capture == .recording(since: World.now))
        // The tone is a little over a third of the loudest there is: about
        // nine decibels under it, on a meter that starts fifty under.
        #expect(abs(world.model.inputLevel - 0.83) < 0.01)
        // Asking again while recording starts nothing new.
        await world.model.startRecording()
        #expect(world.microphone.starts == 1)

        await world.model.stopAndAdd()

        #expect(world.model.capture == .idle)
        #expect(world.model.inputLevel == 0)
        #expect(world.microphone.stops == 1)
        let recording = try #require(world.stub.storedRecordings.first)
        #expect(recording.starts(with: Data("fLaC".utf8)))
        // A second of sound, at 48 000 samples a second, as its header says.
        #expect(recording[18..<22] == Data([0x0B, 0xB8, 0x00, 0xF0]))
        #expect(world.stub.createdKinds == ["voice"])
        #expect(world.model.unsent.isEmpty)
        let entry = try #require(world.model.selectedEntry)
        // Dated by the core, when the recording began: just now.
        #expect(abs(entry.occurredAt.timeIntervalSinceNow) < 60)
        #expect(entry.transcription == .waiting)
        #expect(world.model.isWaitingForTranscripts)
        #expect(world.model.recordingProblem == nil)
    }

    @Test func nothingIsRecordedWithoutASession() async throws {
        let world = try World()
        await world.model.start()

        await world.model.startRecording()
        await world.model.stopAndAdd()
        world.model.cancelRecording()

        #expect(world.microphone.starts == 0)
        #expect(world.microphone.stops == 0)
        #expect(world.model.capture == .idle)
    }

    @Test func saysWhenTheMicrophoneIsRefusedOrFails() async throws {
        let world = try await World.signedIn()

        world.microphone.startError = .microphoneRefused
        await world.model.startRecording(about: entryID(1))
        #expect(world.model.recordingProblem == .microphoneRefused)
        #expect(world.model.capture == .idle)
        #expect(world.model.recordingAbout == nil)

        world.microphone.startError = .failed
        await world.model.startRecording()
        #expect(world.model.recordingProblem == .recordingFailed)

        // Trying again clears what was said.
        world.microphone.startError = nil
        await world.model.startRecording()
        #expect(world.model.recordingProblem == nil)
    }

    @Test func aRecordingInWhichNothingWasHeardIsNotSent() async throws {
        let world = try await World.signedIn()
        world.microphone.hears = []
        await world.model.startRecording()

        await world.model.stopAndAdd()

        #expect(world.model.recordingProblem == .recordingFailed)
        #expect(world.model.capture == .idle)
        #expect(world.stub.uploadAttempts == 0)
    }

    @Test func cancellingThrowsTheRecordingAway() async throws {
        let world = try await World.signedIn()
        await world.model.startRecording(about: entryID(1))
        #expect(world.model.recordingAbout == entryID(1))

        world.model.cancelRecording()

        #expect(world.microphone.stops == 1)
        #expect(world.model.capture == .idle)
        #expect(world.model.recordingAbout == nil)
        #expect(world.model.inputLevel == 0)
        // Nothing is left to stop, and nothing was sent.
        await world.model.stopAndAdd()
        #expect(world.stub.uploadAttempts == 0)
        #expect(world.model.recordingProblem == nil)
    }

    @Test func signingOutWhileTheMicrophoneStartsLeavesNothingRecording() async throws {
        let world = try await World.signedIn()
        let gate = Gate()
        world.microphone.gate = gate
        let starting = Task { await world.model.startRecording() }
        await gate.reached()
        #expect(world.model.capture == .starting)

        await world.model.signOut()
        gate.open()
        await starting.value

        #expect(world.model.capture == .idle)
        // Once on signing out, once more when the microphone was ready.
        #expect(world.microphone.stops == 2)
        // And what it then heard went nowhere.
        await world.model.signIn(code: StubServer.rightCode)
        await world.model.stopAndAdd()
        #expect(world.stub.uploadAttempts == 0)
    }

    @Test func aRecordingThatCannotBeKeptIsSaid() async throws {
        let world = try await World.signedIn(folder: impossibleFolder())
        await world.model.startRecording()

        await world.model.stopAndAdd()

        #expect(world.model.recordingProblem == .couldNotKeep)
        #expect(world.model.unsent.isEmpty)
        #expect(world.stub.uploadAttempts == 0)
    }

    @Test func aRecordingTheServerDidNotTakeWaitsAndIsSentOnTryingAgain() async throws {
        let world = try await World.signedIn()
        world.stub.refusesUploads = true
        await world.model.startRecording()

        await world.model.stopAndAdd()

        let waiting = try #require(world.model.unsent.first)
        #expect(waiting.kind == "voice")
        #expect(abs(waiting.occurredAt.timeIntervalSinceNow) < 60)
        #expect(waiting.problem == .unexpected)
        #expect(!waiting.isSending)
        #expect(waiting.parentID == nil && waiting.body == nil)
        #expect(world.model.entries.isEmpty)

        await world.model.send(waiting.id)
        #expect(world.model.unsent.map(\.id) == [waiting.id])
        #expect(world.stub.uploadAttempts == 2)

        world.stub.refusesUploads = false
        await world.model.send(waiting.id)

        #expect(world.model.unsent.isEmpty)
        #expect(world.model.entries.map(\.id) == [waiting.id])
        #expect(world.model.selection == waiting.id)
        #expect(world.stub.storedRecordings.count == 1)
    }

    @Test func whileItIsBeingSentItSaysSo() async throws {
        let world = try await World.signedIn()
        world.stub.refusesUploads = true
        await world.model.startRecording()
        await world.model.stopAndAdd()
        let id = try #require(world.model.unsent.first?.id)
        world.stub.refusesUploads = false
        world.stub.holdsPath = "/blobs/"

        let sending = Task { await world.model.send(id) }
        await eventually { world.model.unsent.first?.isSending == true }

        #expect(world.model.unsent.first?.isSending == true)
        #expect(world.model.unsent.first?.problem == nil)
        // Not thrown away while it is on its way.
        world.model.discard(id)
        #expect(world.model.unsent.count == 1)

        world.stub.holdsPath = nil
        await sending.value
        #expect(world.model.unsent.isEmpty)
        #expect(world.model.entries.count == 1)
    }

    @Test func aRecordingTooLargeForTheServerSaysSoAndCanBeDiscarded() async throws {
        let world = try await World.signedIn()
        world.stub.largestUpload = 8
        await world.model.startRecording()
        await world.model.stopAndAdd()
        let waiting = try #require(world.model.unsent.first)
        #expect(waiting.problem == .tooLarge(megabytes: 1))

        world.model.discard(waiting.id)

        #expect(world.model.unsent.isEmpty)
        #expect(world.stub.createdEntryCount == 0)
        // Gone for good: there is nothing left to send.
        await world.model.send(waiting.id)
        #expect(world.stub.uploadAttempts == 1)
    }
}

@MainActor
@Suite struct NoteTests {
    @Test func aTypedNoteBecomesAnEntryOfItsOwn() async throws {
        let world = try await World.signedIn()

        #expect(await world.model.addNote("  Call the plumber.\n"))

        #expect(world.stub.createdKinds == ["text"])
        let note = try #require(world.model.selectedEntry)
        #expect(note.isText)
        #expect(note.body == "Call the plumber.")
        #expect(note.blob == nil && note.transcription == nil)
        #expect(world.model.noteProblem == nil)
    }

    @Test func nothingTypedOrNoSessionAddsNothing() async throws {
        let world = try await World.signedIn()

        #expect(await world.model.addNote(" \n ") == false)
        await world.model.signOut()
        #expect(await world.model.addNote("Too late.") == false)

        #expect(world.stub.createdEntryCount == 0)
    }

    @Test func aWindowShowingAnEntrysNotesIsToldWhenOneArrives() async throws {
        let world = try await World.signedIn()
        await world.model.offerAndAdd([pngPicture])
        let picture = try #require(world.model.entries.first)

        // What a window does: it reads the notes, and is told when what it
        // read has changed, so that it reads them again.
        let told = Mutex(false)
        withObservationTracking {
            #expect(world.model.annotations(of: picture).isEmpty)
        } onChange: {
            told.withLock { $0 = true }
        }

        #expect(await world.model.addNote("The error shows after login.", about: picture.id))

        #expect(told.withLock { $0 })
        #expect(world.model.annotations(of: picture).map(\.body) == ["The error shows after login."])
    }

    @Test func aMacWithAReaderReadsThePicturesThatWaitAndTellsTheServer() async throws {
        let reader = FakeReader()
        let world = try await World.signedIn(reader: reader)
        await world.model.offerAndAdd([pngPicture, jpegPicture])
        #expect(world.model.entries.map(\.reading) == [.waiting, .waiting])

        await world.model.readPictures()

        // Each was fetched and shown to the reader with the core's words.
        #expect(reader.shown.map(\.type).sorted() == ["image/jpeg", "image/png"])
        #expect(Set(reader.shown.map(\.picture)) == [pngPicture, jpegPicture])
        let asked = try #require(reader.shown.first)
        #expect(asked.instructions.contains("exactly as written"))
        #expect(asked.schema.contains("is_diagram"))
        #expect(asked.question.contains("/somewhere/picture.png"))
        // The server was told, and the screen shows what it now says.
        for entry in world.model.entries {
            #expect(entry.reading == .done)
            let shown = try #require(entry.description)
            #expect(shown.text == "A kettle and a teapot.")
            #expect(shown.model == "fake reader")
            #expect(shown.doubts == ["the lid"])
            let diagram = try #require(shown.diagram)
            // Twice as wide as tall: a thousandth down is half a unit.
            #expect(diagram.size == CGSize(width: 1000, height: 500))
            #expect(diagram.shapes.map(\.frame) == [CGRect(x: 100, y: 200, width: 300, height: 100)])
        }
        #expect(!world.model.isWaitingForTranscripts)

        // Nothing waits any more: the reader is not asked again.
        await world.model.readPictures()
        #expect(reader.shown.count == 2)

        // Until one is asked to be read again: that one, once more.
        let first = try #require(world.model.entries.first)
        await world.model.readAgain(first)
        #expect(reader.shown.count == 3)
        #expect(world.stub.readingCount == 3)
        #expect(world.model.entries.map(\.reading) == [.done, .done])
    }

    @Test func aPictureAddedWithoutBeingDescribedIsShownToNoReaderUntilAsked() async throws {
        let reader = FakeReader()
        let world = try await World.signedIn(reader: reader)
        await world.model.offerAndAdd([pngPicture], described: false)
        world.model.paste(jpegPicture)
        await world.model.addPastedPicture(words: "The harbour", described: false)
        #expect(world.model.entries.map(\.reading) == [nil, nil])

        // Nothing waits: the reader is shown neither.
        await world.model.readPictures()
        #expect(reader.shown.isEmpty)
        #expect(world.stub.readingCount == 0)

        // Asked for one, that one is read, and the other still is not.
        let harbour = try #require(world.model.entries.first { $0.body == "The harbour" })
        await world.model.readAgain(harbour)
        #expect(reader.shown.map(\.type) == ["image/jpeg"])
        #expect(world.model.entries.first { $0.id == harbour.id }?.description != nil)
        #expect(world.model.entries.first { $0.id != harbour.id }?.reading == nil)
    }

    @Test func aDiagramsDescriptionIsCheckedByDrawingItAndComparingWithThePicture() async throws {
        let reader = FakeReader()
        let drawer = FakeDrawer()
        let world = try await World.signedIn(reader: reader, drawer: drawer)

        // Alike at the first look: kept as read, and said to match.
        await world.model.offerAndAdd([pngPicture])
        await world.model.readPictures()
        #expect(drawer.drawn == 1)
        #expect(reader.compared.count == 1)
        #expect(reader.compared[0].picture == pngPicture)
        #expect(reader.compared[0].drawing == Data("a drawing of 1 shape(s)".utf8))
        #expect(reader.compared[0].instructions.contains("These are not differences: typefaces"))
        #expect(reader.compared[0].question.contains("/somewhere/picture.png"))
        #expect(reader.compared[0].question.contains("/somewhere/drawing.png"))
        #expect(reader.corrected.isEmpty)
        var shown = try #require(world.model.entries.first?.description)
        #expect(shown.text == "A kettle and a teapot.")
        #expect(shown.check == Check(matches: true, differences: [], corrections: 0))
        // What the reading and the comparison cost went with it.
        #expect(world.model.usage == nil)
        await world.model.askUsage()
        #expect(world.model.usage?.tokens == 110)
        #expect(!world.model.isAskingUsage)

        // Different, then alike: read again once with what differed and the
        // earlier answer, and the second answer is the one kept.
        reader.verdicts = [#"{"same":false,"differences":["the lid is missing"]}"#]
        await world.model.readAgain(try #require(world.model.entries.first))
        #expect(reader.corrected.count == 1)
        #expect(reader.corrected[0].differences == ["the lid is missing"])
        #expect(reader.corrected[0].earlier.contains("A kettle and a teapot."))
        #expect(reader.corrected[0].question.contains("- the lid is missing"))
        #expect(reader.corrected[0].question.contains("/somewhere/earlier.json"))
        shown = try #require(world.model.entries.first?.description)
        #expect(shown.text == "A kettle and a teapot, read again 1.")
        #expect(shown.check == Check(matches: true, differences: [], corrections: 1))

        // Different every time: read again twice and no more, and what
        // still differs is kept with the last answer.
        let differing = #"{"same":false,"differences":["arrow 3 points the other way"]}"#
        reader.verdicts = [differing, differing, differing]
        await world.model.readAgain(try #require(world.model.entries.first))
        #expect(reader.corrected.count == 3)
        #expect(reader.compared.count == 6)
        shown = try #require(world.model.entries.first?.description)
        #expect(shown.text == "A kettle and a teapot, read again 3.")
        #expect(shown.check == Check(matches: false, differences: ["arrow 3 points the other way"], corrections: 2))

        // Every answer was paid for: 110, then 160 with one correction,
        // then 210 with two.
        await world.model.askUsage()
        let usage = try #require(world.model.usage)
        #expect(usage.tokens == 480)
        #expect(usage.tokensPerDay == 480)
        #expect([usage.pictures, usage.recordings, usage.notes] == [1, 0, 0])
        #expect(usage.bytes == Int64(pngPicture.count))
        #expect(usage.since == Date(timeIntervalSince1970: 1_798_538_400))

        // The server gone: nothing to show, and what was shown is not kept
        // as if it were still so.
        world.stub.stop()
        await world.model.askUsage()
        #expect(world.model.usage == nil)
    }

    @Test func aReadingThatCannotBeCheckedIsKeptWithoutACheck() async throws {
        // Nothing here draws.
        let reader = FakeReader()
        var world = try await World.signedIn(reader: reader)
        await world.model.offerAndAdd([pngPicture])
        await world.model.readPictures()
        #expect(reader.compared.isEmpty)
        var shown = try #require(world.model.entries.first?.description)
        #expect(shown.check == nil)

        // The drawing fails; the checker gives no answer, or one that is
        // not in the shape asked for.
        let drawer = FakeDrawer()
        world = try await World.signedIn(reader: reader, drawer: drawer)
        await world.model.offerAndAdd([pngPicture])
        drawer.isBroken = true
        await world.model.readPictures()
        #expect(reader.compared.isEmpty)
        drawer.isBroken = false
        for verdict in [nil, "They look alike."] {
            reader.verdicts = [verdict]
            await world.model.readAgain(try #require(world.model.entries.first))
            shown = try #require(world.model.entries.first?.description)
            #expect(shown.text == "A kettle and a teapot.")
            #expect(shown.check == nil)
        }

        // Read again, and then the new answer cannot be compared: it is
        // kept, and nothing is said of the check made on the earlier one.
        reader.verdicts = [#"{"same":false,"differences":["the lid is missing"]}"#, nil]
        await world.model.readAgain(try #require(world.model.entries.first))
        #expect(reader.corrected.count == 1)
        shown = try #require(world.model.entries.first?.description)
        #expect(shown.text == "A kettle and a teapot, read again 1.")
        #expect(shown.check == nil)

        // Differences, and the reader gives nothing when asked again: the
        // answer it had is kept, with what differs.
        reader.verdicts = [#"{"same":false,"differences":["the lid is missing"]}"#]
        reader.correctsWhenAsked = false
        await world.model.readAgain(try #require(world.model.entries.first))
        #expect(reader.corrected.count == 2)
        shown = try #require(world.model.entries.first?.description)
        #expect(shown.text == "A kettle and a teapot.")
        #expect(shown.check == Check(matches: false, differences: ["the lid is missing"], corrections: 0))
    }

    @Test func aPictureIsNotReadTwiceAtOnce() async throws {
        let reader = FakeReader()
        let world = try await World.signedIn(reader: reader)
        await world.model.offerAndAdd([pngPicture])

        // Asked twice at the same moment, as the button and the timeline's
        // own turn can.
        async let one: Void = world.model.readPictures()
        async let other: Void = world.model.readPictures()
        _ = await (one, other)

        #expect(reader.shown.count == 1)
        #expect(world.stub.readingCount == 1)
    }

    @Test func aPictureThatCouldNotBeReadIsLeftUntilTheAppStartsAgain() async throws {
        let reader = FakeReader()
        reader.isBlind = true
        reader.stoppedBy = .notSignedIn
        let world = try await World.signedIn(reader: reader)
        await world.model.offerAndAdd([pngPicture])

        await world.model.readPictures()
        await world.model.readPictures()

        #expect(reader.shown.count == 1)
        #expect(world.model.entries.map(\.reading) == [.waiting])
        // Why is kept with the picture, for its owner to put right.
        let id = try #require(world.model.entries.first?.id)
        #expect(world.model.readingTroubles == [id: .notSignedIn])
        // What the reader prints when it is no answer is read by the core.
        #expect(ReadingTrouble(said: #"{"is_error":true,"result":"Not logged in · Please run /login"}"#) == .notSignedIn)
        #expect(ReadingTrouble(said: #"{"is_error":true,"result":"Claude usage limit reached"}"#) == .outOfAllowance)
        #expect(ReadingTrouble(said: "") == .unknown)

        // And a Mac with no reader asks nobody.
        let plain = try await World.signedIn()
        await plain.model.offerAndAdd([pngPicture])
        await plain.model.readPictures()
        #expect(plain.model.entries.map(\.reading) == [.waiting])
    }

    @Test func whatAPictureShowsArrivesOnceTheServerHasReadIt() async throws {
        let world = try await World.signedIn()
        await world.model.offerAndAdd([pngPicture])
        let waiting = try #require(world.model.selectedEntry)
        #expect(waiting.reading == .waiting && waiting.description == nil)
        // The app asks again while it waits, as it does for a transcript.
        #expect(world.model.isWaitingForTranscripts)

        world.stub.finishReadings()
        await world.model.refresh()

        let read = try #require(world.model.selectedEntry)
        #expect(read.reading == .done)
        #expect(!world.model.isWaitingForTranscripts)
        let shown = try #require(read.description)
        #expect(shown.text == StubServer.seen)
        #expect(shown.model == "stand-in reader")
        #expect(shown.doubts == [StubServer.doubt])
        // The diagram in the screens' own types, every part where it was.
        let diagram = try #require(shown.diagram)
        #expect(diagram.size == CGSize(width: 400, height: 240))
        // How tall letters are comes from the core, sized so that words fit
        // where they were: a group's title, two boxes, and the loose words.
        let tenths = { (size: Double) in (size * 10).rounded() / 10 }
        let letters = diagram.shapes.map(\.textSize)
        #expect(letters.map(tenths) == [13.3, 16, 16])
        #expect(tenths(diagram.textSize) == 13.3)
        #expect(diagram.labels.map { tenths($0.size) } == [11.7])
        #expect(
            diagram.shapes
                == [
                    Diagram.Shape(
                        frame: CGRect(x: 10, y: 10, width: 380, height: 220), outline: "rounded", lines: ["Kitchen"], lineColours: [],
                        isGroup: true, isDashed: true, fill: nil, stroke: nil, textSize: letters[0],
                        hasLightWords: false),
                    Diagram.Shape(
                        frame: CGRect(x: 40, y: 90, width: 120, height: 70), outline: "rectangle", lines: ["Kettle"], lineColours: [],
                        isGroup: false, isDashed: false, fill: 0xFFF3C4, stroke: nil, textSize: letters[1],
                        hasLightWords: false),
                    Diagram.Shape(
                        frame: CGRect(x: 250, y: 90, width: 110, height: 70), outline: "ellipse", lines: ["Teapot"], lineColours: [],
                        isGroup: false, isDashed: false, fill: 0xFFF3C4, stroke: nil, textSize: letters[2],
                        hasLightWords: false),
                ])
        #expect(
            diagram.links
                == [
                    Diagram.Link(
                        route: [CGPoint(x: 160, y: 125), CGPoint(x: 250, y: 125)], arrow: "end", isDashed: false,
                        text: "fills", textAt: CGPoint(x: 205, y: 112), textFill: 0x202020, hasLightText: true,
                        stroke: nil)
                ])
        #expect(
            diagram.labels
                == [
                    Diagram.Label(
                        at: CGPoint(x: 200, y: 205), text: "5 minutes", colour: 0xCC0000, size: diagram.labels[0].size)
                ])
    }

    @Test func notesAboutAnEntryStayWithItTypedOrSaid() async throws {
        let world = try await World.signedIn()
        await world.model.offerAndAdd([pngPicture])
        let picture = try #require(world.model.selectedEntry)
        #expect(picture.isPicture)

        #expect(await world.model.addNote("The error shows after login.", about: picture.id))
        await world.model.startRecording(about: picture.id)
        #expect(world.model.recordingAbout == picture.id)
        await world.model.stopAndAdd()

        // The picture stays on screen: its notes appear under it.
        #expect(world.model.selection == picture.id)
        #expect(world.model.recordingAbout == nil)
        let notes = world.model.annotations(of: picture)
        #expect(notes.map(\.kind).sorted() == ["text", "voice"])
        #expect(notes.allSatisfy { $0.parentID == picture.id })
        #expect(world.stub.createdAnnotationCount == 2)

        // They are with the picture, and not in the timeline.
        #expect(world.model.entries.count == 3)
        #expect(world.model.rows.map(\.id) == [picture.id])
        // Searched for, a note is a result like any other.
        world.model.searchText = "login"
        await world.model.applySearch()
        #expect(world.model.rows.map(\.body) == ["The error shows after login."])
    }

    @Test func aNoteThatCannotBeSentWaitsWithItsWords() async throws {
        let stub = try StubServer()
        let model = AppModel(
            server: stub.url, folder: temporaryFolder(), sessions: FakeSessions(standInToken),
            microphone: FakeMicrophone(), player: FakePlayer(), now: Date.init, dateTaken: { _ in nil })
        await model.start()
        stub.stop()

        // Taken: it is kept on this Mac, so what was typed can be cleared.
        #expect(await model.addNote("Remember this."))

        let waiting = try #require(model.unsent.first)
        #expect(waiting.kind == "text")
        #expect(waiting.body == "Remember this.")
        #expect(waiting.problem == .unreachable)
        #expect(model.entries.isEmpty)
    }

    @Test func aNoteThatCannotEvenBeKeptStaysTyped() async throws {
        let world = try await World.signedIn(folder: impossibleFolder())

        #expect(await world.model.addNote("Nowhere to put this.") == false)

        #expect(world.model.noteProblem == .couldNotKeep)
        #expect(world.stub.createdEntryCount == 0)
    }
}

@MainActor
@Suite struct PictureTests {
    @Test func addsPicturesDatedWhenTheyWereTaken() async throws {
        let taken = Date(timeIntervalSince1970: 1_700_000_000)
        let world = try await World.signedIn(dateTaken: { $0 == jpegPicture ? taken : nil })

        await world.model.offerAndAdd([pngPicture, jpegPicture])

        #expect(world.stub.createdKinds == ["image", "image"])
        #expect(world.stub.storedTypes.sorted() == ["image/jpeg", "image/png"])
        let photograph = try #require(world.model.entries.first { $0.blob?.mime == "image/jpeg" })
        #expect(photograph.occurredAt == taken)
        #expect(photograph.isPicture)
        #expect(world.model.pictureProblem == nil)
        #expect(world.model.unsent.isEmpty)
    }

    @Test func aFileThatIsNotAPictureIsLeftOutAndSaid() async throws {
        let world = try await World.signedIn()

        await world.model.offerAndAdd([Data("GIF89a and then some more".utf8), pngPicture])

        #expect(world.model.pictureProblem == .notAPicture)
        #expect(world.stub.createdKinds == ["image"])

        // The next time it goes well, nothing is said.
        await world.model.offerAndAdd([jpegPicture])
        #expect(world.model.pictureProblem == nil)
    }

    @Test func aPastedPictureWaitsForItsWordsAndIsAddedWithThem() async throws {
        let world = try await World.signedIn()

        world.model.paste(pngPicture)

        // Shown, not added yet.
        #expect(world.model.pastedPicture == pngPicture)
        #expect(world.stub.createdKinds.isEmpty)

        await world.model.addPastedPicture(words: "  Invoice 2041, due in March  ", described: true)

        #expect(world.model.pastedPicture == nil)
        #expect(world.stub.createdKinds == ["image"])
        #expect(world.stub.createdBodies == ["Invoice 2041, due in March"])
        #expect(world.model.entries.first?.body == "Invoice 2041, due in March")
        #expect(world.model.entries.first?.isPicture == true)
        #expect(world.model.pictureProblem == nil)

        // Nothing is waiting any more, so nothing more is added.
        await world.model.addPastedPicture(words: "again", described: true)
        #expect(world.stub.createdKinds == ["image"])
    }

    @Test func aPastedPictureWithNoWordsIsJustAPictureAndOneLetGoIsNotAdded() async throws {
        let world = try await World.signedIn()

        world.model.paste(pngPicture)
        await world.model.addPastedPicture(words: "   ", described: true)
        #expect(world.stub.createdBodies == [nil])

        world.model.paste(jpegPicture)
        world.model.cancelPaste()
        #expect(world.model.pastedPicture == nil)
        await world.model.addPastedPicture(words: "never sent", described: true)
        #expect(world.stub.createdKinds == ["image"])
    }

    @Test func aClipboardWithNoPictureIsSaidAndWhatIsNotAPictureIsLeftOut() async throws {
        let world = try await World.signedIn()

        world.model.paste(nil)
        #expect(world.model.pastedPicture == nil)
        #expect(world.model.pictureProblem == .pictureFailed)

        // A picture pasted next clears what was said.
        world.model.paste(pngPicture)
        #expect(world.model.pictureProblem == nil)
        world.model.cancelPaste()

        world.model.paste(Data("some text that was copied".utf8))
        await world.model.addPastedPicture(words: "words", described: true)
        #expect(world.model.pictureProblem == .notAPicture)
        #expect(world.stub.createdKinds.isEmpty)
    }

    @Test func nothingIsPastedWithoutASessionAndSigningOutLetsGoOfWhatWasPasted() async throws {
        let signedOut = try World()
        await signedOut.model.start()
        signedOut.model.paste(pngPicture)
        #expect(signedOut.model.pastedPicture == nil)
        #expect(signedOut.model.pictureProblem == nil)

        let world = try await World.signedIn()
        world.model.paste(pngPicture)
        await world.model.signOut()
        #expect(world.model.pastedPicture == nil)
    }

    @Test func noPicturesWithoutASessionAndAnUnreadableFileIsSaid() async throws {
        let world = try World()
        await world.model.start()

        await world.model.offerAndAdd([pngPicture])
        world.model.pictureCouldNotBeRead()

        #expect(world.stub.exchanges.isEmpty)
        #expect(world.model.pictureProblem == .pictureFailed)
    }

    @Test func fetchesAPictureOnceToShowIt() async throws {
        let world = try await World.signedIn()
        await world.model.offerAndAdd([pngPicture])
        let picture = try #require(world.model.selectedEntry)
        let hash = try #require(picture.blob?.hash)

        await world.model.loadPicture(of: picture)
        await world.model.loadPicture(of: picture)

        #expect(world.model.pictures[hash] == pngPicture)
        #expect(world.stub.recordingFetches == 1)
        #expect(world.model.missingPictures.isEmpty)
    }

    @Test func aPictureThatCannotBeFetchedIsRememberedAsMissingUntilItCan() async throws {
        let world = try await World.signedIn()
        let hash = try await Client(base: world.stub.url.absoluteString)
            .store(file: jpegPicture, mime: "image/jpeg", token: standInToken)
        world.stub.show(pages: [[pictureJSON(5, hash: hash), pictureJSON(4, hash: String(repeating: "0", count: 64))]])
        await world.model.refresh()
        let (there, gone) = (world.model.entries[0], world.model.entries[1])

        await world.model.loadPicture(of: gone)
        #expect(world.model.missingPictures == [String(repeating: "0", count: 64)])
        #expect(world.model.pictures.isEmpty)

        world.stub.holdsPath = "/blobs/"
        let loading = Task { await world.model.loadPicture(of: there) }
        await eventually { world.stub.exchanges.last?.path == "/blobs/\(hash)" }
        // Signed out while it was on its way: nothing is kept of it.
        await world.model.signOut()
        world.stub.holdsPath = nil
        await loading.value

        #expect(world.model.pictures.isEmpty)
        #expect(world.model.missingPictures.isEmpty)
    }

    @Test func onlyPicturesAreFetchedToBeShown() async throws {
        let world = try await World.signedIn()
        world.showTwoPages()
        await world.model.refresh()
        let before = world.stub.exchanges.count

        await world.model.loadPicture(of: try #require(world.model.entries.first))

        #expect(world.stub.exchanges.count == before)
    }
}

@MainActor
@Suite struct ListeningTests {
    /// Signed in, with one recording made and sent.
    private func withARecording() async throws -> (World, Entry) {
        let world = try await World.signedIn()
        await world.model.startRecording()
        await world.model.stopAndAdd()
        return (world, try #require(world.model.selectedEntry))
    }

    @Test func playsARecordingFetchedFromTheServer() async throws {
        let (world, entry) = try await withARecording()
        let gate = Gate()
        world.player.gates = [gate]

        let playing = Task { await world.model.play(entry) }
        await gate.reached()
        #expect(world.model.playing == entry.id)

        gate.open()
        await playing.value

        #expect(world.player.played == world.stub.storedRecordings)
        #expect(world.model.playing == nil)
        #expect(world.model.playbackProblem == nil)
    }

    @Test func stoppingEndsThePlayback() async throws {
        let (world, entry) = try await withARecording()
        world.player.gates = [Gate()]
        let playing = Task { await world.model.play(entry) }
        await eventually { world.player.played.count == 1 }

        world.model.stopPlaying()
        await playing.value

        #expect(world.model.playing == nil)
        #expect(world.player.played.count == 1)
    }

    @Test func choosingAnotherRecordingStopsTheFirst() async throws {
        let (world, first) = try await withARecording()
        world.player.gates = [Gate(), Gate()]
        let one = Task { await world.model.play(first) }
        await eventually { world.player.played.count == 1 }

        let two = Task { await world.model.play(first) }
        await eventually { world.player.played.count == 2 }
        await one.value

        // The first ending does not end the second.
        #expect(world.model.playing == first.id)
        world.model.stopPlaying()
        await two.value
        #expect(world.model.playing == nil)
    }

    @Test func saysWhenTheRecordingCannotBeFetchedOrPlayed() async throws {
        let (world, entry) = try await withARecording()
        world.showTwoPages()
        await world.model.refresh()
        // A prepared entry: the stand-in has no file for it.
        let unknown = try #require(world.model.entries.first { $0.id == entryID(3) })

        await world.model.play(unknown)
        #expect(world.model.playbackProblem == .notFetched)
        #expect(world.model.playing == nil)
        #expect(world.player.played.isEmpty)

        world.player.isBroken = true
        await world.model.play(entry)
        #expect(world.model.playbackProblem == .playbackFailed)
        #expect(world.model.playing == nil)
    }

    @Test func stoppingWhileTheRecordingIsOnItsWayPlaysNothing() async throws {
        let (world, entry) = try await withARecording()
        world.stub.holdsPath = "/blobs/"
        let playing = Task { await world.model.play(entry) }
        await eventually { world.stub.exchanges.last?.method == "GET" && world.model.playing == entry.id }

        world.model.stopPlaying()
        world.stub.holdsPath = nil
        await playing.value

        #expect(world.player.played.isEmpty)
        #expect(world.model.playing == nil)
        #expect(world.model.playbackProblem == nil)
    }

    @Test func nothingIsPlayedWithoutASessionOrWithoutAFile() async throws {
        let (world, entry) = try await withARecording()
        #expect(await world.model.addNote("Words, not sound."))
        let note = try #require(world.model.selectedEntry)

        await world.model.play(note)
        await world.model.signOut()
        await world.model.play(entry)

        #expect(world.player.played.isEmpty)
        #expect(world.stub.recordingFetches == 0)
    }
}

@MainActor
@Suite struct OfferedTests {
    @Test func chosenPicturesAreShownAndNotAddedUntilSaid() async throws {
        let world = try await World.signedIn()
        // Nothing chosen: nothing is shown, and there is nothing to add.
        world.model.offer([])
        await world.model.addOffered(described: true)
        #expect(world.model.offeredPictures.isEmpty)
        #expect(world.stub.uploadAttempts == 0)

        world.model.offer([Data("one".utf8), Data("two".utf8)])

        #expect(world.model.offeredPictures.count == 2)
        #expect(world.stub.uploadAttempts == 0)
        #expect(world.model.entries.isEmpty && world.model.unsent.isEmpty)

        // Let go of: nothing is sent.
        world.model.discardOffered()
        #expect(world.model.offeredPictures.isEmpty)
        await world.model.addOffered(described: true)
        #expect(world.stub.uploadAttempts == 0)
    }

    @Test func picturesAreNotOfferedWithoutASessionAndSigningOutLetsGoOfThem() async throws {
        let world = try World()
        await world.model.start()
        world.model.offer([Data("one".utf8)])
        #expect(world.model.offeredPictures.isEmpty)

        await world.model.signIn(code: StubServer.rightCode)
        world.model.offer([Data("one".utf8)])
        #expect(world.model.offeredPictures.count == 1)
        await world.model.signOut()
        #expect(world.model.offeredPictures.isEmpty)
    }
}

@MainActor
@Suite struct StoppedTests {
    @Test func aStoppedRecordingWaitsAndIsNotInTheLogUntilItIsAdded() async throws {
        let world = try await World.signedIn()
        // Nothing waits: there is nothing to play, add or throw away.
        await world.model.playStopped()
        await world.model.addStopped()
        world.model.discardStopped()
        #expect(world.player.played.isEmpty)

        await world.model.startRecording(about: entryID(1))
        world.model.stopRecording()

        // A second of sound, said about an entry, waiting.
        #expect(world.model.stopped == AppModel.Stopped(seconds: 1, about: entryID(1)))
        #expect(world.model.capture == .idle)
        #expect(world.microphone.stops == 1)
        #expect(world.stub.uploadAttempts == 0)
        #expect(world.model.entries.isEmpty && world.model.unsent.isEmpty)
        // Nothing else is recorded meanwhile.
        await world.model.startRecording()
        #expect(world.microphone.starts == 1)

        await world.model.addStopped()

        // Its file reached the server, and nothing waits any more.
        #expect(world.model.stopped == nil)
        #expect(world.stub.storedRecordings.count == 1)
        #expect(world.model.recordingProblem == nil)
        // And one can be recorded again.
        await world.model.startRecording()
        #expect(world.microphone.starts == 2)
    }

    @Test func oneKeyCombinationStartsARecordingAndStopsIt() async throws {
        let world = try await World.signedIn()

        await world.model.toggleRecording()
        #expect(world.model.capture == .recording(since: World.now))

        await world.model.toggleRecording()
        #expect(world.model.capture == .idle)
        #expect(world.model.stopped?.seconds == 1)

        // While one waits, pressing again starts nothing.
        await world.model.toggleRecording()
        #expect(world.microphone.starts == 1)
    }

    @Test func aStoppedRecordingIsListenedToBeforeItIsAdded() async throws {
        let world = try await World.signedIn()
        await world.model.startRecording()
        world.model.stopRecording()
        let gate = Gate()
        world.player.gates = [gate]

        let playing = Task { await world.model.playStopped() }
        await gate.reached()
        #expect(world.model.isPlayingStopped)

        gate.open()
        await playing.value

        // What is played is the recording itself, which nothing was sent of.
        let heard = try #require(world.player.played.first)
        #expect(heard.starts(with: Data("fLaC".utf8)))
        #expect(!world.model.isPlayingStopped)
        #expect(world.model.playbackProblem == nil)
        #expect(world.stub.uploadAttempts == 0)

        // Added, it is the same file that reaches the server.
        await world.model.addStopped()
        #expect(world.stub.storedRecordings == [heard])
    }

    @Test func aStoppedRecordingThatIsThrownAwayGoesNowhere() async throws {
        let world = try await World.signedIn()
        await world.model.startRecording()
        world.model.stopRecording()
        let gate = Gate()
        world.player.gates = [gate]
        let playing = Task { await world.model.playStopped() }
        await gate.reached()

        // Thrown away while it plays: the playing stops with it.
        world.model.discardStopped()
        await playing.value

        #expect(world.model.stopped == nil)
        #expect(!world.model.isPlayingStopped)
        #expect(world.stub.uploadAttempts == 0)
        #expect(world.model.entries.isEmpty && world.model.unsent.isEmpty)
        #expect(world.model.recordingProblem == nil)
    }

    @Test func aStoppedRecordingThatCannotBePlayedSaysSoAndCanStillBeAdded() async throws {
        let world = try await World.signedIn()
        await world.model.startRecording()
        world.model.stopRecording()
        world.player.isBroken = true

        await world.model.playStopped()

        #expect(world.model.playbackProblem == .playbackFailed)
        #expect(!world.model.isPlayingStopped)
        await world.model.addStopped()
        #expect(world.stub.createdKinds == ["voice"])
    }

    @Test func signingOutThrowsAwayARecordingThatWaits() async throws {
        let world = try await World.signedIn()
        await world.model.startRecording()
        world.model.stopRecording()
        #expect(world.model.stopped != nil)

        await world.model.signOut()

        #expect(world.model.stopped == nil)
        await world.model.signIn(code: StubServer.rightCode)
        await world.model.addStopped()
        #expect(world.stub.uploadAttempts == 0)
    }
}

@MainActor
@Suite struct ScopeTests {
    @Test func anEntryIsPutInAScopeAndTakenOutAgain() async throws {
        let world = try await World.signedIn()
        #expect(await world.model.addNote("Prune the roses."))
        let note = try #require(world.model.selectedEntry)
        #expect(note.scope == nil)
        await world.model.loadScopes()
        #expect(world.model.scopes.isEmpty)

        await world.model.put(note, in: " garden ")

        #expect(world.model.selectedEntry?.scope == "garden")
        #expect(world.model.scopes == ["garden"])
        // The mark is not an entry of the timeline.
        #expect(world.model.entries.count == 1)
        #expect(world.stub.createdKinds == ["text"])

        await world.model.put(note, in: nil)

        #expect(world.model.selectedEntry?.scope == nil)
        #expect(world.model.scopes.isEmpty)
    }

    @Test func onlyEntriesInTheChosenScopeAreCopiedToDisk() async throws {
        let preferences = FakePreferences()
        let folder = FileManager.default.temporaryDirectory.appending(path: "copy-\(UUID().uuidString)")
        let world = try await World.signedIn(preferences: preferences)
        #expect(world.model.copiedScope == nil && world.model.copyFolder == nil)
        #expect(await world.model.addNote("Buy stamps."))
        #expect(await world.model.addNote("Prune the roses."))
        let roses = try #require(world.model.entries.first { $0.body == "Prune the roses." })
        let stamps = try #require(world.model.entries.first { $0.body == "Buy stamps." })
        let file = { (entry: Entry) in folder.appending(path: "\(entry.id).md") }
        let isThere = { (entry: Entry) in FileManager.default.fileExists(atPath: file(entry).path(percentEncoded: false)) }
        await world.model.put(roses, in: "garden")
        await world.model.put(stamps, in: "post")

        // Nothing is written until a scope and a folder are both chosen.
        #expect(!FileManager.default.fileExists(atPath: folder.path(percentEncoded: false)))
        // Where the copy once wrote an entry that is not on screen.
        let gone = folder.appending(path: "an-older-entry.md")
        await world.model.copy(scope: " garden ", to: folder)

        #expect(world.model.copiedScope == "garden" && world.model.copyFolder == folder)
        let written = try String(contentsOf: file(roses), encoding: .utf8)
        #expect(written.contains("scope: garden") && written.hasSuffix("\nPrune the roses.\n"))
        #expect(!isThere(stamps))

        // One scope is shown, and searched, until all are asked for again.
        #expect(world.model.shownScope == nil)
        await world.model.show(scope: " post ")
        #expect(world.model.shownScope == "post")
        #expect(world.model.entries.map(\.body) == ["Buy stamps."])
        world.model.searchText = "roses"
        await world.model.applySearch()
        #expect(world.model.entries.isEmpty)
        world.model.searchText = ""
        await world.model.applySearch()
        await world.model.show(scope: nil)
        #expect(world.model.shownScope == nil)
        #expect(world.model.entries.count == 2)

        // An entry taken out of the scope has its copy removed.
        await world.model.put(roses, in: nil)
        #expect(!isThere(roses))
        await world.model.put(roses, in: "garden")
        #expect(isThere(roses))

        // The whole scope is brought in line, not only what is on screen:
        // what the copy left behind for an entry no longer in it goes.
        try "---\nid: an-older-entry\nkind: text\n---\n".write(to: gone, atomically: true, encoding: .utf8)
        await world.model.copy(scope: "garden", to: folder)
        #expect(!FileManager.default.fileExists(atPath: gone.path(percentEncoded: false)))
        #expect(isThere(roses))

        // The choice is kept: the next launch copies without being told,
        // and brings the whole scope in line again.
        let again = FileManager.default.temporaryDirectory.appending(path: "copy-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: again, withIntermediateDirectories: true)
        let left = again.appending(path: "an-older-entry.md")
        try "---\nid: an-older-entry\nkind: text\n---\n".write(to: left, atomically: true, encoding: .utf8)
        preferences.keep(again.path(percentEncoded: false), for: AppModel.copyFolderKey)
        let later = try World(session: standInToken, preferences: preferences, stub: world.stub)
        await later.model.start()
        #expect(later.model.copiedScope == "garden")
        #expect(FileManager.default.fileExists(atPath: again.appending(path: "\(roses.id).md").path(percentEncoded: false)))
        #expect(!FileManager.default.fileExists(atPath: left.path(percentEncoded: false)))

        // Choosing no scope stops it, and that is kept too.
        await later.model.copy(scope: "  ", to: again)
        #expect(later.model.copiedScope == nil)
        #expect(preferences.text(for: AppModel.copiedScopeKey) == nil)
        await later.model.put(stamps, in: "garden")
        #expect(!FileManager.default.fileExists(atPath: again.appending(path: "\(stamps.id).md").path(percentEncoded: false)))
    }

    @Test func signingOutForgetsTheNamesOfTheScopes() async throws {
        let world = try await World.signedIn()
        #expect(await world.model.addNote("Prune the roses."))
        await world.model.put(try #require(world.model.selectedEntry), in: "garden")
        #expect(world.model.scopes == ["garden"])

        await world.model.signOut()

        #expect(world.model.scopes.isEmpty)
        await world.model.loadScopes()
        #expect(world.model.scopes.isEmpty)
    }

    // MARK: The note editor

    @Test func aNoteIsWrittenInAPageOfTheCoresAndWhatItSaysIsRead() async throws {
        let world = try await World.signedIn()

        let writing = try #require(world.model.notePage("# Tea", editable: true, dark: false))
        #expect(writing.origin.absoluteString == "https://co.devia.om")
        #expect(writing.html.contains("var TEXT = \"# Tea\";"))
        #expect(writing.html.contains("var EDITABLE = true;"))
        let reading = try #require(world.model.notePage("", editable: false, dark: true))
        #expect(reading.html.contains("var EDITABLE = false;"))
        #expect(reading.html != world.model.notePage("", editable: false, dark: false)?.html)

        #expect(world.model.heardFromEditor(#"{"kind":"ready"}"#) == .ready)
        #expect(world.model.heardFromEditor(##"{"kind":"changed","text":"# Tea"}"##) == .changed("# Tea"))
        #expect(world.model.heardFromEditor(#"{"kind":"height","px":240}"#) == .height(240))
        #expect(world.model.heardFromEditor("nonsense") == nil)
    }

    @Test func aDocumentIsStartedWrittenAndCalledByItsFirstWords() async throws {
        let world = try World()
        let model = world.model
        let server = world.stub
        // Signed out, nothing is started.
        #expect(await model.startDocument() == nil)
        await model.start()
        await model.signIn(code: StubServer.rightCode)

        // Started, it is the row on screen, and has no title yet.
        let id = try #require(await model.startDocument())
        #expect(model.selection == id)
        var document = try #require(model.selectedEntry)
        #expect(document.isDocument && document.title == nil && document.rowWords == nil)
        #expect(document.changedAt != nil)

        // Saved, it says the text, and is called by its first words.
        #expect(await model.saveDocument(id, text: "## Harbour plan\n\nThe tide decides."))
        document = try #require(model.selectedEntry)
        #expect(document.body == "## Harbour plan\n\nThe tide decides.")
        #expect(document.title == "Harbour plan" && document.rowWords == "Harbour plan")
        #expect(server.documents == ["## Harbour plan\n\nThe tide decides."])
        // What is not a document is not written, and that is said.
        #expect(await model.saveDocument("00000000-0000-7000-8000-000000000099", text: "No.") == false)
        #expect(model.timelineProblem != nil)
        // A note has no title and did not change.
        #expect(await model.addNote("A note."))
        let note = try #require(model.entries.first { $0.isText })
        #expect(note.title == nil && note.changedAt == nil)

        // Saved a moment after the typing stops; the buttons ask the editor.
        #expect(model.documentSaveDelay == .milliseconds(1500))
        #expect(Format.allCases.map(model.editorWords(for:)) == [
            #"om.format("heading", 1)"#, #"om.format("heading", 2)"#, #"om.format("heading", 3)"#,
            #"om.format("text")"#, #"om.format("bullets")"#, #"om.format("numbers")"#, #"om.format("bold")"#,
            #"om.format("table", { row: 2, col: 2 })"#, #"om.format("row")"#, #"om.format("column")"#,
            #"om.format("delete", "row")"#, #"om.format("delete", "column")"#, #"om.format("delete", "table")"#,
        ])
    }

    @Test func aNoteReadsOnOneLineInItsRow() async throws {
        let world = try await World.signedIn()
        #expect(await world.model.addNote("# Roses\n\n- prune\n- feed"))
        let note = try #require(world.model.entries.first)
        #expect(note.rowWords == "Roses prune feed")
        #expect(note.body == "# Roses\n\n- prune\n- feed")

        // Words about something else are shown as they were typed.
        #expect(await world.model.addLink("https://youtu.be/aqz-KE-bpKQ", words: "# Not a note"))
        #expect(world.model.entries.first?.rowWords == "# Not a note")
    }

    // MARK: Links and videos

    @Test func aVideoIsKeptByItsAddressWithWhatItIsCalled() async throws {
        let world = try await World.signedIn()

        #expect(world.model.isWebAddress("youtu.be/aqz-KE-bpKQ") == false)
        #expect(world.model.isWebAddress("https://youtu.be/aqz-KE-bpKQ"))
        // What was copied may hold an address among other words, or none.
        #expect(world.model.address(in: "See https://youtu.be/aqz-KE-bpKQ today") == "https://youtu.be/aqz-KE-bpKQ")
        #expect(world.model.address(in: "nothing to see") == nil)
        #expect(await world.model.addLink("not an address", words: "") == false)
        #expect(await world.model.addLink("https://youtu.be/aqz-KE-bpKQ?t=90", words: "Watch again"))

        #expect(world.stub.createdKinds == ["link"])
        let link = try #require(world.model.rows.first)
        #expect(link.kind == "link")
        #expect(link.body == "Watch again")
        // What it is called was asked of the place that knows videos.
        #expect(link.link == WebLink(url: "https://youtu.be/aqz-KE-bpKQ?t=90", title: "How a harbour works", author: "Tide Films"))
        #expect(link.span == nil)

        // It leads to a video, which a page of the shared core's plays.
        #expect(link.isVideo)
        let page = try #require(world.model.videoPage(for: link))
        #expect(page.origin == URL(string: "https://co.devia.om"))
        #expect(page.html.contains("stand-in video"))

        // Nothing is added without a session.
        await world.model.signOut()
        #expect(await world.model.addLink("https://youtu.be/aqz-KE-bpKQ", words: "") == false)
    }

    @Test func onlyAVideoHasAPageToPlayItAndTheRealOneIsYouTubes() async throws {
        let world = try World(standInVideos: false)
        await world.model.start()
        await world.model.signIn(code: StubServer.rightCode)

        #expect(await world.model.addNote("Not a link."))
        let note = try #require(world.model.rows.first)
        #expect(world.model.videoPage(for: note) == nil)

        // Nothing is asked of YouTube by a test: this address is no video.
        #expect(await world.model.addLink("https://shop.example/kettle", words: ""))
        let shop = try #require(world.model.rows.first { $0.kind == "link" })
        #expect(shop.link == WebLink(url: "https://shop.example/kettle", title: nil, author: nil))
        #expect(world.model.videoPage(for: shop) == nil)
        // Only an address that leads to a video is marked as one.
        #expect(!shop.isVideo && !note.isVideo)
    }

    @Test func theRealPlayersPageAsksYouTubeForTheVideo() async throws {
        let stub = try StubServer()
        stub.show(pages: [[StubServer.link(1, at: "2026-12-30T10:00:00Z", url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ")]])
        let world = try World(stub: stub, standInVideos: false)
        await world.model.start()
        await world.model.signIn(code: StubServer.rightCode)

        let link = try #require(world.model.rows.first)
        let page = try #require(world.model.videoPage(for: link))
        #expect(page.html.contains("aqz-KE-bpKQ"))
        #expect(page.html.contains("youtube"))
        #expect(!page.html.contains("stand-in video"))
    }

    @Test func aNoteSaysWhichStretchOfAVideoItIsAbout() async throws {
        let world = try await World.signedIn()
        #expect(await world.model.addLink("https://youtu.be/aqz-KE-bpKQ", words: ""))
        let link = try #require(world.model.rows.first)

        #expect(await world.model.addNote("The crane here.", about: link.id, stretch: Stretch(fromMs: 83_000, toMs: 125_000)))
        #expect(await world.model.addNote("And here.", about: link.id, stretch: Stretch(fromMs: 5_000)))
        #expect(await world.model.addNote("About all of it.", about: link.id))

        let notes = world.model.annotations(of: link).sorted { ($0.span?.fromMs ?? 0) > ($1.span?.fromMs ?? 0) }
        #expect(notes.map(\.span) == [Stretch(fromMs: 83_000, toMs: 125_000), Stretch(fromMs: 5_000), nil])
        #expect(notes.compactMap(\.span?.text) == ["1:23 – 2:05", "0:05"])
    }

    @Test func aVideoBeingWatchedIsFollowedAndAStretchOfItMarked() {
        let viewing = Viewing()
        var asked: [String] = []
        viewing.run = { asked.append($0) }

        // Before the player is ready there is nothing to show or mark.
        #expect(viewing.lengthMs == nil && viewing.clockText == "0:00 / 0:00")
        #expect(viewing.marked == nil && !viewing.canMarkEnd)
        viewing.markEnd()
        #expect(viewing.marked == nil)

        viewing.heard(#"{"kind":"ready","length_ms":120000}"#)
        #expect(viewing.lengthMs == 120_000)
        viewing.toggle()
        viewing.heard(#"{"kind":"at","at_ms":5000,"playing":true}"#)
        #expect(viewing.isPlaying && viewing.clockText == "0:05 / 2:00")
        viewing.toggle()
        #expect(asked == ["om.play()", "om.pause()"])

        // Captions are not shown until asked for, and can be put away.
        #expect(!viewing.showsCaptions)
        viewing.toggleCaptions()
        #expect(viewing.showsCaptions)
        viewing.toggleCaptions()
        #expect(!viewing.showsCaptions)
        #expect(asked.suffix(2) == ["om.captions(true)", "om.captions(false)"])

        // A start, and an end once the video is past it.
        viewing.markStart()
        #expect(viewing.marked == Stretch(fromMs: 5_000) && !viewing.canMarkEnd)
        viewing.markEnd()
        #expect(viewing.toMs == nil)
        viewing.heard(#"{"kind":"at","at_ms":9000,"playing":true}"#)
        #expect(viewing.canMarkEnd)
        viewing.markEnd()
        #expect(viewing.marked == Stretch(fromMs: 5_000, toMs: 9_000))

        // A new start before the end keeps the end; one at or after it does not.
        viewing.heard(#"{"kind":"at","at_ms":7000,"playing":true}"#)
        viewing.markStart()
        #expect(viewing.marked == Stretch(fromMs: 7_000, toMs: 9_000))
        viewing.heard(#"{"kind":"at","at_ms":9000,"playing":false}"#)
        viewing.markStart()
        #expect(viewing.marked == Stretch(fromMs: 9_000) && !viewing.isPlaying)
        viewing.clearMarks()
        #expect(viewing.marked == nil)

        // A note's stretch is gone to and played.
        asked = []
        viewing.go(to: Stretch(fromMs: 83_000, toMs: 125_000))
        viewing.seek(to: 1_000)
        #expect(asked == ["om.seek(83000)", "om.play()", "om.seek(1000)"])
        // Ten seconds back and ten on, from wherever it is.
        viewing.skip(bySeconds: -10)
        viewing.skip(bySeconds: 10)
        #expect(asked.suffix(2) == ["om.skip(-10000)", "om.skip(10000)"])

        // What is not the player's is not heard; a refusal is.
        viewing.heard("nonsense")
        #expect(!viewing.isRefused)
        viewing.heard(#"{"kind":"refused","code":101}"#)
        #expect(viewing.isRefused)
    }
}
