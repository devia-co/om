import Foundation

/// Why a recording could not be made.
public enum RecorderError: Error, Equatable, Sendable {
    /// The person, or the Mac's settings, said no to the microphone.
    case microphoneRefused
    /// Anything else: no input device, or nothing was heard.
    case failed
}

/// How the microphone hands over what it hears: this many samples a second,
/// one channel, 16 bits each (ADR 0012).
public let microphoneSampleRate: UInt32 = 48_000

/// Listens. The microphone in the app; a prepared file in tests, which
/// cannot be given a microphone. The shared core makes the recording out of
/// what is heard (ADR 0048).
@MainActor
public protocol Microphone {
    /// Starts listening, asking for the microphone the first time. What is
    /// heard goes to `heard` a piece at a time, from a thread of its own.
    func start(heard: @escaping @Sendable ([Int16]) -> Void) async throws(RecorderError)
    /// Stops listening. Harmless when not listening.
    func stop()
}

/// Plays a recording through the speakers.
@MainActor
public protocol Player {
    /// Returns when the recording has played to its end, or was stopped.
    func play(_ audio: Data) async throws
    /// Harmless when nothing is playing.
    func stop()
}
