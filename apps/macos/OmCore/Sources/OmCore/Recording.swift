import Foundation

/// Why a recording could not be made.
public enum RecorderError: Error, Equatable, Sendable {
    /// The person, or the Mac's settings, said no to the microphone.
    case microphoneRefused
    /// Anything else: no input device, or the file could not be written.
    case failed
}

/// Captures a voice note. The microphone in the app; a prepared file in tests,
/// which cannot be given a microphone.
@MainActor
public protocol Recorder {
    /// Starts capturing, asking for the microphone the first time.
    func start() async throws(RecorderError)
    /// Stops and hands over the finished FLAC file. The caller moves it.
    func stop() async throws(RecorderError) -> URL
    /// Stops and throws away what was captured. Harmless when not recording.
    func cancel()
    /// How loud the input is right now, from 0 to 1.
    var level: Double { get }
}

/// Plays a recording through the speakers.
@MainActor
public protocol Player {
    /// Returns when the recording has played to its end, or was stopped.
    func play(_ audio: Data) async throws
    /// Harmless when nothing is playing.
    func stop()
}
