import Foundation
import Testing

@testable import OmCore

@Suite struct OutboxTests {
    private let directory = FileManager.default.temporaryDirectory.appending(path: "outbox-\(UUID().uuidString)")

    private func recording(_ contents: String = "audio") throws -> URL {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")
        try Data(contents.utf8).write(to: file)
        return file
    }

    @Test func keepsARecordingUntilItIsRemoved() throws {
        let outbox = Outbox(directory: directory)
        let file = try recording("the audio")
        // A moment with a fraction of a second, which must come back exactly.
        let moment = Date(timeIntervalSince1970: 1_798_538_400.123)

        try outbox.keep(file, id: entryID(1), occurredAt: moment)

        #expect(outbox.all() == [PendingRecording(id: entryID(1), occurredAt: moment)])
        #expect(try outbox.contents(of: entryID(1)) == Data("the audio".utf8))
        // Moved, not copied: the recorder's file is gone.
        #expect(!FileManager.default.fileExists(atPath: file.path))

        outbox.remove(entryID(1))

        #expect(outbox.all().isEmpty)
        #expect(throws: (any Error).self) { try outbox.contents(of: entryID(1)) }
        #expect(try FileManager.default.contentsOfDirectory(atPath: directory.path).isEmpty)
    }

    @Test func survivesBeingOpenedAgain() throws {
        try Outbox(directory: directory).keep(try recording(), id: entryID(1), occurredAt: Date(timeIntervalSince1970: 5))

        #expect(Outbox(directory: directory).all().map(\.id) == [entryID(1)])
    }

    @Test func listsTheOldestFirst() throws {
        let outbox = Outbox(directory: directory)
        try outbox.keep(try recording(), id: entryID(1), occurredAt: Date(timeIntervalSince1970: 300))
        try outbox.keep(try recording(), id: entryID(2), occurredAt: Date(timeIntervalSince1970: 100))
        try outbox.keep(try recording(), id: entryID(3), occurredAt: Date(timeIntervalSince1970: 200))

        #expect(outbox.all().map(\.id) == [entryID(2), entryID(3), entryID(1)])
    }

    @Test func isEmptyBeforeAnythingWasKept() {
        #expect(Outbox(directory: directory).all().isEmpty)
    }

    @Test func ignoresWhatIsNotAWholeRecording() throws {
        let outbox = Outbox(directory: directory)
        try outbox.keep(try recording(), id: entryID(1), occurredAt: Date(timeIntervalSince1970: 1))
        try outbox.keep(try recording(), id: entryID(2), occurredAt: Date(timeIntervalSince1970: 2))
        try outbox.keep(try recording(), id: entryID(3), occurredAt: Date(timeIntervalSince1970: 3))
        let name = { (number: Int) in entryID(number).uuidString.lowercased() }
        // A note that cannot be read, a note whose audio is gone, audio with
        // no note, and files that are not ours.
        try Data("not json".utf8).write(to: directory.appending(path: "\(name(1)).json"))
        try FileManager.default.removeItem(at: directory.appending(path: "\(name(2)).flac"))
        try Data("audio".utf8).write(to: directory.appending(path: "\(name(4)).flac"))
        try Data(#"{"occurredAt":0}"#.utf8).write(to: directory.appending(path: "notes.json"))

        #expect(outbox.all().map(\.id) == [entryID(3)])
    }

    @Test func refusesARecordingThatIsNotThere() {
        let outbox = Outbox(directory: directory)
        let missing = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).flac")

        #expect(throws: (any Error).self) {
            try outbox.keep(missing, id: entryID(1), occurredAt: Date())
        }
        #expect(outbox.all().isEmpty)
    }

    @Test func saysSoWhenItsDirectoryCannotBeMade() throws {
        // A file stands where the directory should be.
        let blocked = try recording()
        let outbox = Outbox(directory: blocked.appending(path: "outbox"))
        let file = try recording()

        #expect(throws: (any Error).self) {
            try outbox.keep(file, id: entryID(1), occurredAt: Date())
        }
        // The recording was not lost by the attempt.
        #expect(FileManager.default.fileExists(atPath: file.path))
    }

    @Test func saysSoWhenTheNoteCannotBeWritten() throws {
        let outbox = Outbox(directory: directory)
        // A directory stands where the note should be written.
        try FileManager.default.createDirectory(
            at: directory.appending(path: "\(entryID(1).uuidString.lowercased()).json/in-the-way"),
            withIntermediateDirectories: true)

        #expect(throws: (any Error).self) {
            try outbox.keep(try recording(), id: entryID(1), occurredAt: Date())
        }
        #expect(outbox.all().isEmpty)
    }
}
