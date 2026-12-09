import SwiftUI
import HushKit

// Wi-Fi networks in the vault: the detail with its join QR code, the add/edit form, and the bundled `hush` CLI for
// joining and importing (the same Rust code as on Linux and Windows: networksetup, the system keychain).

// MARK: detail

struct WifiDetail: View {
    let id: String
    let entry: VaultEntry
    let network: WifiNetwork
    @ObservedObject var model: AppModel
    @State private var reveal = false
    /// The QR encodes the password: drawn only when asked for, and for a minute (M18).
    @State private var showQR = false
    @State private var share: WifiShare?
    @State private var joining = false

    init(id: String, entry: VaultEntry, network: WifiNetwork, model: AppModel, share: WifiShare? = nil) {
        self.id = id; self.entry = entry; self.network = network; self.model = model
        _share = State(initialValue: share)
    }

    var body: some View {
        Form {
            Section {
                LabeledContent("Network") {
                    HStack {
                        Text(network.ssid).textSelection(.enabled).testID("wifi-ssid")
                        Button { copyPlain(network.ssid) } label: { Image(systemName: "doc.on.doc") }
                            .buttonStyle(.borderless).accessibilityLabel("Copy network name").testID("wifi-copy-ssid")
                    }
                }
                LabeledContent("Security") { Text(network.security.label) }
                if network.hidden { LabeledContent("Hidden network") { Text("Yes") } }
                if network.security != .none {
                    LabeledContent("Password") {
                        HStack {
                            if reveal {
                                Text(entry.password).font(.system(.body, design: .monospaced)).textSelection(.enabled).testID("wifi-password-revealed")
                            } else {
                                Text(Display.mask(max(8, min(entry.password.count, 24)))).accessibilityLabel("Password, hidden")
                            }
                            Button { reveal.toggle() } label: { Image(systemName: reveal ? "eye.slash" : "eye") }
                                .buttonStyle(.borderless).accessibilityLabel(reveal ? String(localized: "Hide password") : String(localized: "Show password"))
                                .testID("wifi-reveal")
                            Button { Paster.copySecret(entry.password); model.show(String(localized: "Password copied; it clears in 30 seconds")) } label: { Image(systemName: "doc.on.doc") }
                                .buttonStyle(.borderless).accessibilityLabel("Copy password").testID("wifi-copy-password")
                        }
                        .secretOnScreen(reveal, model)
                    }
                }
            }
            Section {
                VStack(spacing: 10) {
                    if !showQR {
                        Button("Show QR code") { showQR = true }.testID("wifi-show-qr")
                            .frame(height: 60)
                    } else if let s = share {
                        QRView(size: s.qrSize, modules: s.modules).frame(width: 200, height: 200)
                            .accessibilityLabel("QR code to join \(network.ssid)").testID("wifi-qr")
                            .secretOnScreen(true, model)
                            .task { try? await Task.sleep(for: .seconds(60)); showQR = false }
                    } else {
                        ProgressView().frame(width: 200, height: 200)
                    }
                    Text("Point a phone's camera at this code to join.").font(.callout).foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity)
            }
            Section {
                HStack {
                    Button(joining ? String(localized: "Joining…") : String(localized: "Join on this Mac")) { Task { await join() } }
                        .disabled(joining).testID("wifi-join")
                    Spacer()
                }
            }
            if !entry.notes.isEmpty {
                Section("Notes") { Text(entry.notes).textSelection(.enabled) }
            }
        }
        .formStyle(.grouped)
        .task(id: id) { if share == nil { share = try? await model.client.vaultWifi(query: id) } }
        .onDisappear { share = nil; reveal = false }
    }

    private func join() async {
        joining = true
        defer { joining = false }
        if await model.attempt({ try await HushCLI.run(["wifi", "join", id]) }) != nil {
            model.show(String(localized: "Joining \(network.ssid)"))
        }
    }

    private func copyPlain(_ s: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(s, forType: .string)
        model.show(String(localized: "Copied"))
    }
}

/// A QR code drawn module by module, dark on white with a 4-module quiet zone (cameras need both, in dark mode too).
struct QRView: View {
    let size: Int
    let modules: [Bool]

    var body: some View {
        Canvas { ctx, area in
            let n = CGFloat(size + 8)
            let m = min(area.width, area.height) / n
            ctx.fill(Path(CGRect(origin: .zero, size: area)), with: .color(.white))
            for y in 0..<size {
                for x in 0..<size where modules[y * size + x] {
                    ctx.fill(Path(CGRect(x: (CGFloat(x) + 4) * m, y: (CGFloat(y) + 4) * m, width: m + 0.5, height: m + 0.5)), with: .color(.black))
                }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .opacity(modules.count == size * size ? 1 : 0)
    }
}

// MARK: add / edit

struct WifiFormView: View {
    @ObservedObject var model: AppModel
    /// nil: add a new network.
    let editing: String?
    var done: (String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var input = EntryInput(wifi: WifiNetwork())
    @State private var showPassword = false
    @State private var loaded = false
    @State private var saving = false

    private var network: Binding<WifiNetwork> {
        Binding(get: { input.wifi ?? WifiNetwork() }, set: { input.wifi = $0 })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Text(editing == nil ? String(localized: "Add a Wi-Fi network") : String(localized: "Edit Wi-Fi network")).font(.title2.weight(.semibold))
            FormGrid {
                FormRow(label: "Network name") {
                    TextField(text: network.ssid, prompt: Text("")) { Text("Network name") }.testID("wifi-form-ssid")
                }
                FormRow(label: "Security") {
                    Picker(selection: network.security) {
                        ForEach(WifiNetwork.Security.allCases) { Text($0.label).tag($0) }
                    } label: { Text("Security") }
                    .labelsHidden().fixedSize().testID("wifi-form-security")
                }
                if network.wrappedValue.security != .none {
                    FormRow(label: "Password") {
                        if showPassword { TextField(text: $input.password, prompt: Text("")) { Text("Password") }.testID("wifi-form-password") }
                        else { SecureField(text: $input.password, prompt: Text("")) { Text("Password") }.testID("wifi-form-password") }
                        Button { showPassword.toggle() } label: { Image(systemName: showPassword ? "eye.slash" : "eye").frame(width: 18) }
                            .buttonStyle(.borderless).accessibilityLabel(showPassword ? String(localized: "Hide password") : String(localized: "Show password"))
                    }
                }
                FormRow(label: "") {
                    Toggle("Hidden network", isOn: network.hidden).testID("wifi-form-hidden")
                }
                FormRow(label: "Notes", top: true) {
                    NotesEditor(text: $input.notes).testID("wifi-form-notes")
                }
            }
            HStack(spacing: 8) {
                Button("Read QR code") { Task { await readQR() } }.testID("wifi-form-qr")
                    .help("Reads a Wi-Fi QR code from an image on the clipboard, such as a photo or a screenshot of it")
                if editing == nil {
                    Button("From this Mac…") { Task { await fromThisMac() } }.testID("wifi-form-from-mac")
                        .help("Reads the password of a network this Mac has joined; macOS asks for your password first")
                }
            }
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).testID("wifi-form-cancel")
                Spacer()
                Button("Save") { Task { await save() } }
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                    .disabled(!input.isSavable || saving).testID("wifi-form-save")
            }
        }
        .padding(24).frame(width: 520)
        .task {
            guard !loaded else { return }
            loaded = true
            if let id = editing, let e = try? await model.client.vaultGet(query: id) { input = EntryInput(e) }
        }
    }

    private func readQR() async {
        guard let text = QRCode.read(from: .general),
              let scan = try? await model.client.wifiParse(text) else {
            model.show(String(localized: "No Wi-Fi QR code on the clipboard. Copy an image of it, then try again."), error: true)
            return
        }
        input.wifi = WifiNetwork(ssid: scan.ssid, security: WifiNetwork.Security(rawValue: scan.security) ?? .wpa, hidden: scan.hidden)
        input.password = scan.password
        model.show(String(localized: "Network read from the QR code"))
    }

    /// The system keeps Wi-Fi passwords in the keychain and asks before handing one out.
    private func fromThisMac() async {
        let ssid = network.wrappedValue.ssid.trimmingCharacters(in: .whitespaces)
        guard !ssid.isEmpty else {
            model.show(String(localized: "Type the network's name first, then read its password from this Mac."), error: true)
            return
        }
        guard let out = await model.attempt({ try await HushCLI.run(["wifi", "import", ssid]) }) else { return }
        await model.refresh()
        model.show(out.trimmingCharacters(in: .whitespacesAndNewlines))
        done(nil)
        dismiss()
    }

    private func save() async {
        saving = true
        defer { saving = false }
        let id: String?
        if let existing = editing { id = await model.attempt { try await model.client.vaultUpdate(query: existing, input) } }
        else { id = await model.attempt { try await model.client.vaultAdd(input) } }
        guard let id else { return }
        await model.refresh()
        model.show(editing == nil ? String(localized: "Network added") : String(localized: "Network saved"))
        done(id)
        dismiss()
    }
}

// MARK: the bundled CLI

enum HushCLI {
    struct Failed: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    static func locate() -> URL? {
        DaemonLauncher.locate()?.deletingLastPathComponent().appendingPathComponent("hush")
    }

    /// Run `hush <args>` against this app's daemon; its output, or its error message as the thrown error.
    static func run(_ args: [String]) async throws -> String {
        guard let exe = locate(), FileManager.default.isExecutableFile(atPath: exe.path) else {
            throw Failed(message: String(localized: "The hush command is missing from Hush.app"))
        }
        return try await withCheckedThrowingContinuation { cont in
            let p = Process()
            p.executableURL = exe
            p.arguments = ["--data-dir", HushPaths.dataDir()] + args
            let out = Pipe(), err = Pipe()
            p.standardOutput = out
            p.standardError = err
            p.terminationHandler = { proc in
                let o = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                let e = String(decoding: err.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                if proc.terminationStatus == 0 { cont.resume(returning: o) }
                else {
                    let msg = e.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "hush: ", with: "")
                    cont.resume(throwing: Failed(message: msg.isEmpty ? o : msg))
                }
            }
            do { try p.run() } catch { cont.resume(throwing: error) }
        }
    }
}
