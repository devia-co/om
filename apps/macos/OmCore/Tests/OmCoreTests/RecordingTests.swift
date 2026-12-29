import CryptoKit
import Foundation
import Testing

@testable import OmCore

/// Recording a voice note, sending it, and listening to it.
@MainActor
@Suite struct RecordingTests {
    private let recorder = FakeRecorder()
    private let player = FakePlayer()
    private let directory: URL
    private let outbox: Outbox
    private let began = Date(timeIntervalSince1970: 1_798_538_400)
    private let audioHash = SHA256.hash(data: recordedAudio).map { String(format: "%02x", $0) }.joined()

    private let stored = FakeTransport.Answer.reply(status: 201, body: "")
    private let created = FakeTransport.Answer.reply(
        status: 201, body: entryJSON(7, transcription: "waiting", text: nil))
    private let timeline = FakeTransport.Answer.reply(status: 200, body: pageJSON([entryJSON(1)]))
    private let emptyTimeline = FakeTransport.Answer.reply(status: 200, body: pageJSON([]))

    init() {
        directory = temporaryOutboxDirectory()
        outbox = Outbox(directory: directory)
    }

    /// A model signed in with a kept session. The first answer is always the
    /// timeline it reads at launch.
    private func signedIn(_ transport: FakeTransport, sessions: FakeSessions = FakeSessions("kept")) async -> AppModel {
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: sessions,
            recorder: recorder, player: player, outbox: outbox,
            now: { began }, newID: { entryID(7) })
        await model.start()
        return model
    }

    private func keep(_ number: Int, at seconds: TimeInterval = 0) throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        try recordedAudio.write(to: file)
        try outbox.keep(file, id: entryID(number), occurredAt: Date(timeIntervalSince1970: seconds))
    }

    // MARK: Recording

    @Test func recordsThenSendsTheFileAndItsEntry() async throws {
        let transport = FakeTransport(timeline, stored, created)
        let model = await signedIn(transport)

        await model.startRecording()
        #expect(model.capture == .recording(since: began))
        #expect(model.inputLevel == 0.25)

        await model.stopRecording()

        #expect(model.capture == .idle)
        let put = transport.requests[1]
        #expect(put.httpMethod == "PUT")
        #expect(put.url?.path() == "/blobs/\(audioHash)")
        #expect(put.httpBody == recordedAudio)
        let post = transport.requests[2]
        #expect(post.httpMethod == "POST")
        let sent = try JSONDecoder().decode([String: String].self, from: try #require(post.httpBody))
        #expect(sent["id"] == "019b0000-0000-7000-8000-000000000007")
        #expect(sent["blob_hash"] == audioHash)
        #expect(sent["occurred_at"] == "2026-12-29T10:00:00.000Z")
        // The new entry leads the timeline, selected, awaiting its text.
        #expect(model.entries.map(\.id) == [entryID(7), entryID(1)])
        #expect(model.selection == entryID(7))
        #expect(model.isWaitingForTranscripts)
        // Nothing is left waiting, in the window or on disk.
        #expect(model.unsent.isEmpty)
        #expect(outbox.all().isEmpty)
        #expect(model.recordingProblem == nil)
    }

    @Test func eachRecordingGetsItsOwnIdAndTheTimeItBegan() async {
        // Left to itself, with no clock or ids supplied by the test.
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: FakeTransport(timeline)), sessions: FakeSessions("kept"),
            recorder: recorder, player: player, outbox: outbox)
        await model.start()
        let before = Date()

        for _ in 1...2 {
            await model.startRecording()
            await model.stopRecording()
        }

        // The server did not answer, so both wait here.
        #expect(model.unsent.count == 2)
        #expect(Set(model.unsent.map(\.id)).count == 2)
        #expect(model.unsent.allSatisfy { $0.occurredAt >= before && $0.occurredAt <= Date() })
    }

    @Test func doesNotRecordWhileSignedOut() async {
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: FakeTransport()), sessions: FakeSessions(),
            recorder: recorder, player: player, outbox: outbox)
        await model.start()

        await model.startRecording()

        #expect(model.capture == .idle)
        #expect(recorder.starts == 0)
    }

    @Test func aSecondRecordWhileOneIsStartingOrRunningIsIgnored() async {
        let model = await signedIn(FakeTransport(timeline))
        let gate = Gate()
        recorder.gate = gate

        let first = Task { await model.startRecording() }
        await gate.reached()
        #expect(model.capture == .starting)
        await model.startRecording()
        gate.open()
        await first.value
        await model.startRecording()

        #expect(model.capture == .recording(since: began))
        #expect(recorder.starts == 1)
    }

    @Test(arguments: [
        (RecorderError.microphoneRefused, AppModel.Problem.microphoneRefused), (.failed, .recordingFailed),
    ])
    func saysWhyRecordingCouldNotStart(error: RecorderError, problem: AppModel.Problem) async {
        let model = await signedIn(FakeTransport(timeline))
        recorder.startError = error

        await model.startRecording()

        #expect(model.capture == .idle)
        #expect(model.recordingProblem == problem)

        // Trying again clears the message.
        recorder.startError = nil
        await model.startRecording()
        #expect(model.recordingProblem == nil)
    }

    @Test func stoppingWhenNotRecordingDoesNothing() async {
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        await model.stopRecording()

        #expect(transport.requests.count == 1)
        #expect(model.unsent.isEmpty)
    }

    @Test func cancellingThrowsTheRecordingAway() async {
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        model.cancelRecording()
        #expect(recorder.cancels == 0)

        await model.startRecording()
        model.cancelRecording()

        #expect(model.capture == .idle)
        #expect(recorder.cancels == 1)
        // Nothing was sent and nothing was kept.
        #expect(transport.requests.count == 1)
        #expect(model.unsent.isEmpty)
        #expect(outbox.all().isEmpty)
    }

    @Test func saysSoWhenTheRecordingCouldNotBeFinished() async {
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)
        recorder.stopError = .failed

        await model.startRecording()
        await model.stopRecording()

        #expect(model.capture == .idle)
        #expect(model.recordingProblem == .recordingFailed)
        #expect(model.unsent.isEmpty)
        #expect(transport.requests.count == 1)
    }

    // MARK: Failed uploads

    @Test func aFailedUploadKeepsTheRecordingAndCanBeTriedAgain() async {
        // The file does not get through the first time.
        let transport = FakeTransport(timeline, .noAnswer, stored, created)
        let model = await signedIn(transport)

        await model.startRecording()
        await model.stopRecording()

        #expect(
            model.unsent == [AppModel.Unsent(id: entryID(7), occurredAt: began, isSending: false, problem: .unreachable)])
        #expect(outbox.all().map(\.id) == [entryID(7)])
        #expect(model.entries.map(\.id) == [entryID(1)])

        await model.send(entryID(7))

        #expect(model.unsent.isEmpty)
        #expect(outbox.all().isEmpty)
        #expect(model.entries.map(\.id) == [entryID(7), entryID(1)])
    }

    @Test func aFailureAfterTheFileWasStoredSendsBothAgainUnderTheSameId() async throws {
        let transport = FakeTransport(
            timeline, stored, .reply(status: 500, body: ""), .reply(status: 200, body: ""), created)
        let model = await signedIn(transport)

        await model.startRecording()
        await model.stopRecording()
        // The server's own status is kept, to be shown.
        #expect(model.unsent.map(\.problem) == [.refused(status: 500)])

        await model.send(entryID(7))

        #expect(model.unsent.isEmpty)
        #expect(transport.requests.map(\.httpMethod) == ["GET", "PUT", "POST", "PUT", "POST"])
        // Byte for byte the same request, so the server sees one entry.
        #expect(transport.requests[2].httpBody == transport.requests[4].httpBody)
        #expect(model.entries.map(\.id) == [entryID(7), entryID(1)])
    }

    // MARK: Refusals that trying again cannot fix

    @Test func saysHowLargeARecordingIsWhenTheServerFindsItTooLarge() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 413, body: "")))

        await model.startRecording()
        await model.stopRecording()

        // The test recording is a few bytes: counted as the megabyte it
        // has begun.
        #expect(model.unsent.map(\.problem) == [.tooLarge(megabytes: 1)])
        #expect(outbox.all().map(\.id) == [entryID(7)])
    }

    @Test func aRecordingPastTheLimitIsNotEvenSent() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        // Three megabytes and one byte over.
        try Data(count: Server.largestRecording + 3 * 1_048_576 + 1).write(to: file)
        try outbox.keep(file, id: entryID(2), occurredAt: began)
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        await model.send(entryID(2))

        #expect(model.unsent.map(\.problem) == [.tooLarge(megabytes: 68)])
        #expect(transport.requests.map(\.httpMethod) == ["GET"])
    }

    @Test func saysSoWhenTheServerCannotReadTheFileAsARecording() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 422, body: #"{"error":"not_flac"}"#)))

        await model.startRecording()
        await model.stopRecording()

        #expect(model.unsent.map(\.problem) == [.notARecording])
    }

    @Test func anyOtherRefusalIsShownWithItsStatus() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 422, body: #"{"error":"hash_mismatch"}"#)))

        await model.startRecording()
        await model.stopRecording()

        #expect(model.unsent.map(\.problem) == [.refused(status: 422)])
    }

    // MARK: Discarding

    @Test func discardingARecordingRemovesItFromTheWindowAndTheDisk() async throws {
        try keep(2, at: 100)
        try keep(3, at: 200)
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        model.discard(entryID(2))

        #expect(model.unsent.map(\.id) == [entryID(3)])
        #expect(outbox.all().map(\.id) == [entryID(3)])
        // Nothing was said to the server about it.
        #expect(transport.requests.map(\.httpMethod) == ["GET"])
    }

    @Test func discardingSomethingUnknownDoesNothing() async throws {
        try keep(2)
        let model = await signedIn(FakeTransport(timeline))

        model.discard(entryID(9))

        #expect(model.unsent.map(\.id) == [entryID(2)])
        #expect(outbox.all().map(\.id) == [entryID(2)])
    }

    @Test func aRecordingOnItsWayCannotBeDiscarded() async throws {
        try keep(2)
        let gate = Gate()
        let transport = FakeTransport(
            timeline, .held(gate, status: 201, body: ""),
            .reply(status: 201, body: entryJSON(2, transcription: "waiting", text: nil)))
        let model = await signedIn(transport)

        let sending = Task { await model.send(entryID(2)) }
        await gate.reached()
        model.discard(entryID(2))
        #expect(model.unsent.map(\.id) == [entryID(2)])
        gate.open()
        await sending.value

        // It arrived, as an entry.
        #expect(model.unsent.isEmpty)
        #expect(model.entries.first?.id == entryID(2))
    }

    @Test func recordingsLeftFromLastTimeAreShownAfterSignIn() async throws {
        try keep(2, at: 200)
        try keep(3, at: 100)

        let model = await signedIn(FakeTransport(timeline))

        #expect(model.unsent.map(\.id) == [entryID(3), entryID(2)])
        #expect(model.unsent.allSatisfy { !$0.isSending && $0.problem == nil })
    }

    @Test func recordingsLeftFromLastTimeAreShownAfterTypingTheCodeToo() async throws {
        try keep(2)
        let transport = FakeTransport(.reply(status: 201, body: #"{"token":"t0ken"}"#), timeline)
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions(),
            recorder: recorder, player: player, outbox: outbox)
        await model.start()
        #expect(model.unsent.isEmpty)

        await model.signIn(code: "123456")

        #expect(model.unsent.map(\.id) == [entryID(2)])
    }

    @Test func sendingSomethingUnknownDoesNothing() async {
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        await model.send(entryID(99))

        #expect(transport.requests.count == 1)
    }

    @Test func tryingAgainWhileItIsBeingSentDoesNothing() async throws {
        try keep(2)
        let gate = Gate()
        let transport = FakeTransport(
            timeline, .held(gate, status: 201, body: ""),
            .reply(status: 201, body: entryJSON(2, transcription: "waiting", text: nil)))
        let model = await signedIn(transport)

        let first = Task { await model.send(entryID(2)) }
        await gate.reached()
        #expect(model.unsent.map(\.isSending) == [true])
        await model.send(entryID(2))
        gate.open()
        await first.value

        #expect(transport.requests.map(\.httpMethod) == ["GET", "PUT", "POST"])
        #expect(model.unsent.isEmpty)
    }

    @Test func saysSoWhenTheKeptFileCannotBeRead() async throws {
        try keep(2)
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)
        // The audio vanishes behind the app's back.
        try FileManager.default.removeItem(
            at: directory.appending(path: "\(entryID(2).uuidString.lowercased()).flac"))

        await model.send(entryID(2))

        #expect(model.unsent.map(\.problem) == [.recordingFailed])
        #expect(model.unsent.map(\.isSending) == [false])
        #expect(transport.requests.count == 1)
    }

    @Test func aSessionThatEndedDuringUploadKeepsTheRecordingForLater() async throws {
        let sessions = FakeSessions("kept")
        let transport = FakeTransport(
            timeline, .reply(status: 401, body: ""),
            .reply(status: 201, body: #"{"token":"new"}"#), emptyTimeline)
        let model = await signedIn(transport, sessions: sessions)

        await model.startRecording()
        await model.stopRecording()

        #expect(model.phase == .signedOut)
        #expect(model.unsent.isEmpty)
        #expect(sessions.load() == nil)
        // Still on disk, and offered again once signed in.
        #expect(outbox.all().map(\.id) == [entryID(7)])
        await model.signIn(code: "123456")
        #expect(model.unsent.map(\.id) == [entryID(7)])
    }

    @Test func signingOutWhileSendingStillDeliversButShowsNothing() async throws {
        try keep(2)
        let gate = Gate()
        let transport = FakeTransport(
            timeline, .held(gate, status: 201, body: ""), .reply(status: 204, body: ""),
            .reply(status: 201, body: entryJSON(2, transcription: "waiting", text: nil)))
        let model = await signedIn(transport)

        let sending = Task { await model.send(entryID(2)) }
        await gate.reached()
        await model.signOut()
        gate.open()
        await sending.value

        #expect(model.phase == .signedOut)
        #expect(model.entries.isEmpty)
        #expect(model.selection == nil)
        // The server has it, so it no longer waits on disk.
        #expect(transport.requests.map(\.httpMethod) == ["GET", "PUT", "DELETE", "POST"])
        #expect(outbox.all().isEmpty)
    }

    @Test func aFailureAfterSigningOutChangesNothingOnScreen() async throws {
        try keep(2)
        let gate = Gate()
        let transport = FakeTransport(timeline, .held(gate, status: 500, body: ""), .reply(status: 204, body: ""))
        let model = await signedIn(transport)

        let sending = Task { await model.send(entryID(2)) }
        await gate.reached()
        await model.signOut()
        gate.open()
        await sending.value

        #expect(model.unsent.isEmpty)
        #expect(outbox.all().map(\.id) == [entryID(2)])
    }

    @Test func signingOutStopsARecordingAndWhatIsPlaying() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 204, body: "")))
        await model.startRecording()

        await model.signOut()

        #expect(model.capture == .idle)
        #expect(recorder.cancels == 1)
        #expect(player.stops == 1)
    }

    // MARK: Listening

    private func entry(_ model: AppModel) -> Entry { model.entries[0] }

    @Test func playsTheRecordingOfAnEntry() async throws {
        let gate = Gate()
        player.gates = [gate]
        let transport = FakeTransport(timeline, .reply(status: 200, body: "the audio"))
        let model = await signedIn(transport)

        let playing = Task { await model.play(entry(model)) }
        await gate.reached()

        #expect(model.playing == entryID(1))
        #expect(transport.requests[1].url?.path() == "/blobs/abc")
        #expect(player.played == [Data("the audio".utf8)])

        // It ends by itself.
        gate.open()
        await playing.value
        #expect(model.playing == nil)
        #expect(model.playbackProblem == nil)
    }

    @Test func stoppingEndsThePlayback() async {
        let gate = Gate()
        player.gates = [gate]
        let model = await signedIn(FakeTransport(timeline, .reply(status: 200, body: "the audio")))

        let playing = Task { await model.play(entry(model)) }
        await gate.reached()
        model.stopPlaying()
        await playing.value

        #expect(model.playing == nil)
    }

    @Test func stoppingWhileTheFileIsOnItsWayPlaysNothing() async {
        let gate = Gate()
        let model = await signedIn(FakeTransport(timeline, .held(gate, status: 200, body: "the audio")))

        let playing = Task { await model.play(entry(model)) }
        await gate.reached()
        model.stopPlaying()
        gate.open()
        await playing.value

        #expect(player.played.isEmpty)
        #expect(model.playing == nil)
    }

    @Test func playingAgainReplacesWhatWasPlaying() async {
        let first = Gate()
        let second = Gate()
        player.gates = [first, second]
        let transport = FakeTransport(
            .reply(status: 200, body: pageJSON([entryJSON(2), entryJSON(1)])),
            .reply(status: 200, body: "one"), .reply(status: 200, body: "two"))
        let model = await signedIn(transport)

        let older = Task { await model.play(model.entries[1]) }
        await first.reached()
        let newer = Task { await model.play(model.entries[0]) }
        await second.reached()
        await older.value

        // The first one ending did not clear the second.
        #expect(model.playing == entryID(2))
        #expect(player.played == [Data("one".utf8), Data("two".utf8)])

        second.open()
        await newer.value
        #expect(model.playing == nil)
    }

    @Test func anOlderRequestFailingDoesNotDisturbANewerOne() async {
        let download = Gate()
        let playback = Gate()
        player.gates = [playback]
        let transport = FakeTransport(
            .reply(status: 200, body: pageJSON([entryJSON(2), entryJSON(1)])),
            .held(download, status: 500, body: ""), .reply(status: 200, body: "two"))
        let model = await signedIn(transport)

        let older = Task { await model.play(model.entries[1]) }
        await download.reached()
        let newer = Task { await model.play(model.entries[0]) }
        await playback.reached()
        download.open()
        await older.value

        #expect(model.playing == entryID(2))
        #expect(model.playbackProblem == nil)

        playback.open()
        await newer.value
    }

    @Test func saysSoWhenTheRecordingCannotBeFetched() async {
        let model = await signedIn(FakeTransport(timeline))

        await model.play(entry(model))

        #expect(model.playing == nil)
        #expect(model.playbackProblem == .unreachable)
        #expect(player.played.isEmpty)
    }

    @Test func saysSoWhenTheRecordingCannotBePlayed() async {
        player.isBroken = true
        let model = await signedIn(
            FakeTransport(timeline, .reply(status: 200, body: "not audio"), .reply(status: 200, body: "audio")))

        await model.play(entry(model))

        #expect(model.playing == nil)
        #expect(model.playbackProblem == .playbackFailed)

        // Trying again clears the message.
        player.isBroken = false
        await model.play(entry(model))
        #expect(model.playbackProblem == nil)
    }

    @Test func aSessionThatEndedLeadsToSignInInsteadOfPlaying() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 401, body: "")))

        await model.play(entry(model))

        #expect(model.phase == .signedOut)
        #expect(model.playing == nil)
        #expect(model.playbackProblem == nil)
    }

    @Test func anEntryWithoutARecordingIsNotPlayed() async throws {
        let silent = #"""
            {"id":"\#(entryID(5))","kind":"voice","occurred_at":"2026-12-28T10:00:00Z",
             "recorded_at":"2026-12-28T10:00:01Z","blob":null,"transcript":null,"transcription":null}
            """#
        let transport = FakeTransport(.reply(status: 200, body: pageJSON([silent])))
        let model = await signedIn(transport)

        await model.play(entry(model))

        #expect(transport.requests.count == 1)
        #expect(model.playing == nil)
    }

    @Test func nothingIsPlayedWhileSignedOut() async {
        let transport = FakeTransport(timeline, .reply(status: 204, body: ""))
        let model = await signedIn(transport)
        let kept = entry(model)
        await model.signOut()

        await model.play(kept)

        #expect(transport.requests.count == 2)
        #expect(player.played.isEmpty)
    }
}
