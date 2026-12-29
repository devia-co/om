import OmCore
import SwiftUI

/// Asks for the six digits the authenticator app shows.
struct SignInView: View {
    let model: AppModel
    @State private var code = ""
    @FocusState private var codeIsFocused: Bool

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "lock.shield")
                .font(.system(size: 40))
                .foregroundStyle(.secondary)
            Text("Sign in to om")
                .font(.title2)
            Text("Enter the six-digit code from your authenticator app.")
                .foregroundStyle(.secondary)

            TextField("Code", text: $code)
                .textFieldStyle(.roundedBorder)
                .font(.title3.monospacedDigit())
                .multilineTextAlignment(.center)
                .frame(width: 140)
                .focused($codeIsFocused)
                .onSubmit(signIn)
                .accessibilityIdentifier("signin.code")

            Button("Sign In", action: signIn)
                .keyboardShortcut(.defaultAction)
                .disabled(model.isBusy || !AppModel.isPlausible(code: code))
                .accessibilityIdentifier("signin.submit")

            if let problem = model.signInProblem {
                Text(problem.message)
                    .foregroundStyle(.red)
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier("signin.problem")
            }
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear { codeIsFocused = true }
    }

    private func signIn() {
        let entered = code
        Task {
            await model.signIn(code: entered)
            // A code works once: whatever happened, the next try needs a new one.
            code = ""
        }
    }
}
