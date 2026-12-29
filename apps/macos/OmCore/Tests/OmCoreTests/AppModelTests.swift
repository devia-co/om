import Foundation
import Testing

@testable import OmCore

@MainActor
@Suite struct AppModelTests {
    private func model(_ transport: FakeTransport, sessions: FakeSessions = FakeSessions()) -> AppModel {
        AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: sessions,
            recorder: FakeRecorder(), player: FakePlayer(), outbox: temporaryOutbox())
    }

    private let signedIn = FakeTransport.Answer.reply(status: 201, body: #"{"token":"t0ken"}"#)

    private func page(_ numbers: [Int], next: String? = nil) -> FakeTransport.Answer {
        .reply(status: 200, body: pageJSON(numbers.map { entryJSON($0) }, next: next))
    }

    // MARK: Starting

    @Test func startsSignedOutWithoutAKeptSession() async {
        let transport = FakeTransport()
        let model = model(transport)
        #expect(model.phase == .starting)

        await model.start()

        #expect(model.phase == .signedOut)
        #expect(transport.requests.isEmpty)
    }

    @Test func startsOnTheTimelineWithAKeptSession() async {
        let transport = FakeTransport(page([2, 1]))
        let model = model(transport, sessions: FakeSessions("kept"))

        await model.start()

        #expect(model.phase == .signedIn)
        #expect(model.entries.map(\.id) == [entryID(2), entryID(1)])
        #expect(transport.requests.first?.value(forHTTPHeaderField: "Authorization") == "Bearer kept")
    }

    @Test func startingTwiceDoesNothingTheSecondTime() async {
        let transport = FakeTransport(page([1]))
        let model = model(transport, sessions: FakeSessions("kept"))

        await model.start()
        await model.start()

        #expect(transport.requests.count == 1)
    }

    @Test func aKeptSessionTheServerNoLongerKnowsLeadsToSignIn() async {
        let sessions = FakeSessions("expired")
        let model = model(FakeTransport(.reply(status: 401, body: "")), sessions: sessions)

        await model.start()

        #expect(model.phase == .signedOut)
        #expect(sessions.load() == nil)
        #expect(model.timelineProblem == nil)
    }

    // MARK: Signing in

    @Test(arguments: [("123456", true), ("123 456", true), ("12345", false), ("1234567", false), ("12345a", false), ("", false), ("１２３４５６", false)])
    func knowsWhatASixDigitCodeLooksLike(code: String, plausible: Bool) {
        #expect(AppModel.isPlausible(code: code) == plausible)
    }

    @Test func signingInKeepsTheSessionAndShowsTheTimeline() async {
        let transport = FakeTransport(signedIn, page([1]))
        let sessions = FakeSessions()
        let model = model(transport, sessions: sessions)
        await model.start()

        await model.signIn(code: "123 456")

        #expect(model.phase == .signedIn)
        #expect(model.signInProblem == nil)
        #expect(!model.isBusy)
        #expect(sessions.load() == "t0ken")
        #expect(model.entries.map(\.id) == [entryID(1)])
        #expect(String(decoding: transport.requests[0].httpBody ?? Data(), as: UTF8.self) == #"{"code":"123456"}"#)
        #expect(transport.requests[1].value(forHTTPHeaderField: "Authorization") == "Bearer t0ken")
    }

    @Test func aCodeThatIsNotSixDigitsIsNotSent() async {
        let transport = FakeTransport()
        let model = model(transport)
        await model.start()

        await model.signIn(code: "12")

        #expect(transport.requests.isEmpty)
        #expect(model.phase == .signedOut)
    }

    @Test(arguments: [
        (401, #"{"error":"wrong_code"}"#, AppModel.Problem.wrongCode),
        (429, #"{"error":"locked","retry_after_seconds":3600}"#, .locked(minutes: 60)),
        (429, #"{"error":"locked","retry_after_seconds":61}"#, .locked(minutes: 2)),
        (429, #"{"error":"locked","retry_after_seconds":0}"#, .locked(minutes: 1)),
        (500, "", .unexpected),
    ])
    func saysWhySigningInFailed(status: Int, body: String, expected: AppModel.Problem) async {
        let sessions = FakeSessions()
        let model = model(FakeTransport(.reply(status: status, body: body)), sessions: sessions)
        await model.start()

        await model.signIn(code: "123456")

        #expect(model.signInProblem == expected)
        #expect(model.phase == .signedOut)
        #expect(!model.isBusy)
        #expect(sessions.load() == nil)
    }

    @Test func saysWhenTheServerCannotBeReachedAndForgetsItOnTheNextTry() async {
        let model = model(FakeTransport(.noAnswer, signedIn, page([])))
        await model.start()

        await model.signIn(code: "123456")
        #expect(model.signInProblem == .unreachable)

        await model.signIn(code: "123456")
        #expect(model.signInProblem == nil)
        #expect(model.phase == .signedIn)
    }

    // MARK: The timeline

    @Test func refreshingDoesNothingWhenSignedOut() async {
        let transport = FakeTransport()
        let model = model(transport)
        await model.start()

        await model.refresh()
        await model.loadMore()
        await model.signOut()

        #expect(transport.requests.isEmpty)
    }

    @Test func loadsOlderPagesAndStopsAtTheLast() async {
        let transport = FakeTransport(page([4, 3], next: "c1"), page([3, 2, 1]))
        let model = model(transport, sessions: FakeSessions("kept"))
        await model.start()
        #expect(model.canLoadMore)

        await model.loadMore()

        #expect(model.entries.map(\.id) == [4, 3, 2, 1].map(entryID))
        #expect(!model.canLoadMore)
        #expect(!model.isBusy)
        #expect(transport.requests[1].url?.query() == "before=c1")

        await model.loadMore()
        #expect(transport.requests.count == 2)
    }

    @Test func refreshingBringsNewEntriesAndKeepsOlderPagesAndTheirCursor() async {
        let transport = FakeTransport(page([2, 1], next: "c1"), page([0], next: "c2"), page([3, 2], next: "ignored"), page([]))
        let model = model(transport, sessions: FakeSessions("kept"))
        await model.start()
        await model.loadMore()

        await model.refresh()

        #expect(model.entries.map(\.id) == [3, 2, 1, 0].map(entryID))
        await model.loadMore()
        #expect(transport.requests[3].url?.query() == "before=c2")
    }

    @Test func refreshingShowsATranscriptOnceItIsReady() async {
        let waiting = FakeTransport.Answer.reply(
            status: 200, body: pageJSON([entryJSON(1, transcription: "waiting", text: nil)]))
        let model = model(FakeTransport(waiting, page([1])), sessions: FakeSessions("kept"))
        await model.start()
        #expect(model.isWaitingForTranscripts)
        #expect(model.entries.first?.transcript == nil)

        await model.refresh()

        #expect(!model.isWaitingForTranscripts)
        #expect(model.entries.first?.transcript?.text == "Hello")
        #expect(!model.canLoadMore)
    }

    @Test func aFailedRefreshKeepsWhatIsOnScreenAndSaysSoUntilTheNextSuccess() async {
        let transport = FakeTransport(page([1], next: "c1"), .noAnswer, .reply(status: 500, body: ""), .noAnswer, page([1]))
        let model = model(transport, sessions: FakeSessions("kept"))
        await model.start()

        await model.refresh()
        #expect(model.timelineProblem == .unreachable)
        #expect(model.entries.count == 1)

        await model.refresh()
        #expect(model.timelineProblem == .unexpected)

        await model.loadMore()
        #expect(model.timelineProblem == .unreachable)
        #expect(!model.isBusy)
        #expect(model.canLoadMore)

        await model.refresh()
        #expect(model.timelineProblem == nil)
    }

    @Test func loadingMoreClearsAnEarlierProblem() async {
        let transport = FakeTransport(page([2], next: "c1"), .noAnswer, page([1]))
        let model = model(transport, sessions: FakeSessions("kept"))
        await model.start()
        await model.refresh()
        #expect(model.timelineProblem == .unreachable)

        await model.loadMore()

        #expect(model.timelineProblem == nil)
    }

    @Test func selectingAnEntryGivesItsDetail() async {
        let model = model(FakeTransport(page([2, 1])), sessions: FakeSessions("kept"))
        await model.start()
        #expect(model.selectedEntry == nil)

        model.selection = entryID(1)

        #expect(model.selectedEntry?.id == entryID(1))
    }

    // MARK: Signing out

    @Test func signingOutEndsTheSessionEverywhereAndEmptiesTheWindow() async {
        let transport = FakeTransport(page([1], next: "c1"), .reply(status: 204, body: ""))
        let sessions = FakeSessions("kept")
        let model = model(transport, sessions: sessions)
        await model.start()
        model.selection = entryID(1)

        await model.signOut()

        #expect(transport.requests[1].httpMethod == "DELETE")
        #expect(transport.requests[1].value(forHTTPHeaderField: "Authorization") == "Bearer kept")
        #expect(model.phase == .signedOut)
        #expect(sessions.load() == nil)
        #expect(model.entries.isEmpty)
        #expect(model.selection == nil)
        #expect(!model.canLoadMore)
    }

    @Test func signingOutWorksHereEvenWhenTheServerCannotBeReached() async {
        let sessions = FakeSessions("kept")
        let model = model(FakeTransport(page([1]), .noAnswer), sessions: sessions)
        await model.start()

        await model.signOut()

        #expect(model.phase == .signedOut)
        #expect(sessions.load() == nil)
    }

    @Test func aSessionThatEndsWhileLoadingMoreLeadsToSignIn() async {
        let model = model(FakeTransport(page([1], next: "c1"), .reply(status: 401, body: "")), sessions: FakeSessions("kept"))
        await model.start()

        await model.loadMore()

        #expect(model.phase == .signedOut)
        #expect(!model.isBusy)
    }
}
