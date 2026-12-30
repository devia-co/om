import AppKit
import Carbon.HIToolbox
import OmCore
import SwiftUI

// Recording without opening the window: an item in the menu bar, and a key
// combination that works whatever app is in front. Both do what the window's
// own buttons do, through the same model.

/// What the item in the menu bar shows.
struct MenuBarIcon: View {
    let model: AppModel?

    var body: some View {
        if case .recording = model?.capture {
            Image(systemName: "record.circle.fill")
        } else if model?.stopped != nil {
            Image(systemName: "waveform.badge.plus")
        } else {
            Image(systemName: "waveform")
        }
    }
}

/// The menu under the item in the menu bar.
struct MenuBarMenu: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        if model.phase != .signedIn {
            Text("Sign in in the window to record")
        } else if case .recording = model.capture {
            Button("Stop") { model.stopRecording() }
            Button("Cancel") { model.cancelRecording() }
        } else if model.stopped != nil {
            // A stopped note waits to be listened to, here as in the window.
            Button(model.isPlayingStopped ? "Stop" : "Play") {
                if model.isPlayingStopped {
                    model.stopPlaying()
                } else {
                    Task { await model.playStopped() }
                }
            }
            Button("Add") { Task { await model.addStopped() } }
            Button("Discard") { model.discardStopped() }
        } else {
            Button("Record") { Task { await model.startRecording() } }
                .disabled(model.capture != .idle)
        }
        if let problem = model.recordingProblem {
            Text(problem.message)
        }
        Divider()
        Button("Open om") { showWindow() }
        Button("Quit om") { NSApplication.shared.terminate(nil) }
    }

    /// Brings the window to the front, opening one if it was closed.
    private func showWindow() {
        NSApplication.shared.activate()
        if let window = NSApplication.shared.windows.first(where: { $0.canBecomeMain }) {
            window.makeKeyAndOrderFront(nil)
        } else {
            openWindow(id: OmApp.windowID)
        }
    }
}

/// A key combination that reaches the app whatever is in front: Control,
/// Option, Command and R. Registered with the system as a hot key, which
/// needs no permission from the person, unlike watching the keyboard.
@MainActor
final class GlobalShortcut {
    private static var pressed: (@MainActor () -> Void)?
    private var hotKey: EventHotKeyRef?
    private var handler: EventHandlerRef?

    /// - `pressed`: what the combination does.
    init(pressed: @escaping @MainActor () -> Void) {
        GlobalShortcut.pressed = pressed
        var kind = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(
            GetApplicationEventTarget(),
            { _, _, _ in
                Task { @MainActor in GlobalShortcut.pressed?() }
                return noErr
            },
            1, &kind, nil, &handler)
        // "omRC", to tell this hot key from any other the system knows.
        let name = EventHotKeyID(signature: 0x6F6D_5243, id: 1)
        RegisterEventHotKey(
            UInt32(kVK_ANSI_R), UInt32(controlKey | optionKey | cmdKey), name, GetApplicationEventTarget(), 0, &hotKey)
    }
}
