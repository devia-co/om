import Foundation
import Testing

@testable import OmCore

/// Reading what a model reported besides the text.
@Suite struct EntryTests {
    private func transcript(detail: String) throws -> Transcript {
        try JSONDecoder().decode(
            Transcript.self, from: Data(#"{"text":"Olá","model":"whisper.cpp test","detail":\#(detail)}"#.utf8))
    }

    @Test func readsTheLanguageTheModelHeard() throws {
        #expect(try transcript(detail: #"{"language":"pt","segments":[]}"#) == Transcript(text: "Olá", model: "whisper.cpp test", language: "pt"))
    }

    @Test(arguments: [
        // The model did not say.
        #"{}"#, #"{"language":null}"#,
        // A detail of a shape this app does not know.
        #"{"language":7}"#, #"[1,2]"#, #""none""#,
    ])
    func aTranscriptWithoutAReadableLanguageIsStillATranscript(detail: String) throws {
        #expect(try transcript(detail: detail) == Transcript(text: "Olá", model: "whisper.cpp test", language: nil))
    }

    @Test func aTranscriptWithNoDetailAtAllIsStillATranscript() throws {
        let read = try JSONDecoder().decode(Transcript.self, from: Data(#"{"text":"Olá","model":"m"}"#.utf8))

        #expect(read == Transcript(text: "Olá", model: "m"))
    }
}
