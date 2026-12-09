import SwiftUI
import HushKit
import UniformTypeIdentifiers

struct PasswordsView: View {
    @ObservedObject var model: AppModel
    @State private var query = ""
    @State private var selected: String?
    @State private var form: LoginForm.Mode?
    @State private var transfer: Transfer?
    @State private var csvImported: (count: Int, url: URL)?

    enum Transfer: Identifiable { case export, importBackup(URL)
        var id: String { switch self { case .export: "export"; case .importBackup: "import" } } }

    private var shown: [EntrySummary] { Display.filter(model.logins, query: query) }

    var body: some View {
        HSplitView {
            Group {
                if shown.isEmpty {
                    VStack(spacing: 10) {
                        Image(systemName: "key").font(.largeTitle).foregroundStyle(.secondary)
                        Text(model.logins.isEmpty ? String(localized: "No passwords yet") : String(localized: "No matches")).font(.headline)
                        if model.logins.isEmpty {
                            Text("Add one with +, or bring them in from an Apple Passwords export.").foregroundStyle(.secondary)
                            Button("Import from Apple Passwords…") { Task { await importCSV() } }
                        }
                    }
                    .multilineTextAlignment(.center).padding().frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(shown, selection: $selected) { e in
                        HStack(spacing: 8) {
                            if e.wifi { Image(systemName: "wifi").foregroundStyle(.secondary).frame(width: 18) }
                            VStack(alignment: .leading, spacing: 2) {
                                Text(e.title).lineLimit(1)
                                Text(e.wifi ? String(localized: "Wi-Fi network") : e.subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        .padding(.vertical, 2)
                        .accessibilityLabel(e.wifi ? String(localized: "\(e.title), Wi-Fi network") : "\(e.title), \(e.subtitle)")
                        .testID("login-\(e.title)")
                    }
                    .listStyle(.inset)
                }
            }
            .frame(minWidth: 260, idealWidth: 320, maxWidth: 480)
            Group {
                if let id = selected, model.logins.contains(where: { $0.id == id }) {
                    LoginDetail(id: id, model: model, edit: { form = model.logins.first { $0.id == id }?.wifi == true ? .editWifi(id: id) : .edit(id: id) },
                                deleted: { selected = nil })
                        .id(id)
                } else {
                    Text("Select a login").foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .frame(minWidth: 340, maxWidth: .infinity)
        }
        .searchable(text: $query, prompt: "Search logins")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Menu {
                    Button("Add login") { form = .add }.testID("login-add-login")
                    Button("Add Wi-Fi network") { form = .addWifi }.testID("wifi-add")
                } label: { Label("Add login", systemImage: "plus") } primaryAction: { form = .add }
                .testID("login-add")
                Menu {
                    Button("Import from Apple Passwords (CSV)…") { Task { await importCSV() } }.testID("import-csv")
                    Button("Import a Hush backup…") { importBackup() }.testID("import-backup")
                    Button("Export an encrypted backup…") { transfer = .export }.testID("export-backup")
                } label: { Label("More", systemImage: "ellipsis.circle") }
                .testID("logins-more")
            }
        }
        .sheet(item: $form) { mode in
            switch mode {
            case .addWifi: WifiFormView(model: model, editing: nil) { id in if let id { selected = id } }
            case .editWifi(let id): WifiFormView(model: model, editing: id) { _ in }
            default: LoginFormView(model: model, mode: mode) { id in if let id { selected = id } }
            }
        }
        .sheet(item: $transfer) { t in
            switch t {
            case .export: ExportSheet(model: model)
            case .importBackup(let url): ImportBackupSheet(model: model, url: url)
            }
        }
        .alert("Imported \(csvImported?.count ?? 0) logins", isPresented: Binding(get: { csvImported != nil }, set: { if !$0 { csvImported = nil } })) {
            Button("Move the CSV to the Trash") {
                if let u = csvImported?.url { try? FileManager.default.trashItem(at: u, resultingItemURL: nil) }
                csvImported = nil
            }.testID("csv-trash")
            Button("Keep it", role: .cancel) { csvImported = nil }.testID("csv-keep")
        } message: {
            Text("The CSV holds every password in plain text. Delete it now unless you need it.")
        }
    }

    private func importCSV() async {
        guard let url = Files.open(message: String(localized: "Choose the CSV exported from Apple Passwords"), types: [.commaSeparatedText, .plainText]),
              let data = await model.attempt({ try Data(contentsOf: url) }),
              let n = await model.attempt({ try await model.client.importCSV(data) }) else { return }
        await model.refresh()
        csvImported = (n, url)
    }

    private func importBackup() {
        guard let url = Files.open(message: String(localized: "Choose a Hush backup (.hush)")) else { return }
        transfer = .importBackup(url)
    }
}

// MARK: detail

struct LoginDetail: View {
    let id: String
    @ObservedObject var model: AppModel
    var edit: () -> Void
    var deleted: () -> Void
    @State private var entry: VaultEntry?
    @State private var reveal = false
    @State private var confirmDelete = false

    var body: some View {
        VStack(spacing: 0) {
            if let e = entry, let w = e.wifi {
                WifiDetail(id: id, entry: e, network: w, model: model)
                    .navigationSubtitle(e.title)
                HStack {
                    Button("Edit") { edit() }.testID("login-edit")
                    Button("Delete…", role: .destructive) { confirmDelete = true }.testID("login-delete")
                    Spacer()
                }
                .padding(14)
            } else if let e = entry {
                Form {
                    Section {
                        LabeledContent("Website") {
                            HStack {
                                Text(e.url.isEmpty ? "—" : e.url).textSelection(.enabled)
                                // Web addresses only: an entry synced from another device must not launch any other URL handler (L30).
                                if let u = URL(string: e.url.contains("://") ? e.url : "https://" + e.url), !e.url.isEmpty,
                                   let scheme = u.scheme?.lowercased(), scheme == "https" || scheme == "http" {
                                    Button { NSWorkspace.shared.open(u) } label: { Image(systemName: "arrow.up.right.square") }
                                        .buttonStyle(.borderless).accessibilityLabel("Open website").testID("login-open")
                                }
                            }
                        }
                        if !(e.username.isEmpty && e.password.isEmpty && !e.fields.isEmpty) {
                            LabeledContent("Username") {
                                HStack {
                                    Text(e.username.isEmpty ? "—" : e.username).textSelection(.enabled)
                                    Button { copyPlain(e.username) } label: { Image(systemName: "doc.on.doc") }
                                        .buttonStyle(.borderless).accessibilityLabel("Copy username").testID("login-copy-user")
                                }
                            }
                            LabeledContent("Password") {
                                HStack {
                                    if reveal {
                                        Text(e.password).font(.system(.body, design: .monospaced)).textSelection(.enabled).testID("login-password-revealed")
                                    } else {
                                        // Masked: the accessibility value must not carry the password.
                                        Text(Display.mask(max(8, min(e.password.count, 24))))
                                            .accessibilityLabel("Password, hidden").testID("login-password-masked")
                                    }
                                    Button { reveal.toggle() } label: { Image(systemName: reveal ? "eye.slash" : "eye") }
                                        .buttonStyle(.borderless).accessibilityLabel(reveal ? String(localized: "Hide password") : String(localized: "Show password")).testID("login-reveal")
                                    Button { Paster.copySecret(e.password); model.show(String(localized: "Password copied; it clears in 30 seconds")) } label: { Image(systemName: "doc.on.doc") }
                                        .buttonStyle(.borderless).accessibilityLabel("Copy password").testID("login-copy-password")
                                }
                                .secretOnScreen(reveal, model)
                            }
                        }
                    }
                    if !e.fields.isEmpty {
                        Section {
                            ForEach(Array(e.fields.enumerated()), id: \.offset) { i, f in
                                FieldDetailRow(field: f, index: i, model: model)
                            }
                        }
                    }
                    if !e.otp.isEmpty {
                        Section { OneTimeCodeRow(id: id, model: model) }
                    }
                    if !e.notes.isEmpty {
                        Section("Notes") { Text(e.notes).textSelection(.enabled) }
                    }
                }
                .formStyle(.grouped)
                .navigationSubtitle(e.title)
                HStack {
                    Button("Edit") { edit() }.testID("login-edit")
                    Button("Delete…", role: .destructive) { confirmDelete = true }.testID("login-delete")
                    Spacer()
                }
                .padding(14)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: id) { reveal = false; entry = try? await model.client.vaultGet(query: id) }
        .onChange(of: model.logins) { Task { entry = try? await model.client.vaultGet(query: id) } }
        .onDisappear { entry = nil; reveal = false }   // let go of the secret as soon as the pane is gone
        .alert("Delete “\(entry?.title ?? "this login")”?", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) {
                Task {
                    if await model.attempt({ try await model.client.vaultRemove(query: id) }) != nil {
                        await model.refresh(); model.show(String(localized: "Deleted")); deleted()
                    }
                }
            }.testID("login-delete-confirm")
            Button("Cancel", role: .cancel) {}.testID("login-delete-cancel")
        } message: {
            Text("It is removed from all your devices. A backup you made earlier still has it.")
        }
    }

    private func copyPlain(_ s: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(s, forType: .string)
        model.show(String(localized: "Copied"))
    }
}

/// One extra field in the detail pane: its value with a copy button; a secret one is masked until revealed and is
/// copied like a password (cleared from the clipboard after 30 seconds).
struct FieldDetailRow: View {
    let field: EntryField
    let index: Int
    @ObservedObject var model: AppModel
    @State private var reveal = false

    var body: some View {
        LabeledContent(field.label) {
            HStack {
                if field.secret && !reveal {
                    Text(Display.mask(max(8, min(field.value.count, 24))))
                        .accessibilityLabel(String(localized: "\(field.label), hidden")).testID("login-field-masked-\(index)")
                } else {
                    Text(field.value.isEmpty ? "—" : field.value).font(field.secret ? .system(.body, design: .monospaced) : .body)
                        .textSelection(.enabled).testID("login-field-value-\(index)")
                }
                if field.secret {
                    Button { reveal.toggle() } label: { Image(systemName: reveal ? "eye.slash" : "eye") }
                        .buttonStyle(.borderless).accessibilityLabel(reveal ? String(localized: "Hide value") : String(localized: "Show value"))
                        .testID("login-field-reveal-\(index)")
                }
                Button { copy() } label: { Image(systemName: "doc.on.doc") }
                    .buttonStyle(.borderless).accessibilityLabel(String(localized: "Copy \(field.label)")).testID("login-field-copy-\(index)")
            }
            .secretOnScreen(field.secret && reveal, model)
        }
    }

    private func copy() {
        if field.secret {
            Paster.copySecret(field.value)
            model.show(String(localized: "\(field.label) copied; it clears in 30 seconds"))
        } else {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(field.value, forType: .string)
            model.show(String(localized: "Copied"))
        }
    }
}

// MARK: add / edit

struct LoginFormView: View {
    @ObservedObject var model: AppModel
    let mode: LoginForm.Mode
    /// The kind an added entry starts as.
    var start = EntryField.Preset.login
    var done: (String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var input = EntryInput()
    @State private var preset = EntryField.Preset.login
    @State private var showPassword = false
    @State private var loaded = false
    @State private var saving = false

    /// Username, password and one-time code: shown for a login, hidden for a key or other credential that has none.
    private var showsLogin: Bool { preset == .login }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Text(mode.isAdd ? String(localized: "Add a login") : String(localized: "Edit login")).font(.title2.weight(.semibold))
            if mode.isAdd {
                Picker(selection: $preset) {
                    Text("Login").tag(EntryField.Preset.login)
                    Text("API key").tag(EntryField.Preset.apiKey)
                    Text("Other").tag(EntryField.Preset.other)
                } label: { Text("Kind") }
                .pickerStyle(.segmented).labelsHidden().fixedSize().testID("form-kind")
                .onChange(of: preset) { _, p in
                    // Swap the suggested fields only while the user has not typed into them.
                    if input.fields.allSatisfy({ $0.value.isEmpty }) { input.fields = p.fields }
                    if p != .login { input.username = ""; input.password = ""; input.otp = "" }
                }
            }
            FormGrid {
                FormRow(label: "Title") { TextField(text: $input.title, prompt: Text("")) { Text("Title") }.testID("form-title") }
                FormRow(label: "Website") { TextField(text: $input.url, prompt: Text("")) { Text("Website") }.testID("form-url") }
                if showsLogin {
                    FormRow(label: "Username") { TextField(text: $input.username, prompt: Text("")) { Text("Username") }.testID("form-username") }
                    FormRow(label: "Password") {
                        if showPassword { TextField(text: $input.password, prompt: Text("")) { Text("Password") }.testID("form-password") }
                        else { SecureField(text: $input.password, prompt: Text("")) { Text("Password") }.testID("form-password") }
                        Button { showPassword.toggle() } label: { Image(systemName: showPassword ? "eye.slash" : "eye").frame(width: 18) }
                            .buttonStyle(.borderless).accessibilityLabel(showPassword ? String(localized: "Hide password") : String(localized: "Show password"))
                        Button("Generate") { input.password = PasswordGenerator.generate(); showPassword = true }
                            .testID("form-generate")
                    }
                    FormRow(label: "One-time code") {
                        SecureField(text: $input.otp, prompt: Text("otpauth:// link or setup key")) { Text("One-time code") }
                            .testID("form-otp")
                        if !input.otp.isEmpty {
                            Button { input.otp = "" } label: { Image(systemName: "xmark.circle.fill").frame(width: 18) }
                                .buttonStyle(.borderless).accessibilityLabel("Remove one-time code").testID("form-otp-clear")
                        }
                        Button("Read QR code") { readQR() }.testID("form-otp-qr")
                            .help("Reads a QR code from an image on the clipboard, such as a screenshot of the site's setup page")
                    }
                }
                FieldRows(fields: $input.fields)
                FormRow(label: "Notes", top: true) { NotesEditor(text: $input.notes).testID("form-notes") }
            }
            if let problem = input.fieldProblem {
                Text(problem).font(.callout).foregroundStyle(.red).testID("form-field-problem")
            }
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).testID("form-cancel")
                Spacer()
                Button("Save") { Task { await save() } }
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                    .disabled(!input.isSavable || saving).testID("form-save")
            }
        }
        .padding(24).frame(width: 560)
        .task {
            guard !loaded else { return }
            loaded = true
            if mode.isAdd { preset = start; input.fields = start.fields }
            if case .edit(let id) = mode, let e = try? await model.client.vaultGet(query: id) {
                input = EntryInput(e)
                // A key or other credential: no login rows unless it has a username, password or code.
                preset = e.username.isEmpty && e.password.isEmpty && e.otp.isEmpty && !e.fields.isEmpty ? .other : .login
            }
        }
    }

    /// A QR code in an image on the clipboard (take a screenshot of the site's setup page with ⌃⇧⌘4).
    private func readQR() {
        if let s = QRCode.read(from: .general), s.lowercased().hasPrefix("otpauth://") {
            input.otp = s
            model.show(String(localized: "One-time code read from the QR code"))
        } else {
            model.show(String(localized: "No one-time code QR on the clipboard. Copy a screenshot of it (⌃⇧⌘4), then try again."), error: true)
        }
    }

    private func save() async {
        saving = true
        defer { saving = false }
        let id: String?
        switch mode {
        case .add, .addWifi: id = await model.attempt { try await model.client.vaultAdd(input) }
        case .edit(let existing), .editWifi(let existing): id = await model.attempt { try await model.client.vaultUpdate(query: existing, input) }
        }
        guard let id else { return }
        await model.refresh()
        model.show(mode.isAdd ? String(localized: "Login added") : String(localized: "Login saved"))
        done(id)
        dismiss()
    }
}

enum LoginForm {
    enum Mode: Identifiable {
        case add, edit(id: String), addWifi, editWifi(id: String)
        var id: String {
            switch self { case .add: "add"; case .edit(let i): "edit-\(i)"; case .addWifi: "add-wifi"; case .editWifi(let i): "edit-wifi-\(i)" }
        }
        var isAdd: Bool { if case .add = self { true } else { false } }
    }
}

// MARK: backup

struct ExportSheet: View {
    @ObservedObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var a = ""
    @State private var b = ""
    @State private var busy = false

    private var problem: PassphraseCheck.Problem? { PassphraseCheck.validate(a, b) }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Export an encrypted backup").font(.title2.weight(.semibold))
            Text("The file holds every login, encrypted with this passphrase. Together with your 24 recovery words it restores everything if you lose every device. Nobody can recover the passphrase for you.")
                .foregroundStyle(.secondary)
            SecureField("Passphrase", text: $a).textFieldStyle(.roundedBorder).testID("export-pass1")
            SecureField("Repeat passphrase", text: $b).textFieldStyle(.roundedBorder).testID("export-pass2")
            if let p = problem, !a.isEmpty || !b.isEmpty {
                Text(PassphraseCheck.message(p)).font(.callout).foregroundStyle(.red).testID("export-problem")
            }
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).testID("export-cancel")
                Spacer()
                Button("Choose where to save…") { Task { await export() } }
                    .buttonStyle(.borderedProminent).disabled(problem != nil || busy).testID("export-go")
            }
        }
        .padding(22).frame(width: 460)
    }

    private func export() async {
        busy = true
        defer { busy = false }
        guard let url = Files.save(suggested: String(localized: "Hush backup.hush"), message: String(localized: "Save the encrypted backup")),
              let data = await model.attempt({ try await model.client.exportEncrypted(passphrase: a) }) else { return }
        if await model.attempt({ try Files.writePrivate(data, to: url) }) != nil {
            model.show("Saved \(url.lastPathComponent)")
            dismiss()
        }
    }
}

struct ImportBackupSheet: View {
    @ObservedObject var model: AppModel
    let url: URL
    @Environment(\.dismiss) private var dismiss
    @State private var pass = ""
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Import a backup").font(.title2.weight(.semibold))
            Text("Enter the passphrase you chose when you made “\(url.lastPathComponent)”. Logins already in Hush are kept; the backup's logins are added.")
                .foregroundStyle(.secondary)
            SecureField("Passphrase", text: $pass).textFieldStyle(.roundedBorder).testID("import-pass")
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).testID("import-cancel")
                Spacer()
                Button("Import") { Task { await run() } }
                    .buttonStyle(.borderedProminent).disabled(pass.isEmpty || busy).keyboardShortcut(.defaultAction).testID("import-go")
            }
        }
        .padding(22).frame(width: 460)
    }

    private func run() async {
        busy = true
        defer { busy = false }
        guard let data = await model.attempt({ try Data(contentsOf: url) }),
              let n = await model.attempt({ try await model.client.importEncrypted(data, passphrase: pass) }) else { return }
        await model.refresh()
        model.show(String(localized: "Imported \(n) logins"))
        dismiss()
    }
}

// MARK: one-time code

/// The current code, counting down to the next one. hushd computes it; nothing here is stored.
struct OneTimeCodeRow: View {
    let id: String
    @ObservedObject var model: AppModel
    @State private var code: OtpCode?
    @State private var problem: String?

    var body: some View {
        LabeledContent("One-time code") {
            HStack(spacing: 10) {
                if let c = code {
                    Text(c.grouped).font(.system(.title3, design: .monospaced).weight(.semibold)).textSelection(.enabled)
                        .testID("login-otp-code")
                    Gauge(value: Double(c.remaining), in: 0...Double(max(c.period, 1))) { EmptyView() }
                        .gaugeStyle(.accessoryCircularCapacity).scaleEffect(0.5).frame(width: 22, height: 22)
                        .tint(c.remaining <= 5 ? .orange : .accentColor)
                        .accessibilityLabel(String(localized: "\(c.remaining) seconds left"))
                    Button { Paster.copySecret(c.code); model.show(String(localized: "Code copied; it clears in 30 seconds")) } label: { Image(systemName: "doc.on.doc") }
                        .buttonStyle(.borderless).accessibilityLabel("Copy code").testID("login-otp-copy")
                } else if let p = problem {
                    Text(p).foregroundStyle(.secondary)
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        }
        .task(id: id) {
            // Fetch a code, count it down locally, fetch the next one when it runs out.
            while !Task.isCancelled {
                do { code = try await model.client.vaultCode(query: id); problem = nil }
                catch { code = nil; problem = error.localizedDescription }
                guard var c = code else { try? await Task.sleep(for: .seconds(5)); continue }
                while c.remaining > 0 && !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(1))
                    c.remaining -= 1
                    if c.remaining > 0 { code = c }
                }
            }
        }
        .onDisappear { code = nil }
        .secretOnScreen(true, model)
    }
}

/// Counts a view that shows a secret in `AppModel.secretsOnScreen` while `shown`, so the window stays out of capture.
struct SecretOnScreen: ViewModifier {
    let shown: Bool
    @ObservedObject var model: AppModel
    @State private var counted = false

    func body(content: Content) -> some View {
        content
            .onAppear { set(shown) }
            .onChange(of: shown) { _, v in set(v) }
            .onDisappear { set(false) }
    }

    private func set(_ v: Bool) {
        guard v != counted else { return }
        counted = v
        model.secretsOnScreen += v ? 1 : -1
    }
}

extension View {
    func secretOnScreen(_ shown: Bool, _ model: AppModel) -> some View { modifier(SecretOnScreen(shown: shown, model: model)) }
}

/// QR codes in images, via Core Image (no camera, no screen recording).
enum QRCode {
    static func read(from pb: NSPasteboard) -> String? {
        guard let img = NSImage(pasteboard: pb), let tiff = img.tiffRepresentation, let ci = CIImage(data: tiff) else { return nil }
        let d = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
        return d?.features(in: ci).compactMap { ($0 as? CIQRCodeFeature)?.messageString }.first
    }
}
