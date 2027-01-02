import AppKit
import OmCore
import SwiftUI

/// The scope an entry is in, and the way to put it in another or in none.
struct ScopeRow: View {
    let model: AppModel
    let entry: Entry
    @State private var typed = ""

    var body: some View {
        HStack {
            Label("Scope", systemImage: "tag")
                .foregroundStyle(.secondary)
                // Never broken over two lines in a narrow column.
                .fixedSize()
            // Typing a name and pressing Return puts the entry in that
            // scope; emptying the field takes it out.
            TextField("None", text: $typed)
                .textFieldStyle(.roundedBorder)
                .frame(width: 160)
                .onSubmit { put(typed) }
                .accessibilityIdentifier("detail.scope")
            if !model.scopes.isEmpty {
                Menu("Choose") {
                    ForEach(model.scopes, id: \.self) { name in
                        Button(name) { put(name) }
                    }
                }
                .fixedSize()
                .accessibilityIdentifier("detail.scope.choose")
            }
        }
        .task(id: entry.id) {
            typed = entry.scope ?? ""
            await model.loadScopes()
        }
        .onChange(of: entry.scope) { typed = entry.scope ?? "" }
    }

    private func put(_ name: String) {
        Task { await model.put(entry, in: name) }
    }
}

/// Over the timeline: which scope it shows, and searches.
struct ShownScopePicker: View {
    let model: AppModel

    var body: some View {
        // The one shown stays to be chosen, even when nothing is in it any more.
        let names = model.scopes + (model.shownScope.map { model.scopes.contains($0) ? [] : [$0] } ?? [])
        Picker(
            "Scope",
            selection: Binding(
                get: { model.shownScope ?? "" },
                set: { name in Task { await model.show(scope: name) } }
            )
        ) {
            Text("All Scopes").tag("")
            ForEach(names, id: \.self) { name in
                Text(name).tag(name)
            }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .padding(.horizontal, 8)
        .padding(.top, 6)
        .accessibilityIdentifier("timeline.scope")
    }
}

/// The settings window: which scope is copied to this Mac's disk, and into
/// which folder.
struct CopySettings: View {
    let model: AppModel

    var body: some View {
        Form {
            Picker("Scope to copy", selection: scope) {
                Text("None").tag("")
                ForEach(names, id: \.self) { name in
                    Text(name).tag(name)
                }
            }
            .accessibilityIdentifier("settings.scope")
            if names.isEmpty {
                Text("No entry is in a scope yet. Open an entry and type a name in its Scope field; the name then appears here.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            LabeledContent("Folder") {
                HStack {
                    if let folder = model.copyFolder {
                        Text(folder.path(percentEncoded: false))
                            .lineLimit(1)
                            .truncationMode(.head)
                    } else {
                        Text("None chosen")
                            .foregroundStyle(.secondary)
                    }
                    Button("Choose…") { chooseFolder() }
                        .accessibilityIdentifier("settings.folder")
                }
            }
            Text(
                "Entries in this scope are written to the folder as plain text files, so that other tools on this Mac can read them. Entries in no scope, or in another, are never written."
            )
            .font(.callout)
            .foregroundStyle(.secondary)
        }
        .formStyle(.grouped)
        // As tall as what is in it, and no taller.
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
        .task { await model.loadScopes() }
        .tabItem { Label("Copy", systemImage: "folder") }
    }

    /// The scopes in use, and the one chosen even when nothing is in it now.
    private var names: [String] {
        Set(model.scopes).union(model.copiedScope.map { [$0] } ?? []).sorted()
    }

    private var scope: Binding<String> {
        Binding(
            get: { model.copiedScope ?? "" },
            set: { name in Task { await model.copy(scope: name, to: model.copyFolder) } }
        )
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let folder = panel.url {
            Task { await model.copy(scope: model.copiedScope, to: folder) }
        }
    }
}

/// What the account keeps on the server and what was spent on it.
struct UsageSettings: View {
    let model: AppModel

    var body: some View {
        Form {
            if let usage = model.usage {
                LabeledContent("Files kept", value: usage.bytes.formatted(.byteCount(style: .file)))
                    .accessibilityIdentifier("usage.kept")
                LabeledContent("Pictures", value: usage.pictures.formatted())
                    .accessibilityIdentifier("usage.pictures")
                LabeledContent("Voice notes", value: usage.recordings.formatted())
                LabeledContent("Written notes", value: usage.notes.formatted())
                LabeledContent("Tokens spent reading pictures", value: usage.tokens.formatted())
                    .accessibilityIdentifier("usage.tokens")
                LabeledContent("Tokens a day", value: usage.tokensPerDay.formatted())
                if let since = usage.since {
                    LabeledContent("Since", value: since.formatted(date: .abbreviated, time: .omitted))
                }
                Text("Tokens are counted from the day the apps began to report them.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else if model.isAskingUsage {
                Text("Asking the server…")
                    .foregroundStyle(.secondary)
            } else {
                Text("The server could not be asked right now.")
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
        .task { await model.askUsage() }
        .tabItem { Label("Usage", systemImage: "chart.bar") }
    }
}
