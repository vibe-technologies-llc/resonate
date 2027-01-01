import ResonateLogic
import ResonateNative
import SwiftUI

struct AppleMusicView: View {
    @Environment(Library.self) private var library

    var body: some View {
        let features = library.features
        ThemedForm {
            if features.providers.appleMusicSignedIn {
                AppleMusicAccount()
            } else if features.online {
                AppleMusicSignInForm(signing: features.appleMusic)
            } else {
                Section { Text("apple-music.offline").foregroundStyle(Color.quiet) }
            }
            Section {
                Text("apple-music.note").fixedSize(horizontal: false, vertical: true)
                Text("apple-music.privacy").fixedSize(horizontal: false, vertical: true)
            }
            .font(.footnote)
            .foregroundStyle(Color.quiet)
        }
        .navigationTitle(SettingsPlace.appleMusic.title)
        .onDisappear { features.cancelAppleMusicSignIn() }
    }
}

private struct AppleMusicAccount: View {
    @Environment(Library.self) private var library
    @State private var confirming = false

    var body: some View {
        let features = library.features
        Section {
            Label("apple-music.signed-in", systemImage: "checkmark.circle.fill")
                .foregroundStyle(Color.confirmation)
            Toggle(isOn: Binding(
                get: { features.providers.isOn(.appleMusic) },
                set: { features.turnProvider(.appleMusic, on: $0) }
            )) {
                Text(MusicProvider.appleMusic.title)
            }
            Button("apple-music.sign-out", role: .destructive) { confirming = true }
                .confirmationDialog("apple-music.sign-out", isPresented: $confirming, titleVisibility: .visible) {
                    Button("apple-music.sign-out", role: .destructive) { features.signOutOfAppleMusic() }
                } message: {
                    Text("apple-music.sign-out.confirm")
                }
        }
        ServiceRoleToggles(scheme: MusicProvider.appleMusic.scheme)
    }
}

private struct AppleMusicSignInForm: View {
    @Environment(Library.self) private var library
    @State private var appleId = ""
    @State private var password = ""
    @State private var code = ""
    let signing: AppleMusicSigning

    var body: some View {
        Section {
            switch signing.step {
            case .credentials: credentials
            case .code(let sent): codeStep(sent)
            }
            if let refusal = signing.refusal {
                Text(refusal)
                    .foregroundStyle(Color.failure)
                    .fixedSize(horizontal: false, vertical: true)
                    .announced(refusal)
            }
            if signing.underway {
                Button("apple-music.cancel", role: .cancel) {
                    forgetWhatWasTyped()
                    library.features.cancelAppleMusicSignIn()
                }
            }
        }
        .onChange(of: signing.refusal) { _, refusal in
            if refusal != nil { code = "" }
        }
        .onChange(of: signing.step) { forgetWhatWasTyped() }
    }

    @ViewBuilder
    private var credentials: some View {
        TextField("apple-music.apple-id", text: $appleId)
            .textContentType(.username)
            .keyboardType(.emailAddress)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .disabled(signing.waiting != nil)
        SecureField("apple-music.password", text: $password)
            .textContentType(.password)
            .submitLabel(.go)
            .onSubmit(signIn)
            .disabled(signing.waiting != nil)
        Button(said(signing.waiting == .signingIn ? "apple-music.signing-in" : "apple-music.sign-in"), action: signIn)
            .disabled(!mayAsk)
    }

    @ViewBuilder
    private func codeStep(_ sent: AppleMusicCodeSent) -> some View {
        Text(sent.sentence)
            .fixedSize(horizontal: false, vertical: true)
            .announced(sent.sentence)
        TextField("apple-music.code", text: $code)
            .textContentType(.oneTimeCode)
            .keyboardType(.numberPad)
            .font(.title2.weight(.semibold).monospacedDigit())
            .environment(\.layoutDirection, .leftToRight)
            .onChange(of: code) { _, typed in
                let digits = AppleMusicCode.typed(typed)
                if digits != typed { code = digits }
            }
        Button(said(signing.waiting == .checkingTheCode ? "apple-music.verifying" : "apple-music.verify")) {
            library.features.checkAppleMusicCode(code)
        }
        .disabled(signing.waiting != nil || !AppleMusicCode.isWhole(code))
        Button(said(signing.waiting == .askingForAText ? "apple-music.texting" : "apple-music.text")) {
            library.features.textAppleMusicCode()
        }
        .disabled(signing.waiting != nil)
    }

    private var typedId: String { appleId.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var mayAsk: Bool { signing.waiting == nil && !typedId.isEmpty && !password.isEmpty }

    private func signIn() {
        guard mayAsk else { return }
        let given = password
        password = ""
        Keyboard.stow()
        library.features.signInToAppleMusic(appleId: typedId, password: given)
    }

    private func forgetWhatWasTyped() {
        appleId = ""
        password = ""
        code = ""
    }
}
