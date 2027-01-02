import OmCore
import SwiftUI

/// Starts a document and shows it (issue 130, ADR 0067).
struct NewDocumentButton: View {
    let model: AppModel

    var body: some View {
        Button("New Document", systemImage: "doc.badge.plus") {
            Task { await model.startDocument() }
        }
        .accessibilityIdentifier("toolbar.document")
    }
}

/// A document: text written over time. It is written where it is shown,
/// with buttons over it for what a page needs, and saves itself a moment
/// after the typing stops.
struct DocumentView: View {
    let model: AppModel
    let entry: Entry
    /// The timeline is out of the way: only the text and what writing
    /// needs are shown, in a column of a width that reads well.
    var isAlone = false
    /// What the page started with, which does not follow the saves.
    @State private var start: String
    /// What the server has.
    @State private var saved: String
    /// What is on the page.
    @State private var text: String
    @State private var isReady = false
    @State private var didFail = false
    @State private var waiting: Task<Void, Never>?
    @State private var asks = EditorAsks()
    /// Words are being looked for in the text.
    @State private var isFinding = false
    @Environment(\.colorScheme) private var colorScheme
    /// About seventy letters a line.
    private static let column: CGFloat = 720

    init(model: AppModel, entry: Entry, isAlone: Bool = false) {
        self.model = model
        self.entry = entry
        self.isAlone = isAlone
        let body = entry.body ?? ""
        _start = State(initialValue: body)
        _saved = State(initialValue: body)
        _text = State(initialValue: body)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !isAlone {
                HStack(alignment: .firstTextBaseline) {
                    Text(entry.title ?? String(localized: "(untitled)"))
                        .font(.title2)
                        .lineLimit(1)
                        .accessibilityIdentifier("document.title")
                    Spacer()
                    saving
                    ScopeRow(model: model, entry: entry)
                        .fixedSize()
                }
                .padding([.horizontal, .top], 16)
                .padding(.bottom, 8)
            }
            HStack(spacing: 8) {
                FormatBar(model: model, asks: asks)
                    .disabled(!isReady)
                // Alone, whether it is saved is said here, small.
                if isAlone { saving }
            }
            .padding(.horizontal, 12)
            .padding(.top, isAlone ? 8 : 0)
            .padding(.bottom, 8)
            .frame(maxWidth: isAlone ? Self.column : .infinity)
            .frame(maxWidth: .infinity)
            if isFinding {
                FindBar(asks: asks) { isFinding = false }
                    .frame(maxWidth: isAlone ? Self.column : .infinity)
                    .frame(maxWidth: .infinity)
            }
            Divider()
            NotePage(model: model, start: start, editable: true, dark: colorScheme == .dark, asks: asks) { said in
                switch said {
                case .ready: isReady = true
                case .changed(let now): changed(to: now)
                case .height: break
                }
            }
            // Named once it can be typed in, which a journey waits for.
            .accessibilityIdentifier(isReady ? "document.editor" : "document.editor.loading")
            .frame(maxWidth: isAlone ? Self.column : .infinity)
            .frame(maxWidth: .infinity)
        }
        // ⌘F looks in the document, not in the timeline.
        .background {
            Button("Find in Document") { isFinding = true }
                .keyboardShortcut("f")
                .opacity(0)
                .accessibilityHidden(true)
        }
        // Left with something unsaved: it is saved on the way out.
        .onDisappear {
            waiting?.cancel()
            let id = entry.id
            let last = text
            if last != saved {
                Task { _ = await model.saveDocument(id, text: last) }
            }
        }
    }

    /// Whether what is on the page is saved. It does not give way when
    /// the words change: "Saving…" is wider than "Saved", and the row must
    /// not fold for it.
    private var saving: some View {
        Text(status)
            .font(.callout)
            .foregroundStyle(didFail ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            .frame(minWidth: 80, alignment: .trailing)
            .fixedSize()
            .accessibilityIdentifier("document.status")
    }

    private var status: String {
        if didFail { return String(localized: "Not saved") }
        return text == saved ? String(localized: "Saved") : String(localized: "Saving…")
    }

    /// Saved a moment after the typing stops, not at every letter.
    private func changed(to now: String) {
        text = now
        waiting?.cancel()
        waiting = Task {
            try? await Task.sleep(for: model.documentSaveDelay)
            if Task.isCancelled { return }
            // Of its own, so that the next letter typed stops the waiting
            // and never a save half way.
            Task { await save() }
        }
    }

    private func save() async {
        let now = text
        guard now != saved else { return }
        if await model.saveDocument(entry.id, text: now) {
            saved = now
            didFail = false
        } else {
            // Kept on the page, and tried again at the next change.
            didFail = true
        }
    }
}

/// Over the text while words are looked for in it: the words, the one
/// before and the next, and a way out.
private struct FindBar: View {
    let asks: EditorAsks
    let done: () -> Void
    @State private var words = ""
    @State private var isMissing = false
    @FocusState private var isTyping: Bool

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(.secondary)
            TextField("Find in Document", text: $words)
                .textFieldStyle(.roundedBorder)
                .focused($isTyping)
                .onSubmit { look(backwards: false) }
                .accessibilityIdentifier("find.field")
            if isMissing {
                Text("Not found")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("find.missing")
            }
            Button("Previous", systemImage: "chevron.up") { look(backwards: true) }
                .labelStyle(.iconOnly)
                .disabled(words.isEmpty)
                .accessibilityIdentifier("find.previous")
            Button("Next", systemImage: "chevron.down") { look(backwards: false) }
                .labelStyle(.iconOnly)
                .disabled(words.isEmpty)
                .accessibilityIdentifier("find.next")
            Button("Done", action: done)
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("find.done")
        }
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .onAppear { isTyping = true }
        .onChange(of: words) { isMissing = false }
    }

    private func look(backwards: Bool) {
        guard !words.isEmpty else { return }
        asks.find(words, backwards) { found in isMissing = !found }
    }
}

/// The buttons over a document: what the line the cursor is in becomes,
/// bold, and a table with a row or a column more.
private struct FormatBar: View {
    let model: AppModel
    let asks: EditorAsks

    var body: some View {
        HStack(spacing: 6) {
            button("Heading 1", "H1", .heading1)
            button("Heading 2", "H2", .heading2)
            button("Heading 3", "H3", .heading3)
            button("Plain Text", "Text", .text)
            Divider().frame(height: 16)
            button("Bullets", symbol: "list.bullet", .bullets)
            button("Numbering", symbol: "list.number", .numbers)
            button("Bold", symbol: "bold", .bold)
            Divider().frame(height: 16)
            button("Table", symbol: "tablecells", .table)
            button("Add Row", symbol: "rectangle.split.1x2", .row)
            button("Add Column", symbol: "rectangle.split.2x1", .column)
            Divider().frame(height: 16)
            button("Delete Row", symbol: "minus.rectangle", .deleteRow)
            button("Delete Column", symbol: "minus.rectangle.portrait", .deleteColumn)
            button("Delete Table", symbol: "trash", .deleteTable)
            Spacer()
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
    }

    private func button(_ name: LocalizedStringKey, _ short: String, _ format: Format) -> some View {
        Button(short) { asks.run(model.editorWords(for: format)) }
            .help(name)
            .accessibilityLabel(name)
            .accessibilityIdentifier("format.\(format)")
    }

    private func button(_ name: LocalizedStringKey, symbol: String, _ format: Format) -> some View {
        Button { asks.run(model.editorWords(for: format)) } label: {
            Image(systemName: symbol)
        }
        .help(name)
        .accessibilityLabel(name)
        .accessibilityIdentifier("format.\(format)")
    }
}
