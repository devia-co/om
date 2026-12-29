import Foundation
import Observation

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

    private let server: Server
    private let sessions: any SessionStore
    private var token: String?
    /// Where the next, older page starts. `nil` when everything is loaded.
    private var next: String?

    public init(server: Server, sessions: any SessionStore) {
        self.server = server
        self.sessions = sessions
    }

    public var selectedEntry: Entry? {
        entries.first { $0.id == selection }
    }

    public var canLoadMore: Bool { next != nil }

    /// Some text is still being produced, so the timeline should be read
    /// again in a while.
    public var isWaitingForTranscripts: Bool {
        entries.contains(where: \.isBeingTranscribed)
    }

    /// Six digits, ignoring spaces: worth sending to the server.
    public static func isPlausible(code: String) -> Bool {
        let digits = code.filter { !$0.isWhitespace }
        return digits.count == 6 && digits.allSatisfy { ("0"..."9").contains($0) }
    }

    /// Call once at launch: goes straight to the timeline when a session was
    /// kept from last time.
    public func start() async {
        guard phase == .starting else { return }
        guard let kept = sessions.load() else {
            phase = .signedOut
            return
        }
        token = kept
        phase = .signedIn
        await refresh()
    }

    public func signIn(code: String) async {
        guard !isBusy, Self.isPlausible(code: code) else { return }
        isBusy = true
        signInProblem = nil
        do {
            let new = try await server.signIn(code: code.filter { !$0.isWhitespace })
            sessions.save(new)
            token = new
            phase = .signedIn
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
            let page = try await server.entries(token: token)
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

    public func loadMore() async {
        guard let token, let before = next, !isBusy else { return }
        isBusy = true
        do {
            let page = try await server.entries(token: token, before: before)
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

    private func failed(_ error: ServerError) {
        if error == .notSignedIn {
            forgetSession()
        } else {
            timelineProblem = Self.problem(error)
        }
    }

    private func forgetSession() {
        sessions.clear()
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
        case .notSignedIn, .unexpected: .unexpected
        }
    }
}
