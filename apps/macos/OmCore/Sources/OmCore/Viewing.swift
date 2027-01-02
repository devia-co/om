import Foundation
import Observation
import OmRust

/// A video being played, as a window sees it: how long it is, where it is,
/// and the stretch the person has marked for a note to be about. The page
/// in the web view does the playing; what it says and what it is asked are
/// the shared core's (ADR 0065).
@MainActor
@Observable
public final class Viewing {
    /// How long the video is, once the player is ready.
    public private(set) var lengthMs: UInt32?
    public private(set) var atMs: UInt32 = 0
    public private(set) var isPlaying = false
    /// It will not play here.
    public private(set) var isRefused = false
    /// Whether the video's captions are shown. They are not until asked.
    public private(set) var showsCaptions = false
    /// Where the marked stretch starts and ends, once marked.
    public private(set) var fromMs: UInt32?
    public private(set) var toMs: UInt32?
    /// Hands the page words to run. The web view sets it.
    @ObservationIgnored public var run: (String) -> Void = { _ in }

    public init() {}

    /// The marked stretch.
    public var marked: Stretch? {
        fromMs.map { Stretch(fromMs: $0, toMs: toMs) }
    }

    /// Whether an end can be marked here: after a start.
    public var canMarkEnd: Bool {
        fromMs.map { atMs > $0 } ?? false
    }

    /// Where it is and how long it is: `0:05 / 2:00`.
    public var clockText: String {
        "\(OmRust.clock(ms: atMs)) / \(OmRust.clock(ms: lengthMs ?? 0))"
    }

    /// Takes what the page said.
    public func heard(_ message: String) {
        switch OmRust.playerSaid(message: message) {
        case .ready(let length): lengthMs = length
        case .at(let at, let playing):
            atMs = at
            isPlaying = playing
        case .refused: isRefused = true
        case nil: break
        }
    }

    public func toggle() {
        run(OmRust.playerAsk(ask: isPlaying ? .pause : .play))
    }

    /// Shows the captions, or stops showing them.
    public func toggleCaptions() {
        showsCaptions.toggle()
        run(OmRust.playerAsk(ask: .captions(shown: showsCaptions)))
    }

    public func seek(to ms: UInt32) {
        run(OmRust.playerAsk(ask: .seek(toMs: ms)))
    }

    /// Goes back (less than nothing) or on by so many seconds from where
    /// it is. The player stops at the start and at the end.
    public func skip(bySeconds seconds: Int32) {
        run(OmRust.playerAsk(ask: .skip(byMs: seconds * 1000)))
    }

    /// A stretch starts here. An end before it no longer holds.
    public func markStart() {
        fromMs = atMs
        if let end = toMs, end <= atMs { toMs = nil }
    }

    /// A stretch ends here, if it started earlier.
    public func markEnd() {
        if canMarkEnd { toMs = atMs }
    }

    public func clearMarks() {
        fromMs = nil
        toMs = nil
    }

    /// Goes to a stretch and plays it.
    public func go(to stretch: Stretch) {
        seek(to: stretch.fromMs)
        run(OmRust.playerAsk(ask: .play))
    }
}
