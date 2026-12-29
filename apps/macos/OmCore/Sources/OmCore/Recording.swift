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

/// A recording that has not reached the server yet.
public struct PendingRecording: Identifiable, Equatable, Sendable {
    /// The id its entry will have. Chosen here, so that sending it twice
    /// cannot create two entries.
    public let id: UUID
    /// When the recording began.
    public let occurredAt: Date
}

/// Recordings waiting on disk to be sent. A recording stays here until the
/// server has confirmed its entry, so a failed upload never loses audio.
///
/// This is not an offline queue: nothing here is sent by itself.
public struct Outbox: Sendable {
    private let directory: URL

    public init(directory: URL) {
        self.directory = directory
    }

    private struct Note: Codable {
        let occurredAt: Date
    }

    private func audioURL(_ id: UUID) -> URL {
        directory.appending(path: "\(id.uuidString.lowercased()).flac")
    }

    private func noteURL(_ id: UUID) -> URL {
        directory.appending(path: "\(id.uuidString.lowercased()).json")
    }

    /// Takes over a finished recording, moving its file here.
    public func keep(_ file: URL, id: UUID, occurredAt: Date) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try FileManager.default.moveItem(at: file, to: audioURL(id))
        // Written last and in one step: a recording counts as kept only once
        // its note exists.
        try JSONEncoder().encode(Note(occurredAt: occurredAt)).write(to: noteURL(id), options: .atomic)
    }

    /// Everything waiting, oldest first.
    public func all() -> [PendingRecording] {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        return
            files
            .filter { $0.pathExtension == "json" }
            .compactMap { file -> PendingRecording? in
                guard
                    let id = UUID(uuidString: file.deletingPathExtension().lastPathComponent),
                    let note = try? JSONDecoder().decode(Note.self, from: Data(contentsOf: file)),
                    FileManager.default.fileExists(atPath: audioURL(id).path)
                else { return nil }
                return PendingRecording(id: id, occurredAt: note.occurredAt)
            }
            .sorted { $0.occurredAt < $1.occurredAt }
    }

    public func audio(of id: UUID) throws -> Data {
        try Data(contentsOf: audioURL(id))
    }

    /// Forgets a recording, once the server has it.
    public func remove(_ id: UUID) {
        try? FileManager.default.removeItem(at: noteURL(id))
        try? FileManager.default.removeItem(at: audioURL(id))
    }
}
