import SwiftUI
import HushKit

/// Shown while this device has no identity: create one, join an existing network, or restore from the phrase.
struct OnboardingView: View {
    @ObservedObject var model: AppModel
    enum Step: Equatable { case welcome, join, waiting(String), failed(String), restore }
    @State private var step: Step = .welcome
    @State private var busy = false
    @State private var identityName = OnboardingView.suggestedName()
    /// The account's full name; renders replace it so pictures never show a real name.
    nonisolated(unsafe) static var suggestedName: () -> String = { NSFullUserName() }

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                if let banner = model.banner { BannerView(banner: banner).padding(.horizontal, 40).padding(.top, 14) }
                Group {
                    if let phrase = model.recoveryPhrase {
                        PhraseView(phrase: phrase, model: model)
                    } else {
                        switch step {
                        case .welcome: welcome
                        case .join: JoinView(model: model, step: $step)
                        case .waiting(let code): WaitingView(model: model, code: code, step: $step)
                        case .failed(let why): failed(why)
                        case .restore: RestoreView(model: model, step: $step)
                        }
                    }
                }
                .frame(maxWidth: 560)
                .padding(40)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var welcome: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 14) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 56, height: 56)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Welcome to Hush").font(.largeTitle.weight(.bold))
                    Text("Copy here. Paste there. Tell no one.").foregroundStyle(.secondary)
                }
            }
            Text("Your clipboard and passwords, shared between your own devices. No server, no account.")
                .foregroundStyle(.secondary)
            Card {
                VStack(alignment: .leading, spacing: 8) {
                    Text("This is my first device").font(.headline)
                    Text("Create a new identity. You will get a 24-word recovery phrase to write down.")
                        .foregroundStyle(.secondary)
                    TextField("Identity name", text: $identityName, prompt: Text("e.g. your name"))
                        .textFieldStyle(.roundedBorder).frame(maxWidth: 320).testID("identity-name")
                    Text("Your other devices see this name when they join, so you know what you are joining.")
                        .font(.callout).foregroundStyle(.secondary)
                    Button("Create identity") { Task { busy = true; await model.createIdentity(name: identityName); busy = false } }
                        .buttonStyle(.borderedProminent)
                        .disabled(busy || identityName.trimmingCharacters(in: .whitespaces).isEmpty)
                        .testID("create-identity")
                }
            }
            Card {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Join my other devices").font(.headline)
                    Text("Add this device to a network you already have. You approve it on one of your other devices.")
                        .foregroundStyle(.secondary)
                    Button("Join a network…") { step = .join }
                        .buttonStyle(.bordered).testID("join-network")
                }
            }
            Button("I lost all my devices") { step = .restore }
                .buttonStyle(.link).testID("restore-start")
        }
    }

    private func failed(_ why: String) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Could not join").font(.title.weight(.bold))
            Text(why).foregroundStyle(.secondary)
            HStack {
                Button("Try again") { step = .join }.buttonStyle(.borderedProminent).testID("join-retry")
                Button("Back") { step = .welcome }.buttonStyle(.bordered)
            }
        }
    }
}

// MARK: recovery phrase

/// The 24 words, shown once. No copy button, and the window is kept out of screen capture while this is up.
struct PhraseView: View {
    let phrase: String
    @ObservedObject var model: AppModel
    @State private var wroteItDown = false

    private var words: [String] { RecoveryPhrase.words(phrase) }

    private func save() {
        guard let url = Files.save(suggested: String(localized: "Hush recovery phrase.txt"), message: String(localized: "Save your recovery phrase as a text file")) else { return }
        do {
            try Files.writePrivate(Data(RecoveryPhrase.exportText(phrase).utf8), to: url)
            model.show(String(localized: "Saved \(url.lastPathComponent). Keep it offline."))
        } catch { model.show(error.localizedDescription, error: true) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Your recovery phrase").font(.largeTitle.weight(.bold))
            Text("Write these 24 words on paper and keep them somewhere safe. They are the only way to get your identity back if you lose every device, and nobody else can recover them for you. They are shown only once, so save them to a file or write them down now.")
                .foregroundStyle(.secondary)
            Card { PhraseGrid(words: words).testID("phrase-grid") }
            Label("Never photograph it or store it on a device or in the cloud. Anyone with these words can take your identity.", systemImage: "exclamationmark.triangle.fill")
                .font(.callout).foregroundStyle(.red)
            HStack {
                Button("Save to file…") { save() }.testID("phrase-save")
                Text("Plain text, readable only by you. Keep it offline.").font(.callout).foregroundStyle(.secondary)
            }
            Toggle("I saved or wrote down these 24 words and stored them safely", isOn: $wroteItDown)
                .toggleStyle(.checkbox).testID("phrase-confirm")
            HStack {
                Spacer()
                Button("Continue") { model.confirmPhrase() }
                    .buttonStyle(.borderedProminent).disabled(!wroteItDown)
                    .keyboardShortcut(.defaultAction).testID("phrase-continue")
            }
        }
        .frame(maxWidth: 560)
    }
}

/// The 24 words as numbered cells. Each cell is one accessibility element ("Word 7", value "orbit").
struct PhraseGrid: View {
    let words: [String]
    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .leading), count: 4), alignment: .leading, spacing: 10) {
            ForEach(Array(words.enumerated()), id: \.offset) { i, w in
                HStack(spacing: 6) {
                    Text("\(i + 1)").font(.caption.monospacedDigit()).foregroundStyle(.secondary).frame(width: 20, alignment: .trailing)
                    Text(w).font(.system(.body, design: .monospaced).weight(.medium))
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Word \(i + 1)")
                .accessibilityValue(w)
            }
        }
    }
}

// MARK: join

struct JoinView: View {
    @ObservedObject var model: AppModel
    @Binding var step: OnboardingView.Step
    @State private var address = ""
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Join a network").font(.largeTitle.weight(.bold))
            Text("Choose one of your other devices. It will show the same 6-digit code, and you approve this device there.")
                .foregroundStyle(.secondary)
            let found = Onboarding.joinCandidates(model.discovered)
            Card {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Found on this network").font(.headline)
                    if found.isEmpty {
                        HStack(spacing: 8) {
                            ProgressView().controlSize(.small)
                            Text("Looking for your devices…").foregroundStyle(.secondary)
                        }
                        Text("Nothing yet? Make sure Hush is running on your other device and both are on the same network, or enter its address below.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    ForEach(found) { d in
                        Button { Task { await start(d.key) } } label: {
                            HStack {
                                Image(systemName: "laptopcomputer")
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(d.identityName.isEmpty ? String(localized: "Unnamed identity") : d.identityName).fontWeight(.semibold)
                                    Text("via \(d.name)").font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                Text(d.addrs.first ?? "").font(.caption).foregroundStyle(.secondary)
                                Image(systemName: "chevron.right").font(.caption)
                            }
                            .padding(10).contentShape(Rectangle())
                            .background(Color.accentColor.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
                        }
                        .buttonStyle(.plain).disabled(busy)
                        .accessibilityLabel("Join \(d.name)")
                        .testID("discovered-\(d.name)")
                    }
                }
            }
            Card {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Or enter an address").font(.headline)
                    HStack {
                        TextField("100.64.0.7:4433", text: $address)
                            .textFieldStyle(.roundedBorder).testID("join-address")
                            .onSubmit { if Onboarding.isValidAddress(address) { Task { await start(address.trimmingCharacters(in: .whitespaces)) } } }
                        Button("Join") { Task { await start(address.trimmingCharacters(in: .whitespaces)) } }
                            .buttonStyle(.borderedProminent)
                            .disabled(busy || !Onboarding.isValidAddress(address)).testID("join-go")
                    }
                    Text("Over a VPN such as Tailscale, use the other device's VPN address and the port Hush listens on.")
                        .font(.callout).foregroundStyle(.secondary)
                }
            }
            Button("Back") { step = .welcome }.buttonStyle(.link).testID("join-back")
        }
        .task {
            while !Task.isCancelled {
                await model.refreshDiscovered()
                try? await Task.sleep(nanoseconds: 2_000_000_000)
            }
        }
    }

    private func start(_ target: String) async {
        busy = true
        defer { busy = false }
        if let code = await model.join(target: target) { step = .waiting(code) }
    }
}

struct WaitingView: View {
    @ObservedObject var model: AppModel
    let code: String
    @Binding var step: OnboardingView.Step

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Text("Check this code on your other device").font(.title.weight(.bold))
            Text(code)
                .font(.system(size: 54, weight: .bold, design: .monospaced))
                .foregroundStyle(.tint)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 18)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
                .accessibilityLabel("Join code")
                .accessibilityValue(code)
                .testID("join-code")
            Text("Approve this device there only if the code matches exactly. If it does not, deny it: something may be between the two devices.")
                .foregroundStyle(.secondary)
            // The same check from this side: a device posing as yours shows a different code, or none at all.
            if model.status?.joinConfirmed == true {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Confirmed. Waiting for approval on the other device.").foregroundStyle(.secondary)
                }
            } else {
                Text("Does your other device show this code?").font(.headline)
                if model.status?.joinGranted == true {
                    Text("The other device approved. Confirm the code here to finish.").foregroundStyle(.secondary)
                }
                HStack(spacing: 8) {
                    Button("Yes, the same code") { Task { _ = await model.attempt { try await model.client.joinConfirm(sameCode: true) }; await model.refresh() } }
                        .buttonStyle(.borderedProminent).testID("join-same")
                    Button("No, a different code") {
                        Task {
                            _ = await model.attempt { try await model.client.joinConfirm(sameCode: false) }
                            step = .failed(String(localized: "Join cancelled. If a code appeared that you did not expect, another device may be posing as yours."))
                        }
                    }.buttonStyle(.bordered).testID("join-different")
                }
            }
            Button("Cancel") {
                Task { _ = try? await model.client.joinConfirm(sameCode: false); step = .welcome }
            }.buttonStyle(.bordered).testID("join-cancel")
        }
        .task {
            // The daemon keeps the code while it waits; when it stops without us being a member, it was denied or failed.
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                await model.refresh()
                guard let s = model.status else { continue }
                switch Onboarding.joinState(s) {
                case .joined: return                    // RootView switches to the main window
                case .waiting: break
                case .ended:
                    step = .failed(String(localized: "The other device did not approve this device, or the request timed out. Check the address and try again."))
                    return
                }
            }
        }
    }
}

// MARK: restore

struct RestoreView: View {
    @ObservedObject var model: AppModel
    @Binding var step: OnboardingView.Step
    @State private var text = ""
    @State private var busy = false

    private var check: RecoveryPhrase.Check { RecoveryPhrase.check(text) }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Restore from your recovery phrase").font(.largeTitle.weight(.bold))
            Text("Enter your 24 words. This brings back your identity, not your data: there is no server holding a copy. Your passwords come back from an encrypted backup (Passwords > Import backup) once you are in.")
                .foregroundStyle(.secondary)
            TextEditor(text: $text)
                .font(.system(.body, design: .monospaced))
                .frame(height: 110)
                .padding(6)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color(nsColor: .separatorColor)))
                .accessibilityLabel("Recovery phrase")
                .testID("restore-phrase")
            HStack {
                if let m = RecoveryPhrase.message(check) {
                    Text(m).font(.callout).foregroundStyle(.red).testID("restore-message")
                } else if check == .valid {
                    Label("24 words", systemImage: "checkmark.circle.fill").font(.callout).foregroundStyle(.green)
                }
                Spacer()
            }
            HStack {
                Button("Back") { step = .welcome }.buttonStyle(.bordered).testID("restore-back")
                Spacer()
                Button("Restore") {
                    Task {
                        busy = true
                        if let p = RecoveryPhrase.normalized(text) { _ = await model.restore(phrase: p) }
                        busy = false
                    }
                }
                .buttonStyle(.borderedProminent).disabled(check != .valid || busy).testID("restore-go")
            }
        }
    }
}

// MARK: banner

struct BannerView: View {
    let banner: AppModel.Banner
    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: banner.isError ? "exclamationmark.circle.fill" : "checkmark.circle.fill")
            Text(banner.text).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .font(.callout)
        .foregroundStyle(banner.isError ? Color.red : Color.green)
        .padding(10)
        .background((banner.isError ? Color.red : Color.green).opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
        .accessibilityElement(children: .combine)
        .testID("banner")
    }
}
