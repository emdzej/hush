import SwiftUI
import UniformTypeIdentifiers

struct PasswordsView: View {
    @EnvironmentObject var model: AppModel
    @State private var query = ""
    @State private var adding = false
    @State private var addingWifi = false
    @State private var importing = false
    @State private var path: [EntrySummary] = []
    @State private var deleting: EntrySummary?

    private var shown: [EntrySummary] {
        query.isEmpty ? model.entries : model.entries.filter {
            $0.title.localizedCaseInsensitiveContains(query) || $0.url.localizedCaseInsensitiveContains(query) || $0.username.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if model.entries.isEmpty {
                    ContentUnavailableView("No passwords yet", systemImage: "key",
                        description: Text("Add one, or import an Apple Passwords export (Passwords app → File → Export)."))
                }
                ForEach(shown) { e in
                    NavigationLink(value: e) {
                        HStack(spacing: 10) {
                            if e.wifi { Image(systemName: "wifi").foregroundStyle(Brand.secondaryText).frame(width: 20) }
                            VStack(alignment: .leading, spacing: 2) {
                                Text(e.title.isEmpty ? Fmt.host(e.url) : e.title)
                                Text(e.wifi ? String(localized: "Wi-Fi network") : (e.username.isEmpty ? (e.fields.first ?? "") : e.username))
                                    .font(.caption).foregroundStyle(Brand.secondaryText)
                            }
                        }
                    }
                    // Deleting removes it from every device, so it asks first (L29).
                    .swipeActions { Button("Delete", role: .destructive) { deleting = e } }
                }
            }
            .searchable(text: $query, prompt: "Search passwords")
            .confirmationDialog(deleting.map { String(localized: "Delete “\($0.title.isEmpty ? Fmt.host($0.url) : $0.title)”?") } ?? "",
                                isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                Button("Delete from all devices", role: .destructive) { if let e = deleting { Task { await model.delete(e) } }; deleting = nil }
            } message: { Text("It is removed from every device. It cannot be undone, unless you have a backup.") }
            #if DEBUG
            .task(id: model.entries.count) {   // debug builds: -demoOpenFirst YES
                if UserDefaults.standard.bool(forKey: "demoOpenFirst"), path.isEmpty, let f = model.entries.first { path = [f] }
            }
            #endif
            .navigationTitle("Passwords")
            .navigationDestination(for: EntrySummary.self) { EntryDetailView(summary: $0) }
            .toolbar {
                ToolbarItemGroup {
                    Button { importing = true } label: { Label("Import CSV", systemImage: "square.and.arrow.down") }
                    Menu {
                        Button { adding = true } label: { Label("Password", systemImage: "key") }
                        Button { addingWifi = true } label: { Label("Wi-Fi network", systemImage: "wifi") }
                    } label: { Label("Add", systemImage: "plus") }
                }
            }
            .sheet(isPresented: $adding) { EditEntryView(existing: nil) }
            .sheet(isPresented: $addingWifi) { EditWifiView(existing: nil) }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.commaSeparatedText, .plainText, .data]) { result in
                guard case let .success(url) = result else { return }
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                if let data = try? Data(contentsOf: url) { Task { await model.importCSV(data) } }
            }
        }
    }
}

struct EntryDetailView: View {
    @EnvironmentObject var model: AppModel
    let summary: EntrySummary
    @State private var detail: EntryDetail?
    @State private var reveal = false
    @State private var editing = false

    var body: some View {
        List {
            if let d = detail, let w = d.wifi {
                WifiDetailView(detail: d, wifi: w)
                if !d.notes.isEmpty { Section("Notes") { Text(d.notes) } }
            } else if let d = detail {
                Section {
                    // A key or other credential with only fields has no username or password rows.
                    if !(d.username.isEmpty && d.password.isEmpty && !d.fields.isEmpty) {
                    row(String(localized: "Username"), d.username) { model.copySecret(d.username) }
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Password").font(.caption).foregroundStyle(Brand.secondaryText)
                            Text(reveal ? d.password : String(repeating: "•", count: max(8, min(d.password.count, 16))))
                                .font(.system(.body, design: .monospaced))
                        }
                        Spacer()
                        Button { if reveal { reveal = false } else { Task { reveal = await model.authenticate(String(localized: "Show a password")) } } } label: { Image(systemName: reveal ? "eye.slash" : "eye") }.buttonStyle(.borderless)
                        Button { Task { await model.copyGated(d.password) } } label: { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
                    }
                    }
                    if !d.url.isEmpty { row(String(localized: "Website"), d.url) { model.copySecret(d.url) } }
                }
                if !d.fields.isEmpty {
                    Section { ForEach(Array(d.fields.enumerated()), id: \.offset) { _, f in FieldRow(field: f) } }
                }
                if !d.otp.isEmpty { Section { OneTimeCodeRow(id: d.id) } }
                if !d.notes.isEmpty { Section("Notes") { Text(d.notes) } }
                Section { Text("Copied passwords clear from the pasteboard after 30 seconds and are not shared through Universal Clipboard.").font(.caption).foregroundStyle(Brand.secondaryText) }
            } else {
                ProgressView()
            }
        }
        .navigationTitle(summary.title.isEmpty ? Fmt.host(summary.url) : summary.title)
        .toolbar { if detail != nil { Button(String(localized: "Edit")) { editing = true } } }
        .task { detail = await model.detail(summary.id) }
        .onDisappear { reveal = false; detail = nil }
        .sheet(isPresented: $editing, onDismiss: { Task { detail = await model.detail(summary.id) } }) {
            if detail?.wifi != nil { EditWifiView(existing: detail) } else { EditEntryView(existing: detail) }
        }
    }

    private func row(_ label: String, _ value: String, copy: @escaping () -> Void) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) { Text(label).font(.caption).foregroundStyle(Brand.secondaryText); Text(value) }
            Spacer()
            Button(action: copy) { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
        }
    }
}

/// One extra field: its value with copy. A secret one is masked; showing or copying it asks for Face ID or the
/// passcode, like a password.
struct FieldRow: View {
    @EnvironmentObject var model: AppModel
    let field: FieldInfo
    @State private var reveal = false

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(field.label).font(.caption).foregroundStyle(Brand.secondaryText)
                Text(field.secret && !reveal ? String(repeating: "•", count: max(8, min(field.value.count, 16))) : field.value)
                    .font(field.secret ? .system(.body, design: .monospaced) : .body)
                    .textSelection(.enabled)
            }
            Spacer()
            if field.secret {
                Button { if reveal { reveal = false } else { Task { reveal = await model.authenticate(String(localized: "Show \(field.label)")) } } } label: {
                    Image(systemName: reveal ? "eye.slash" : "eye")
                }
                .buttonStyle(.borderless).accessibilityLabel(reveal ? String(localized: "Hide value") : String(localized: "Show value"))
            }
            Button { Task { if field.secret { await model.copyGated(field.value) } else { model.copySecret(field.value) } } } label: {
                Image(systemName: "doc.on.doc")
            }
            .buttonStyle(.borderless).accessibilityLabel(String(localized: "Copy \(field.label)"))
        }
        .onDisappear { reveal = false }
    }
}

/// A field being edited: `id` only keeps the rows apart while they are edited.
struct EditField: Identifiable, Equatable {
    var id = UUID()
    var label = ""
    var value = ""
    var secret = true

    init(label: String = "", value: String = "", secret: Bool = true) { self.label = label; self.value = value; self.secret = secret }
    init(_ f: FieldInfo) { self.init(label: f.label, value: f.value, secret: f.secret) }
    var info: FieldInfo { FieldInfo(label: label, value: value, secret: secret) }
    var isBlank: Bool { label.trimmingCharacters(in: .whitespaces).isEmpty && value.isEmpty }
}

/// What a new entry starts as: a login, an API key (two fields ready to fill), or anything else.
enum EntryKind: String, CaseIterable, Identifiable {
    case login, apiKey, other
    var id: String { rawValue }
    var label: String {
        switch self { case .login: String(localized: "Login"); case .apiKey: String(localized: "API key"); case .other: String(localized: "Other") }
    }
    var fields: [EditField] {
        switch self {
        case .login: []
        case .apiKey: [EditField(label: String(localized: "Access key ID"), secret: false), EditField(label: String(localized: "Secret access key"))]
        case .other: [EditField()]
        }
    }
}

/// The current code, counting down to the next one. Computed by the engine on this device; never stored.
struct OneTimeCodeRow: View {
    @EnvironmentObject var model: AppModel
    let id: String
    @State private var code: OtpCode?
    @State private var left: UInt64 = 0

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text("One-time code").font(.caption).foregroundStyle(Brand.secondaryText)
                Text(code.map { grouped($0.code) } ?? "—").font(.system(.title3, design: .monospaced).weight(.semibold))
            }
            Spacer()
            if let c = code {
                Gauge(value: Double(left), in: 0...Double(max(c.period, 1))) { EmptyView() }
                    .gaugeStyle(.accessoryCircularCapacity).tint(left <= 5 ? .orange : Brand.accent).scaleEffect(0.55).frame(width: 26, height: 26)
                    .accessibilityLabel(String(localized: "\(left) seconds left"))
                Button { Task { await model.copyGated(c.code) } } label: { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
                    .accessibilityLabel("Copy code")
            }
        }
        .task(id: id) {
            while !Task.isCancelled {
                code = await model.code(id)
                guard let c = code else { try? await Task.sleep(for: .seconds(5)); continue }
                left = c.remaining
                while left > 0 && !Task.isCancelled { try? await Task.sleep(for: .seconds(1)); left -= 1 }
            }
        }
    }

    private func grouped(_ s: String) -> String {
        s.count >= 6 ? String(s.prefix(s.count / 2)) + " " + String(s.suffix(s.count - s.count / 2)) : s
    }
}

struct EditEntryView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let existing: EntryDetail?
    @State private var title = ""
    @State private var url = ""
    @State private var username = ""
    @State private var password = ""
    @State private var notes = ""
    @State private var otp = ""
    @State private var fields: [EditField] = []
    @State private var kind = EntryKind.login
    @State private var scanning = false

    /// A field with a value but no label, or two with the same label: the engine refuses both.
    private var fieldProblem: String? {
        let f = fields.filter { !$0.isBlank }
        if f.contains(where: { $0.label.trimmingCharacters(in: .whitespaces).isEmpty }) { return String(localized: "Every field needs a label.") }
        let labels = f.map { $0.label.trimmingCharacters(in: .whitespaces).lowercased() }
        return Set(labels).count == labels.count ? nil : String(localized: "Two fields have the same label.")
    }

    private var savable: Bool {
        !(title.isEmpty && url.isEmpty) && (!password.isEmpty || fields.contains { !$0.value.isEmpty }) && fieldProblem == nil
    }

    var body: some View {
        NavigationStack {
            Form {
                if existing == nil {
                    Picker("Kind", selection: $kind) { ForEach(EntryKind.allCases) { Text($0.label).tag($0) } }
                        .pickerStyle(.segmented).listRowBackground(Color.clear)
                        .onChange(of: kind) { _, k in
                            // Swap the suggested fields only while nothing has been typed into them.
                            if fields.allSatisfy({ $0.value.isEmpty }) { fields = k.fields }
                            if k != .login { username = ""; password = ""; otp = "" }
                        }
                }
                TextField("Title", text: $title)
                TextField(String(localized: "Website"), text: $url).textInputAutocapitalization(.never).keyboardType(.URL).autocorrectionDisabled()
                if kind == .login {
                TextField(String(localized: "Username"), text: $username).textInputAutocapitalization(.never).autocorrectionDisabled()
                SecureField("Password", text: $password)
                }
                Section {
                    ForEach($fields) { $f in
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                TextField("Label", text: $f.label).font(.caption).foregroundStyle(Brand.secondaryText)
                                Toggle(isOn: $f.secret) { Image(systemName: f.secret ? "lock.fill" : "lock.open") }
                                    .toggleStyle(.button).buttonStyle(.borderless).accessibilityLabel("Secret")
                            }
                            if f.secret { SecureField("Value", text: $f.value) }
                            else { TextField("Value", text: $f.value).textInputAutocapitalization(.never).autocorrectionDisabled() }
                        }
                    }
                    .onDelete { fields.remove(atOffsets: $0) }
                    Button { fields.append(EditField()) } label: { Label("Add field", systemImage: "plus") }
                } footer: {
                    if let p = fieldProblem { Text(p).foregroundStyle(.red) }
                    else if !fields.isEmpty { Text("A locked field is masked and asks for Face ID before it is shown or copied, like a password.") }
                }
                if kind == .login {
                Section {
                    SecureField("One-time code", text: $otp, prompt: Text("otpauth:// link or setup key"))
                    if QRScanner.isAvailable {
                        Button { scanning = true } label: { Label("Scan QR code", systemImage: "qrcode.viewfinder") }
                    }
                    Button { pasteSetup() } label: { Label("Paste link or QR screenshot", systemImage: "doc.on.clipboard") }
                    if !otp.isEmpty { Button("Remove one-time code", role: .destructive) { otp = "" } }
                } footer: { Text("From the site's two-factor setup page. Hush then shows the code next to this login.") }
                }
                TextField("Notes", text: $notes, axis: .vertical)
            }
            .sheet(isPresented: $scanning) {
                QRScanner { found in
                    if found.lowercased().hasPrefix("otpauth://") { otp = found; scanning = false }
                }.ignoresSafeArea()
            }
            .navigationTitle(existing == nil ? String(localized: "New password") : String(localized: "Edit"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task {
                            if await model.save(id: existing?.id, title: title, url: url, username: username, password: password, notes: notes, otp: otp,
                                                fields: fields.filter { !$0.isBlank }.map(\.info)) { dismiss() }
                        }
                    }.disabled(!savable)
                }
            }
            .onAppear {
                if let e = existing {
                    title = e.title; url = e.url; username = e.username; password = e.password; notes = e.notes; otp = e.otp
                    fields = e.fields.map(EditField.init)
                    kind = e.username.isEmpty && e.password.isEmpty && e.otp.isEmpty && !e.fields.isEmpty ? .other : .login
                }
            }
        }
    }

    /// An `otpauth://` link on the pasteboard, or a screenshot of the setup page's QR code.
    private func pasteSetup() {
        let pb = UIPasteboard.general
        if let s = pb.string?.trimmingCharacters(in: .whitespacesAndNewlines), !s.isEmpty { otp = s; return }
        if let img = pb.image, let found = QRScanner.decode(img), found.lowercased().hasPrefix("otpauth://") { otp = found; return }
        model.failure = String(localized: "Nothing to paste. Copy the otpauth:// link or the setup key, or a screenshot of the QR code.")
    }
}
