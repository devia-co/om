import Foundation
import Testing

@testable import OmCore

/// Typed notes, and annotations of an entry by text or by voice.
@MainActor
@Suite struct AnnotationTests {
    private let recorder = FakeRecorder()
    private let outbox = Outbox(directory: temporaryOutboxDirectory())
    private let now = Date(timeIntervalSince1970: 1_798_538_400)

    private let timeline = FakeTransport.Answer.reply(status: 200, body: pageJSON([entryJSON(2), entryJSON(1)]))
    private let stored = FakeTransport.Answer.reply(status: 201, body: "")

    private func noteJSON(_ number: Int, _ text: String, about parent: Int? = nil, at time: String = "2026-12-29T10:00:00Z")
        -> String
    {
        let parentID = parent.map { "\"\(entryID($0))\"" } ?? "null"
        return #"""
            {"id":"\#(entryID(number))","kind":"text","occurred_at":"\#(time)","recorded_at":"\#(time)",
             "body":"\#(text)","parent_id":\#(parentID),"blob":null,"transcript":null,"transcription":null}
            """#
    }

    private func spokenJSON(_ number: Int, about parent: Int) -> String {
        #"""
        {"id":"\#(entryID(number))","kind":"voice","occurred_at":"2026-12-29T10:00:00Z",
         "recorded_at":"2026-12-29T10:00:01Z","body":null,"parent_id":"\#(entryID(parent))",
         "blob":{"hash":"abc","mime":"audio/flac","bytes":10,"duration_ms":4030},
         "transcript":null,"transcription":"waiting"}
        """#
    }

    private func signedIn(_ transport: FakeTransport, ids: [Int] = [7, 8], session: String? = "kept") async -> AppModel {
        var remaining = ids
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions(session),
            recorder: recorder, player: FakePlayer(), outbox: outbox,
            now: { now }, newID: { entryID(remaining.removeFirst()) })
        await model.start()
        return model
    }

    private func sent(_ request: URLRequest) throws -> [String: String] {
        try JSONDecoder().decode([String: String].self, from: try #require(request.httpBody))
    }

    // MARK: Typed notes

    @Test func typedTextBecomesAnEntryOfItsOwn() async throws {
        let transport = FakeTransport(timeline, .reply(status: 201, body: noteJSON(7, "Call the landlord.")))
        let model = await signedIn(transport)

        let saved = await model.addNote("  Call the landlord.\n")

        #expect(saved)
        #expect(
            try sent(transport.requests[1]) == [
                "id": entryID(7).uuidString.lowercased(), "kind": "text",
                "occurred_at": "2026-12-29T10:00:00.000Z", "body": "Call the landlord.",
            ])
        #expect(model.entries.map(\.id) == [entryID(7), entryID(2), entryID(1)])
        #expect(model.entries[0].isText)
        #expect(!model.entries[1].isText)
        #expect(model.entries[0].body == "Call the landlord.")
        #expect(model.selection == entryID(7))
        #expect(model.noteProblem == nil)
    }

    @Test(arguments: ["", "   ", "\n\t "])
    func nothingTypedIsNotSaved(text: String) async {
        let transport = FakeTransport(timeline)
        let model = await signedIn(transport)

        #expect(await model.addNote(text) == false)
        #expect(transport.requests.count == 1)
    }

    @Test func nothingIsSavedWhileSignedOut() async {
        let transport = FakeTransport()
        let model = await signedIn(transport, session: nil)

        #expect(await model.addNote("Hello") == false)
        #expect(transport.requests.isEmpty)
    }

    // MARK: Annotations

    @Test func aNoteAboutAnEntryNamesItAndLeavesItOnScreen() async throws {
        let transport = FakeTransport(
            timeline, .reply(status: 201, body: noteJSON(7, "The error shows after login.", about: 1)),
            .reply(status: 201, body: noteJSON(8, "Fixed on Tuesday.", about: 1, at: "2026-12-29T11:00:00Z")))
        let model = await signedIn(transport)
        let first = model.entries[1]
        model.selection = first.id

        #expect(await model.addNote("The error shows after login.", about: first.id))
        #expect(await model.addNote("Fixed on Tuesday.", about: first.id))

        #expect(try sent(transport.requests[1])["parent_id"] == entryID(1).uuidString.lowercased())
        // Each is a fact of its own in the timeline, newest first.
        #expect(model.entries.map(\.id) == [entryID(8), entryID(7), entryID(2), entryID(1)])
        // The entry they are about stays on screen, with them under it, oldest first.
        #expect(model.selection == entryID(1))
        #expect(model.annotations(of: first).map(\.id) == [entryID(7), entryID(8)])
        #expect(model.annotations(of: model.entries[2]).isEmpty)
    }

    @Test func anAnnotationOfAnEntryThatIsNotLoadedIsSelectedItself() async {
        let transport = FakeTransport(timeline, .reply(status: 201, body: noteJSON(7, "About an old one.", about: 99)))
        let model = await signedIn(transport)

        #expect(await model.addNote("About an old one.", about: entryID(99)))

        #expect(model.selection == entryID(7))
    }

    @Test func aNoteThatFailsSaysWhyAndTryingAgainIsTheSameEntry() async throws {
        let transport = FakeTransport(
            timeline, .noAnswer, .reply(status: 200, body: noteJSON(7, "Keep this.", about: 1)))
        let model = await signedIn(transport)

        #expect(await model.addNote("Keep this.", about: entryID(1)) == false)
        #expect(model.noteProblem == .unreachable)
        #expect(model.entries.count == 2)

        #expect(await model.addNote("Keep this.", about: entryID(1)))
        #expect(model.noteProblem == nil)
        // The same request both times, so the server cannot make two of it.
        #expect(transport.requests[1].httpBody == transport.requests[2].httpBody)
        #expect(model.entries.count == 3)
    }

    @Test func otherWordsAfterAFailureAreAnotherEntry() async throws {
        let transport = FakeTransport(
            timeline, .noAnswer, .reply(status: 201, body: noteJSON(8, "Something else.")),
            .reply(status: 201, body: noteJSON(9, "Something else.")))
        let model = await signedIn(transport, ids: [7, 8, 9])

        #expect(await model.addNote("First try.") == false)
        #expect(await model.addNote("Something else."))
        // And once saved, the same words again are a new note.
        #expect(await model.addNote("Something else."))

        #expect(try sent(transport.requests[1])["id"] == entryID(7).uuidString.lowercased())
        #expect(try sent(transport.requests[2])["id"] == entryID(8).uuidString.lowercased())
        #expect(try sent(transport.requests[3])["id"] == entryID(9).uuidString.lowercased())
    }

    @Test func aSessionThatEndedLeadsToSignIn() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 401, body: "")))

        #expect(await model.addNote("Hello") == false)

        #expect(model.phase == .signedOut)
        #expect(model.noteProblem == nil)
    }

    @Test func aNoteSavedAfterSigningOutIsNotShown() async {
        let gate = Gate()
        let transport = FakeTransport(
            timeline, .held(gate, status: 201, body: noteJSON(7, "Late.")), .reply(status: 204, body: ""))
        let model = await signedIn(transport)

        let saving = Task { await model.addNote("Late.") }
        await gate.reached()
        await model.signOut()
        gate.open()

        #expect(await saving.value == false)
        #expect(model.entries.isEmpty)
    }

    // MARK: Spoken annotations

    @Test func aRecordingAboutAnEntryIsSentAsItsAnnotation() async throws {
        let transport = FakeTransport(timeline, stored, .reply(status: 201, body: spokenJSON(7, about: 1)))
        let model = await signedIn(transport)
        model.selection = entryID(1)

        await model.startRecording(about: entryID(1))
        #expect(model.recordingAbout == entryID(1))
        await model.stopRecording()

        #expect(model.recordingAbout == nil)
        let entry = try sent(transport.requests[2])
        #expect(entry["kind"] == "voice")
        #expect(entry["parent_id"] == entryID(1).uuidString.lowercased())
        #expect(model.selection == entryID(1))
        #expect(model.annotations(of: model.entries[2]).map(\.id) == [entryID(7)])
    }

    @Test func aSpokenAnnotationThatDoesNotGetThroughStillKnowsWhatItIsAbout() async throws {
        let transport = FakeTransport(timeline, .noAnswer)
        let model = await signedIn(transport)

        await model.startRecording(about: entryID(1))
        await model.stopRecording()

        #expect(model.unsent.map(\.parentID) == [entryID(1)])
        // Also after the app is closed and opened again.
        #expect(outbox.all().map(\.parentID) == [entryID(1)])
        let again = FakeTransport(timeline, stored, .reply(status: 201, body: spokenJSON(7, about: 1)))
        let reopened = await signedIn(again)
        #expect(reopened.unsent.map(\.parentID) == [entryID(1)])
        await reopened.send(entryID(7))
        #expect(try sent(again.requests[2])["parent_id"] == entryID(1).uuidString.lowercased())
    }

    @Test func anOrdinaryRecordingIsAboutNothing() async throws {
        let transport = FakeTransport(timeline, stored, .reply(status: 201, body: entryJSON(7, transcription: "waiting", text: nil)))
        let model = await signedIn(transport)

        await model.startRecording()
        await model.stopRecording()

        #expect(try sent(transport.requests[2])["parent_id"] == nil)
        #expect(model.selection == entryID(7))
    }

    @Test func cancellingOrFailingToStartForgetsWhatTheRecordingWasAbout() async {
        let model = await signedIn(FakeTransport(timeline))

        await model.startRecording(about: entryID(1))
        model.cancelRecording()
        #expect(model.recordingAbout == nil)

        recorder.startError = .microphoneRefused
        await model.startRecording(about: entryID(1))
        #expect(model.recordingAbout == nil)
    }

    @Test func signingOutForgetsWhatTheRecordingWasAbout() async {
        let model = await signedIn(FakeTransport(timeline, .reply(status: 204, body: "")))
        await model.startRecording(about: entryID(1))

        await model.signOut()

        #expect(model.recordingAbout == nil)
    }
}
