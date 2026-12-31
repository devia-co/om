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
