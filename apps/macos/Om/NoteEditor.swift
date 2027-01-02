import OmCore
import SwiftUI
import WebKit

/// A note's text in the page the shared core makes for it: Markdown shown as
/// it will look, to be written in or only read.
struct NotePage: NSViewRepresentable {
    let model: AppModel
    /// What the page starts with.
    let start: String
    let editable: Bool
    let dark: Bool
    /// Through which the page is asked things, such as to format where the
    /// cursor is. Not needed for a page that is only read.
    var asks: EditorAsks?
    /// What the page says: that it is ready, what the text has become, and
    /// how tall it is.
    let heard: (EditorHeard) -> Void

    func makeCoordinator() -> Listener { Listener(model: model, heard: heard) }

    func makeNSView(context: Context) -> WKWebView {
        let settings = WKWebViewConfiguration()
        settings.userContentController.add(context.coordinator, name: "om")
        let view = WKWebView(frame: .zero, configuration: settings)
        // The window shows through: the page has no colour of its own behind
        // the text.
        view.setValue(false, forKey: "drawsBackground")
        context.coordinator.view = view
        context.coordinator.takesTheKeyboard = editable
        asks?.run = { [weak view] words in view?.evaluateJavaScript(words) }
        asks?.find = { [weak view] words, backwards, found in
            let how = WKFindConfiguration()
            how.backwards = backwards
            how.wraps = true
            how.caseSensitive = false
            guard let view else { return found(false) }
            view.find(words, configuration: how) { result in found(result.matchFound) }
        }
        if let page = model.notePage(start, editable: editable, dark: dark) {
            view.loadHTMLString(page.html, baseURL: page.origin)
        }
        return view
    }

    func updateNSView(_ view: WKWebView, context: Context) {
        context.coordinator.heard = heard
    }

    static func dismantleNSView(_ view: WKWebView, coordinator: Listener) {
        view.configuration.userContentController.removeScriptMessageHandler(forName: "om")
    }

    final class Listener: NSObject, WKScriptMessageHandler {
        let model: AppModel
        var heard: (EditorHeard) -> Void
        weak var view: WKWebView?
        var takesTheKeyboard = false

        init(model: AppModel, heard: @escaping (EditorHeard) -> Void) {
            self.model = model
            self.heard = heard
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let words = message.body as? String, let said = model.heardFromEditor(words) else { return }
            if said == .ready, takesTheKeyboard, let view {
                // Ready to be typed in at once.
                view.window?.makeFirstResponder(view)
                view.evaluateJavaScript("om.focus()")
            }
            heard(said)
        }
    }
}

/// What hands the editor's page words to run. The page sets it.
@MainActor
final class EditorAsks {
    var run: (String) -> Void = { _ in }
    /// Looks for words in the page, after or before where it last found
    /// them, and says whether they are there.
    var find: (String, Bool, @escaping (Bool) -> Void) -> Void = { _, _, found in found(false) }
}

/// The sheet a note of its own is written in: the editor, and the two
/// buttons that leave it.
struct NoteWriter: View {
    let model: AppModel
    let done: () -> Void
    @State private var text = ""
    @State private var isReady = false
    @State private var isSaving = false
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button("Cancel", role: .cancel, action: done)
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("note.cancel")
                Spacer()
                Text("Write a Note")
                    .font(.headline)
                Spacer()
                Button("Save Note") {
                    isSaving = true
                    Task {
                        if await model.addNote(text) { done() }
                        isSaving = false
                    }
                }
                .keyboardShortcut(.return, modifiers: .command)
                .disabled(isSaving || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .accessibilityIdentifier("note.save")
            }
            .padding(12)
            Divider()
            NotePage(model: model, start: "", editable: true, dark: colorScheme == .dark) { said in
                switch said {
                case .ready: isReady = true
                case .changed(let now): text = now
                case .height: break
                }
            }
            // Named once it can be typed in, which a journey waits for.
            .accessibilityIdentifier(isReady ? "note.editor" : "note.editor.loading")
            if let problem = model.noteProblem {
                Text(problem.message)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .padding(8)
                    .accessibilityIdentifier("note.problem")
            }
        }
        // A note is short: room for a few lines, not for a page.
        .frame(minWidth: 420, idealWidth: 480, minHeight: 220, idealHeight: 260)
    }
}

/// A note that was written, shown as it looks and as tall as it is.
struct NoteShown: View {
    let model: AppModel
    let text: String
    @State private var height: CGFloat = 22
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        NotePage(model: model, start: text, editable: false, dark: colorScheme == .dark) { said in
            if case .height(let tall) = said, tall > 0 { height = CGFloat(tall) }
        }
        .frame(height: height)
        // Another note, or the other colours: another page.
        .id("\(text)\(colorScheme == .dark)")
    }
}
