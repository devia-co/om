import CryptoKit
import Foundation
import Testing

@testable import OmCore

let pngPicture = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) + Data("a screenshot".utf8)
let jpegPicture = Data([0xFF, 0xD8, 0xFF, 0xE0]) + Data("a photograph".utf8)

@Suite struct PictureTypeTests {
    @Test func tellsThePicturesTheServerTakesApartByHowTheyBegin() {
        #expect(PictureType.mime(of: jpegPicture) == "image/jpeg")
        #expect(PictureType.mime(of: pngPicture) == "image/png")
        #expect(PictureType.mime(of: Data("RIFF\u{24}\0\0\0WEBPVP8 ".utf8)) == "image/webp")
        for brand in ["heic", "heix", "hevc", "heim", "heis", "mif1"] {
            #expect(PictureType.mime(of: Data("\0\0\0\u{18}ftyp\(brand)\0\0".utf8)) == "image/heic", "\(brand)")
        }
    }

    @Test(arguments: [
        "", "GIF89a and then some more", "fLaC is a recording", "RIFF\u{24}\0\0\0WAVEfmt ",
        // A video in the container HEIC uses.
        "\0\0\0\u{18}ftypisom\0\0", "\0\0\0\u{18}moovheic\0\0",
        // Cut short.
        "RIFF\u{24}\0\0\0WEB", "\0\0\0\u{18}ftyphei",
    ])
    func anythingElseIsNotAPicture(file: String) {
        #expect(PictureType.mime(of: Data(file.utf8)) == nil)
    }

    @Test func aPictureCutShortIsNotOne() {
        #expect(PictureType.mime(of: Data([0xFF, 0xD8])) == nil)
        #expect(PictureType.mime(of: Data([0x89, 0x50, 0x4E, 0x47])) == nil)
    }
}

/// Adding pictures to the log and showing them.
@MainActor
@Suite struct PictureTests {
    private let outbox = Outbox(directory: temporaryOutboxDirectory())
    private let now = Date(timeIntervalSince1970: 1_798_538_400)
    private let taken = Date(timeIntervalSince1970: 1_798_000_000)
    private let pngHash = SHA256.hash(data: pngPicture).map { String(format: "%02x", $0) }.joined()

    private let timeline = FakeTransport.Answer.reply(status: 200, body: pageJSON([entryJSON(1)]))
    private let stored = FakeTransport.Answer.reply(status: 201, body: "")

    private func pictureJSON(_ number: Int, hash: String, mime: String = "image/png") -> String {
        #"""
        {"id":"\#(entryID(number))","kind":"image","occurred_at":"2026-12-29T10:00:00Z",
         "recorded_at":"2026-12-29T10:00:01Z","body":null,"parent_id":null,
         "blob":{"hash":"\#(hash)","mime":"\#(mime)","bytes":20,"duration_ms":null},
         "transcript":null,"transcription":null}
        """#
    }

    private func signedIn(
        _ transport: FakeTransport, ids: [Int] = [7, 8], dateTaken: @escaping (Data) -> Date? = { _ in nil }
    ) async -> AppModel {
        var remaining = ids
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions("kept"),
            recorder: FakeRecorder(), player: FakePlayer(), outbox: outbox,
            now: { now }, newID: { entryID(remaining.removeFirst()) }, dateTaken: dateTaken)
        await model.start()
        return model
    }

    @Test func aPictureIsSentAsItsOwnTypeAndBecomesAnImageEntry() async throws {
        let transport = FakeTransport(
            timeline, stored, .reply(status: 201, body: pictureJSON(7, hash: pngHash)))
        let model = await signedIn(transport)

        await model.addPictures([pngPicture])

        let put = transport.requests[1]
        #expect(put.url?.path() == "/blobs/\(pngHash)")
        #expect(put.value(forHTTPHeaderField: "Content-Type") == "image/png")
        #expect(put.httpBody == pngPicture)
        let sent = try JSONDecoder().decode([String: String].self, from: try #require(transport.requests[2].httpBody))
        #expect(sent["kind"] == "image")
        #expect(sent["blob_hash"] == pngHash)
        // No date in the picture: it happened now.
        #expect(sent["occurred_at"] == "2026-12-29T10:00:00.000Z")
        // It leads the timeline, selected, and can be shown without fetching.
        #expect(model.entries.map(\.id) == [entryID(7), entryID(1)])
        #expect(model.selection == entryID(7))
        #expect(model.entries[0].isPicture)
        #expect(!model.entries[1].isPicture)
        #expect(model.pictures == [pngHash: pngPicture])
        #expect(model.unsent.isEmpty)
        #expect(outbox.all().isEmpty)
        #expect(model.pictureProblem == nil)
    }

    @Test func aPictureThatSaysWhenItWasTakenHappenedThen() async throws {
        let transport = FakeTransport(timeline, stored, .reply(status: 201, body: pictureJSON(7, hash: pngHash)))
        let model = await signedIn(transport, dateTaken: { $0 == pngPicture ? taken : nil })

        await model.addPictures([pngPicture])

        let sent = try JSONDecoder().decode([String: String].self, from: try #require(transport.requests[2].httpBody))
        #expect(sent["occurred_at"] == taken.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true)))
    }

    @Test func severalPicturesAreSentOneAfterTheOtherAndWhatIsNotAPictureIsLeftOut() async {
        let jpegHash = SHA256.hash(data: jpegPicture).map { String(format: "%02x", $0) }.joined()
        let transport = FakeTransport(
            timeline, stored, .reply(status: 201, body: pictureJSON(7, hash: pngHash)),
            stored, .reply(status: 201, body: pictureJSON(8, hash: jpegHash, mime: "image/jpeg")))
        let model = await signedIn(transport)

        await model.addPictures([pngPicture, Data("a text file".utf8), jpegPicture])

        #expect(model.entries.map(\.id) == [entryID(8), entryID(7), entryID(1)])
        #expect(transport.requests.compactMap { $0.value(forHTTPHeaderField: "Content-Type") }
            == ["image/png", "application/json", "image/jpeg", "application/json"])
        #expect(model.pictureProblem == .notAPicture)
    }

    @Test func aPictureThatDoesNotGetThroughWaitsLikeARecordingAndCanBeDiscarded() async {
        let transport = FakeTransport(timeline, .noAnswer)
        let model = await signedIn(transport)

        await model.addPictures([pngPicture])

        #expect(
            model.unsent == [
                AppModel.Unsent(
                    id: entryID(7), occurredAt: now, kind: "image", mime: "image/png", isSending: false,
                    problem: .unreachable)
            ])
        #expect(outbox.all() == [PendingRecording(id: entryID(7), occurredAt: now, kind: "image", mime: "image/png")])

        model.discard(entryID(7))
        #expect(outbox.all().isEmpty)
    }

    @Test func aPictureLeftFromLastTimeIsSentAsAPicture() async throws {
        try outbox.keep(picture: pngPicture, mime: "image/png", id: entryID(3), occurredAt: taken)
        let transport = FakeTransport(timeline, stored, .reply(status: 201, body: pictureJSON(3, hash: pngHash)))
        let model = await signedIn(transport)
        #expect(model.unsent.map(\.kind) == ["image"])

        await model.send(entryID(3))

        #expect(transport.requests[1].value(forHTTPHeaderField: "Content-Type") == "image/png")
        #expect(model.entries.first?.id == entryID(3))
    }

    @Test func saysSoWhenAPictureCannotBeKept() async throws {
        // A file where the folder should be: nothing can be kept in it.
        let blocked = FileManager.default.temporaryDirectory.appending(path: "blocked-\(UUID().uuidString)")
        try Data().write(to: blocked)
        let transport = FakeTransport(timeline)
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions("kept"),
            recorder: FakeRecorder(), player: FakePlayer(), outbox: Outbox(directory: blocked))
        await model.start()

        await model.addPictures([pngPicture])

        #expect(model.pictureProblem == .pictureFailed)
        #expect(model.unsent.isEmpty)
        #expect(transport.requests.count == 1)
    }

    @Test func theWindowCanSayThatAChosenFileCouldNotBeRead() async {
        let model = await signedIn(FakeTransport(timeline, stored, .reply(status: 201, body: pictureJSON(7, hash: pngHash))))

        model.pictureCouldNotBeRead()
        #expect(model.pictureProblem == .pictureFailed)

        // The next attempt starts clean.
        await model.addPictures([pngPicture])
        #expect(model.pictureProblem == nil)
    }

    @Test func picturesAreNotAddedWhileSignedOut() async {
        let transport = FakeTransport()
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions(nil),
            recorder: FakeRecorder(), player: FakePlayer(), outbox: outbox)
        await model.start()

        await model.addPictures([pngPicture])

        #expect(model.unsent.isEmpty)
        #expect(outbox.all().isEmpty)
        #expect(transport.requests.isEmpty)
    }

    // MARK: Showing

    private func timelineWithAPicture() -> FakeTransport.Answer {
        .reply(status: 200, body: pageJSON([pictureJSON(5, hash: pngHash), entryJSON(1)]))
    }

    @Test func aPictureIsFetchedOnceToBeShown() async {
        let transport = FakeTransport(timelineWithAPicture(), .reply(status: 200, body: "the picture"))
        let model = await signedIn(transport)

        await model.loadPicture(of: model.entries[0])
        await model.loadPicture(of: model.entries[0])

        #expect(model.pictures == [pngHash: Data("the picture".utf8)])
        #expect(transport.requests.map(\.url?.path) == ["/entries", "/blobs/\(pngHash)"])
    }

    @Test func aRecordingIsNotFetchedAsAPicture() async {
        let transport = FakeTransport(timelineWithAPicture())
        let model = await signedIn(transport)

        await model.loadPicture(of: model.entries[1])

        #expect(model.pictures.isEmpty)
        #expect(transport.requests.count == 1)
    }

    @Test func aPictureThatCannotBeFetchedIsMarkedAndCanBeAskedForAgain() async {
        let transport = FakeTransport(
            timelineWithAPicture(), .reply(status: 500, body: ""), .reply(status: 200, body: "the picture"))
        let model = await signedIn(transport)

        await model.loadPicture(of: model.entries[0])
        #expect(model.missingPictures == [pngHash])
        #expect(model.pictures.isEmpty)

        await model.loadPicture(of: model.entries[0])
        #expect(model.missingPictures.isEmpty)
        #expect(model.pictures[pngHash] == Data("the picture".utf8))
    }

    @Test func aSessionThatEndedLeadsToSignInInsteadOfAPicture() async {
        let model = await signedIn(FakeTransport(timelineWithAPicture(), .reply(status: 401, body: "")))

        await model.loadPicture(of: model.entries[0])

        #expect(model.phase == .signedOut)
        #expect(model.pictures.isEmpty)
    }

    @Test func aPictureArrivingAfterSigningOutIsNotKept() async {
        let gate = Gate()
        let transport = FakeTransport(
            timelineWithAPicture(), .held(gate, status: 200, body: "the picture"), .reply(status: 204, body: ""))
        let model = await signedIn(transport)
        let picture = model.entries[0]

        let loading = Task { await model.loadPicture(of: picture) }
        await gate.reached()
        await model.signOut()
        gate.open()
        await loading.value

        #expect(model.pictures.isEmpty)
    }

    @Test func signingOutForgetsThePicturesThatWereShown() async {
        let transport = FakeTransport(
            timelineWithAPicture(), .reply(status: 200, body: "the picture"), .reply(status: 204, body: ""))
        let model = await signedIn(transport)
        await model.loadPicture(of: model.entries[0])

        await model.signOut()

        #expect(model.pictures.isEmpty)
        #expect(model.missingPictures.isEmpty)
    }

    @Test func nothingIsFetchedWhileSignedOut() async {
        let transport = FakeTransport(timelineWithAPicture(), .reply(status: 204, body: ""))
        let model = await signedIn(transport)
        let picture = model.entries[0]
        await model.signOut()

        await model.loadPicture(of: picture)

        #expect(transport.requests.count == 2)
        #expect(model.pictures.isEmpty)
    }
}
