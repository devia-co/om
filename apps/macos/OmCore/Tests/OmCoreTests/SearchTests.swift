import Foundation
import Testing

@testable import OmCore

/// Searching the timeline.
@MainActor
@Suite struct SearchTests {
    private let recorder = FakeRecorder()
    private let outbox = temporaryOutbox()

    private func page(_ numbers: [Int], next: String? = nil) -> FakeTransport.Answer {
        .reply(status: 200, body: pageJSON(numbers.map { entryJSON($0) }, next: next))
    }

    /// Signed in, showing whatever the first answer holds.
    private func signedIn(_ transport: FakeTransport) async -> AppModel {
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions("kept"),
            recorder: recorder, player: FakePlayer(), outbox: outbox, newID: { entryID(7) })
        await model.start()
        return model
    }

    private func query(_ request: URLRequest) -> String? {
        request.url?.query(percentEncoded: false)
    }

    @Test func theServerIsAskedForTheWords() async throws {
        let transport = FakeTransport(page([]), page([]))
        let server = Server(baseURL: serverURL, transport: transport)

        _ = try await server.entries(token: "t", search: "olá mundo & co")
        _ = try await server.entries(token: "t", before: "cursor", search: "coffee")

        #expect(transport.requests[0].url?.absoluteString == "http://server.test/entries?q=ol%C3%A1%20mundo%20%26%20co")
        #expect(transport.requests[1].url?.absoluteString == "http://server.test/entries?before=cursor&q=coffee")
    }

    @Test func searchingShowsOnlyWhatMatchesAndForgetsOlderPages() async {
        let transport = FakeTransport(page([3, 2], next: "older"), page([1]))
        let model = await signedIn(transport)
        #expect(!model.isSearching)
        #expect(model.canLoadMore)
        model.selection = entryID(3)

        model.searchText = "  coffee "
        await model.applySearch()

        #expect(query(transport.requests[1]) == "q=coffee")
        #expect(model.isSearching)
        #expect(model.entries.map(\.id) == [entryID(1)])
        #expect(!model.canLoadMore)
        // What was selected is no longer on screen.
        #expect(model.selection == nil)
    }

    @Test func aSelectedEntryStaysSelectedWhenItMatches() async {
        let model = await signedIn(FakeTransport(page([2, 1]), page([1])))
        model.selection = entryID(1)

        model.searchText = "coffee"
        await model.applySearch()

        #expect(model.selection == entryID(1))
    }

    @Test func theSameSearchIsNotAskedTwice() async {
        let transport = FakeTransport(page([2, 1]), page([1]))
        let model = await signedIn(transport)

        // Nothing typed: nothing to do.
        await model.applySearch()
        #expect(transport.requests.count == 1)

        model.searchText = "coffee"
        await model.applySearch()
        model.searchText = "coffee  "
        await model.applySearch()

        #expect(transport.requests.count == 2)
    }

    @Test func refreshingAndLoadingMoreStayWithinTheSearch() async {
        let transport = FakeTransport(page([9]), page([3, 2], next: "older"), page([3, 2], next: "older"), page([1]))
        let model = await signedIn(transport)
        model.searchText = "coffee"
        await model.applySearch()

        await model.refresh()
        await model.loadMore()

        #expect(query(transport.requests[2]) == "q=coffee")
        #expect(query(transport.requests[3]) == "before=older&q=coffee")
        #expect(model.entries.map(\.id) == [entryID(3), entryID(2), entryID(1)])
    }

    @Test func emptyingTheFieldBringsTheWholeTimelineBack() async {
        let transport = FakeTransport(page([2, 1]), page([1]), page([2, 1], next: "older"))
        let model = await signedIn(transport)
        model.searchText = "coffee"
        await model.applySearch()

        model.searchText = ""
        await model.applySearch()

        #expect(query(transport.requests[2]) == nil)
        #expect(!model.isSearching)
        #expect(model.entries.map(\.id) == [entryID(2), entryID(1)])
        #expect(model.canLoadMore)
    }

    @Test func aSearchThatFailsSaysSoKeepsTheListAndCanBeTriedAgain() async {
        let transport = FakeTransport(page([2, 1]), .noAnswer, page([1]))
        let model = await signedIn(transport)
        model.searchText = "coffee"

        await model.applySearch()

        #expect(model.timelineProblem == .unreachable)
        #expect(model.entries.map(\.id) == [entryID(2), entryID(1)])
        #expect(!model.isSearching)

        await model.applySearch()

        #expect(model.timelineProblem == nil)
        #expect(model.entries.map(\.id) == [entryID(1)])
    }

    @Test func anAnswerToWhatIsNoLongerTypedIsIgnored() async {
        let gate = Gate()
        let transport = FakeTransport(
            page([2, 1]), .held(gate, status: 200, body: pageJSON([entryJSON(9)])), page([1]))
        let model = await signedIn(transport)

        model.searchText = "cof"
        let early = Task { await model.applySearch() }
        await gate.reached()
        model.searchText = "coffee"
        let late = Task { await model.applySearch() }
        await late.value
        gate.open()
        await early.value

        // The slower answer, to "cof", did not replace the one to "coffee".
        #expect(model.entries.map(\.id) == [entryID(1)])
        #expect(query(transport.requests[2]) == "q=coffee")
    }

    @Test func aSessionThatEndedLeadsToSignIn() async {
        let model = await signedIn(FakeTransport(page([1]), .reply(status: 401, body: "")))
        model.searchText = "coffee"

        await model.applySearch()

        #expect(model.phase == .signedOut)
        #expect(model.searchText.isEmpty)
        #expect(!model.isSearching)
    }

    @Test func nothingIsSearchedWhileSignedOut() async {
        let transport = FakeTransport()
        let model = AppModel(
            server: Server(baseURL: serverURL, transport: transport), sessions: FakeSessions(),
            recorder: recorder, player: FakePlayer(), outbox: outbox)
        await model.start()
        model.searchText = "coffee"

        await model.applySearch()

        #expect(transport.requests.isEmpty)
    }

    @Test func signingOutForgetsTheSearch() async {
        let transport = FakeTransport(
            page([2, 1]), page([1]), .reply(status: 204, body: ""),
            .reply(status: 201, body: #"{"token":"new"}"#), page([2, 1]))
        let model = await signedIn(transport)
        model.searchText = "coffee"
        await model.applySearch()

        await model.signOut()
        await model.signIn(code: "123456")

        #expect(model.searchText.isEmpty)
        #expect(query(transport.requests[4]) == nil)
        #expect(model.entries.map(\.id) == [entryID(2), entryID(1)])
    }

    @Test func aNoteRecordedDuringASearchBringsTheWholeTimelineBack() async {
        let transport = FakeTransport(
            page([2, 1]), page([1]),
            .reply(status: 201, body: ""),
            .reply(status: 201, body: entryJSON(7, transcription: "waiting", text: nil)),
            .reply(
                status: 200,
                body: pageJSON([entryJSON(7, transcription: "waiting", text: nil), entryJSON(2), entryJSON(1)])))
        let model = await signedIn(transport)
        model.searchText = "coffee"
        await model.applySearch()

        await model.startRecording()
        await model.stopRecording()

        // The new note would not match "coffee"; it is shown all the same.
        #expect(model.searchText.isEmpty)
        #expect(!model.isSearching)
        #expect(query(transport.requests[4]) == nil)
        #expect(model.entries.map(\.id) == [entryID(7), entryID(2), entryID(1)])
        #expect(model.selection == entryID(7))
    }
}
