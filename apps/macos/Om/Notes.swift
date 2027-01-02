import OmCore
import SwiftUI

/// A field for typed text and a button to save it. What was typed stays
/// until it has been saved.
struct NoteComposer: View {
    let model: AppModel
    /// The entry the note is about; `nil` for a note of its own.
    let parentID: Entry.ID?
    let prompt: LocalizedStringKey
    /// The video the entry is, when it is one: a note is about the stretch
    /// marked in it.
    var viewing: Viewing?
    /// Called once the note is saved.
    var saved: () -> Void = {}
    /// Where the typed words are kept, when whoever shows the field keeps
    /// them; otherwise they are kept here.
    var draft: Binding<String>?
    @State private var own = ""
    @State private var isSaving = false

    var body: some View {
        let words = draft ?? $own
        let text = words.wrappedValue
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .bottom) {
                TextField(prompt, text: words, axis: .vertical)
                    .lineLimit(1...6)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("note.field")
                Button("Save Note") {
                    isSaving = true
                    Task {
                        if await model.addNote(text, about: parentID, stretch: viewing?.marked) {
                            // The marks are used once.
                            viewing?.clearMarks()
                            words.wrappedValue = ""
                            saved()
                        }
                        isSaving = false
                    }
                }
                .disabled(isSaving || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .accessibilityIdentifier("note.save")
            }
            if let problem = model.noteProblem {
                Text(problem.message)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .accessibilityIdentifier("note.problem")
            }
        }
    }
}

/// The toolbar's button for typing a note that is about nothing else.
struct WriteNoteButton: View {
    let model: AppModel
    @State private var isWriting = false

    var body: some View {
        Button("Write a Note", systemImage: "square.and.pencil") {
            isWriting = true
        }
        .accessibilityIdentifier("toolbar.write")
        // A note of its own is written in an editor that shows Markdown
        // as it will look (ADR 0066).
        .sheet(isPresented: $isWriting) {
            NoteWriter(model: model) { isWriting = false }
        }
    }
}

/// What has been written or said about an entry, and the ways to add more.
struct AnnotationsSection: View {
    let model: AppModel
    let entry: Entry
    var viewing: Viewing?
    var draft: Binding<String>?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            // The ways to add a note come first, so that they stay in reach
            // however many notes there are.
            HStack {
                Text("Notes about this")
                    .font(.headline)
                Spacer()
                Button("Record a Note About This", systemImage: "record.circle") {
                    Task { await model.startRecording(about: entry.id) }
                }
                .disabled(model.capture != .idle || model.stopped != nil)
                .accessibilityIdentifier("detail.recordabout")
            }
            NoteComposer(
                model: model, parentID: entry.id,
                prompt: viewing?.marked.map { "Write a note about \($0.text)" } ?? "Write a note about this",
                viewing: viewing, draft: draft)
            ForEach(model.annotations(of: entry)) { annotation in
                VStack(alignment: .leading, spacing: 2) {
                    Text(annotation.occurredAt, format: .dateTime.day().month().year().hour().minute())
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    // The stretch of the video it is about: clicked, it
                    // plays from there.
                    if let stretch = annotation.span {
                        Button(stretch.text) { viewing?.go(to: stretch) }
                            .buttonStyle(.link)
                            .font(.callout.monospacedDigit())
                            .accessibilityIdentifier("detail.annotation.span")
                    }
                    // The words themselves carry the identifier: selectable
                    // text does not lend its words to a combined element.
                    if let body = annotation.body {
                        Text(body)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("detail.annotation")
                    } else if let transcript = annotation.transcript {
                        Text(transcript.text)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("detail.annotation")
                    } else {
                        Text("Voice note")
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("detail.annotation")
                    }
                }
            }
        }
    }
}
