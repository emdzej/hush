import SwiftUI
import UniformTypeIdentifiers

struct OnboardingView: View {
    @EnvironmentObject var model: AppModel
    @State private var address = ""
    @State private var identityName = ""
    @State private var restoring = false
    @State private var phraseInput = ""
    @State private var wroteItDown = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let phrase = model.recoveryPhrase {
                        RecoveryPhrase(phrase: phrase, confirmed: $wroteItDown) { model.recoveryPhrase = nil }
                    } else if let code = model.status?.joiningCode {
                        JoiningCode(model: model, code: code)
                    } else {
                        welcome
                    }
                }
                .padding()
            }
            .background { ZStack { Brand.background; MeshWatermark(tint: Brand.accent) }.ignoresSafeArea() }
            .navigationTitle(model.recoveryPhrase == nil ? String(localized: "Welcome") : String(localized: "Recovery phrase"))
        }
    }

    @ViewBuilder private var welcome: some View {
        Text("Copy here. Paste there. Tell no one.").font(.title2.bold())
        Text("Your clipboard and passwords, shared between your own devices. No server, no account.")
            .foregroundStyle(Brand.secondaryText)

        Card {
            VStack(alignment: .leading, spacing: 8) {
                Text("This is my first device").font(.headline)
                Text("Create a new identity. You will get a 24-word recovery phrase.").font(.subheadline).foregroundStyle(Brand.secondaryText)
                TextField("Identity name, e.g. your name", text: $identityName)
                    .textFieldStyle(.roundedBorder).textContentType(.name)
                Text("Your other devices see this name when they join.").font(.caption).foregroundStyle(Brand.secondaryText)
                Button("Create identity") { Task { await model.createIdentity(name: identityName) } }
                    .buttonStyle(.borderedProminent)
                    .disabled(identityName.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }

        Card {
            VStack(alignment: .leading, spacing: 10) {
                Text("Join my other devices").font(.headline)
                let found = model.discovered.filter { !$0.net.isEmpty }
                if found.isEmpty {
                    Label("Looking on your network…", systemImage: "antenna.radiowaves.left.and.right")
                        .font(.subheadline).foregroundStyle(Brand.secondaryText)
                }
                ForEach(found) { d in
                    Button {
                        Task { await model.join(addresses: d.addrs) }
                    } label: {
                        HStack {
                            Image(systemName: "laptopcomputer")
                            VStack(alignment: .leading) {
                                Text(d.identityName.isEmpty ? String(localized: "Unnamed identity") : d.identityName).font(.body.weight(.semibold))
                                Text("via \(d.name)").font(.caption).foregroundStyle(Brand.secondaryText)
                            }
                            Spacer(); Image(systemName: "chevron.right").font(.caption)
                        }
                    }
                    .buttonStyle(.bordered)
                }
                Divider()
                Text("Or enter an address").font(.subheadline).foregroundStyle(Brand.secondaryText)
                HStack {
                    TextField("host:port", text: $address)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.numbersAndPunctuation)
                        .textFieldStyle(.roundedBorder)
                    Button("Join") { Task { await model.join(addresses: [address.trimmingCharacters(in: .whitespaces)]) } }
                        .disabled(address.isEmpty)
                }
            }
        }

        Button(restoring ? String(localized: "Cancel") : String(localized: "I lost all my devices")) { restoring.toggle() }.font(.footnote)
        if restoring {
            Card {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Enter your 24-word recovery phrase").font(.subheadline)
                    TextEditor(text: $phraseInput).frame(height: 90).textInputAutocapitalization(.never).autocorrectionDisabled()
                    TextField("Identity name", text: $identityName).textFieldStyle(.roundedBorder)
                    Button("Restore identity") { Task { await model.restore(phrase: phraseInput, name: identityName); phraseInput = "" } }
                        .buttonStyle(.borderedProminent).disabled(phraseInput.split(separator: " ").count < 24)
                    Text("Then import an encrypted backup from Settings to bring your passwords back.")
                        .font(.caption).foregroundStyle(Brand.secondaryText)
                }
            }
        }
    }
}

struct RecoveryPhrase: View {
    let phrase: String
    @Binding var confirmed: Bool
    let done: () -> Void
    /// The screen is being recorded, mirrored or shared: the words are hidden meanwhile (L29). There is no file to
    /// save them to on iPhone, as the system's file picker offers iCloud Drive (L11, L29).
    @State private var captured = UIScreen.main.isCaptured
    var body: some View {
        Text("Write these 24 words down on paper and keep them somewhere safe. They are shown only once, and nobody can recover your data without them.")
            .foregroundStyle(Brand.secondaryText)
        Group {
            if captured {
                Text("The screen is being recorded or shared, so the words are hidden. Stop it to see them.")
                    .foregroundStyle(.orange).frame(maxWidth: .infinity, minHeight: 180)
            } else {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .leading), count: 3), spacing: 10) {
                    ForEach(Fmt.numberedWords(phrase), id: \.0) { n, w in
                        Text("\(n). \(w)").font(.system(.callout, design: .monospaced)).lineLimit(1).minimumScaleFactor(0.7)
                    }
                }
            }
        }
        .padding().background(Brand.card, in: RoundedRectangle(cornerRadius: 14))
        .onReceive(NotificationCenter.default.publisher(for: UIScreen.capturedDidChangeNotification)) { _ in captured = UIScreen.main.isCaptured }
        Toggle("I have written them down", isOn: $confirmed)
        Button("Continue", action: done).buttonStyle(.borderedProminent).disabled(!confirmed)
    }
}

struct JoiningCode: View {
    @ObservedObject var model: AppModel
    let code: String
    var body: some View {
        VStack(spacing: 14) {
            Text("Check this code on your other device").font(.headline)
            Text(code).font(.system(size: 44, weight: .bold, design: .monospaced)).foregroundStyle(Brand.accent)
            Text("Approve this device there only if the code matches exactly.").font(.subheadline).foregroundStyle(Brand.secondaryText).multilineTextAlignment(.center)
            // The same check from this side: a device posing as yours shows a different code, or none at all.
            if model.status?.joinConfirmed == true {
                ProgressView("Confirmed. Waiting for approval on the other device.")
            } else {
                Text("Does your other device show this code?").font(.headline)
                if model.status?.joinGranted == true {
                    Text("The other device approved. Confirm the code here to finish.").font(.subheadline).foregroundStyle(Brand.secondaryText)
                }
                Button("Yes, the same code") { Task { await model.joinConfirm(true) } }.buttonStyle(.borderedProminent)
                Button("No, a different code") { Task { await model.joinConfirm(false) } }.buttonStyle(.bordered)
            }
        }
        .frame(maxWidth: .infinity).padding(.top, 40)
    }
}

/// The recovery phrase as a plain-text document, for the system save sheet.

