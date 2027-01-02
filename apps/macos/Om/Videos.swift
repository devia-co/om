import OmCore
import SwiftUI
import WebKit

/// The toolbar's button for keeping an address on the web, such as a video.
struct AddLinkButton: View {
    let model: AppModel
    /// Whether an address that was just copied is filled in.
    let offersWhatWasCopied: Bool
    @State private var isAdding = false
    @State private var address = ""
    @State private var words = ""
    @State private var isSaving = false

    var body: some View {
        Button("Add a Link", systemImage: "link") {
            // An address copied elsewhere, such as from a video's "Share",
            // is most likely the one meant.
            if offersWhatWasCopied, address.isEmpty,
                let copied = NSPasteboard.general.string(forType: .string),
                let found = model.address(in: copied)
            {
                address = found
            }
            isAdding = true
        }
        .accessibilityIdentifier("toolbar.link")
        .popover(isPresented: $isAdding, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 8) {
                TextField("Address", text: $address)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("link.address")
                TextField("Why it is worth keeping (optional)", text: $words, axis: .vertical)
                    .lineLimit(1...4)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("link.words")
                HStack {
                    Spacer()
                    Button("Add") {
                        isSaving = true
                        Task {
                            if await model.addLink(address, words: words) {
                                address = ""
                                words = ""
                                isAdding = false
                            }
                            isSaving = false
                        }
                    }
                    // What the shared core takes for an address on the web.
                    .disabled(isSaving || !model.isWebAddress(address))
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("link.add")
                }
            }
            .padding()
            .frame(width: 420)
        }
    }
}

/// What is known of a link: what it is called, who made it, and its address.
struct LinkSection: View {
    let link: WebLink

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let title = link.title {
                Text(title)
                    .font(.title3)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("detail.linktitle")
            }
            if let author = link.author {
                Text(author)
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if let address = URL(string: link.url) {
                Link(link.url, destination: address)
                    .font(.callout)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .accessibilityIdentifier("detail.address")
            }
        }
    }
}

/// The video a link leads to, with om's own controls under it. It stays at
/// the top of the entry while what is about it scrolls, so that the controls
/// are in reach whatever the window's size.
struct VideoSection: View {
    let page: OmCore.VideoPage
    let address: String
    let viewing: Viewing
    @Binding var isWatching: Bool
    /// How tall the video may be while the rest is under it: a share of
    /// the room there is, so that a large window shows a large video.
    let tallest: CGFloat
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            VideoPage(page: page, viewing: viewing)
                .aspectRatio(16 / 9, contentMode: .fit)
                // As wide as there is room for, and not so tall that
                // nothing is left under it; all of the room once the
                // window was given to the video.
                .frame(maxWidth: .infinity, maxHeight: isWatching ? .infinity : tallest)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityIdentifier("player")
            VideoControls(viewing: viewing, isWatching: $isWatching) {
                if let address = URL(string: address) { openURL(address) }
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, maxHeight: isWatching ? .infinity : nil, alignment: .topLeading)
    }
}

/// Play and pause, where the video is, and the two buttons that mark the
/// stretch a note will be about.
private struct VideoControls: View {
    let viewing: Viewing
    @Binding var isWatching: Bool
    let openOutside: () -> Void

    var body: some View {
        if viewing.isRefused {
            HStack {
                Text("This video does not play here.")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("player.refused")
                Button("Open in the Browser", action: openOutside)
            }
        } else if let length = viewing.lengthMs {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    // The mark alone, in a fixed width: the two words are of
                    // different lengths, and the line beside them would move.
                    Button {
                        viewing.toggle()
                    } label: {
                        Image(systemName: viewing.isPlaying ? "pause.fill" : "play.fill")
                            .frame(width: 18)
                    }
                    .accessibilityLabel(viewing.isPlaying ? "Pause" : "Play")
                    .help(viewing.isPlaying ? "Pause" : "Play")
                    .accessibilityIdentifier("player.toggle")
                    // Ten seconds back and ten on (issue 161).
                    Button("Back 10 Seconds", systemImage: "gobackward.10") { viewing.skip(bySeconds: -10) }
                        .labelStyle(.iconOnly)
                        .help("Back 10 Seconds")
                        .accessibilityIdentifier("player.back")
                    Button("Forward 10 Seconds", systemImage: "goforward.10") { viewing.skip(bySeconds: 10) }
                        .labelStyle(.iconOnly)
                        .help("Forward 10 Seconds")
                        .accessibilityIdentifier("player.forward")
                    Slider(
                        value: Binding(
                            get: { Double(viewing.atMs) },
                            set: { viewing.seek(to: UInt32($0)) }),
                        in: 0...Double(max(length, 1))
                    )
                    .accessibilityIdentifier("player.where")
                    Text(viewing.clockText)
                        .font(.callout.monospacedDigit())
                        .accessibilityIdentifier("player.clock")
                }
                HStack {
                    Button("Start") { viewing.markStart() }
                        .accessibilityIdentifier("player.start")
                    Button("End") { viewing.markEnd() }
                        .disabled(!viewing.canMarkEnd)
                        .accessibilityIdentifier("player.end")
                    if let marked = viewing.marked {
                        Text(marked.text)
                            .font(.callout.monospacedDigit())
                            .foregroundStyle(.tint)
                            .accessibilityIdentifier("player.marked")
                        Button("Clear") { viewing.clearMarks() }
                            .accessibilityIdentifier("player.clear")
                    }
                    Spacer()
                    Toggle(
                        isOn: Binding(get: { viewing.showsCaptions }, set: { _ in viewing.toggleCaptions() })
                    ) {
                        Label("Captions", systemImage: "captions.bubble")
                    }
                    .toggleStyle(.button)
                    .labelStyle(.titleAndIcon)
                    .accessibilityIdentifier("player.captions")
                    // Says what pressing it does, which is not the same
                    // thing both times (issue 163).
                    Button {
                        isWatching.toggle()
                    } label: {
                        if isWatching {
                            Label("Smaller Video", systemImage: "arrow.down.right.and.arrow.up.left")
                        } else {
                            Label("Larger Video", systemImage: "arrow.up.left.and.arrow.down.right")
                        }
                    }
                    .labelStyle(.titleAndIcon)
                    .keyboardShortcut("l", modifiers: .command)
                    .help(
                        isWatching
                            ? "Bring the timeline back, with the video at its usual size."
                            : "Give the window to the video: the timeline goes away, and the notes stay beside it."
                    )
                    .accessibilityIdentifier("player.wide")
                }
            }
        } else {
            Text("Loading the video…")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
    }
}

/// The web view that plays a video. The page is the shared core's own; what
/// it says goes to `viewing`, and what `viewing` asks is run in it.
private struct VideoPage: NSViewRepresentable {
    let page: OmCore.VideoPage
    let viewing: Viewing

    func makeCoordinator() -> Listener { Listener(viewing: viewing) }

    func makeNSView(context: Context) -> WKWebView {
        let settings = WKWebViewConfiguration()
        settings.userContentController.add(context.coordinator, name: "om")
        // Playing is asked for by om's own button, not by a click in the page.
        settings.mediaTypesRequiringUserActionForPlayback = []
        let view = WKWebView(frame: .zero, configuration: settings)
        viewing.run = { [weak view] words in view?.evaluateJavaScript(words) }
        view.loadHTMLString(page.html, baseURL: page.origin)
        return view
    }

    func updateNSView(_ view: WKWebView, context: Context) {}

    static func dismantleNSView(_ view: WKWebView, coordinator: Listener) {
        view.configuration.userContentController.removeScriptMessageHandler(forName: "om")
    }

    final class Listener: NSObject, WKScriptMessageHandler {
        let viewing: Viewing

        init(viewing: Viewing) { self.viewing = viewing }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            if let said = message.body as? String { viewing.heard(said) }
        }
    }
}
