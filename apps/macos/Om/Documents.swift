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
    @Environment(\.colorScheme) private var colorScheme

    init(model: AppModel, entry: Entry) {
        self.model = model
        self.entry = entry
        let body = entry.body ?? ""
        _start = State(initialValue: body)
        _saved = State(initialValue: body)
        _text = State(initialValue: body)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                Text(entry.title ?? String(localized: "(untitled)"))
                    .font(.title2)
                    .lineLimit(1)
                    .accessibilityIdentifier("document.title")
                Spacer()
                // Neither gives way when the words change: "Saving…" is
                // wider than "Saved", and the row must not fold for it.
                Text(status)
                    .font(.callout)
                    .foregroundStyle(didFail ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                    .frame(minWidth: 80, alignment: .trailing)
                    .fixedSize()
                    .accessibilityIdentifier("document.status")
                ScopeRow(model: model, entry: entry)
                    .fixedSize()
            }
            .padding([.horizontal, .top], 16)
            .padding(.bottom, 8)
            FormatBar(model: model, asks: asks)
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
                .disabled(!isReady)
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
