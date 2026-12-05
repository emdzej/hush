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
                                Text(e.wifi ? String(localized: "Wi-Fi network") : e.username).font(.caption).foregroundStyle(Brand.secondaryText)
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
                    if !d.url.isEmpty { row(String(localized: "Website"), d.url) { model.copySecret(d.url) } }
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
    @State private var scanning = false

    var body: some View {
        NavigationStack {
            Form {
                TextField("Title", text: $title)
                TextField(String(localized: "Website"), text: $url).textInputAutocapitalization(.never).keyboardType(.URL).autocorrectionDisabled()
                TextField(String(localized: "Username"), text: $username).textInputAutocapitalization(.never).autocorrectionDisabled()
                SecureField("Password", text: $password)
                Section {
                    SecureField("One-time code", text: $otp, prompt: Text("otpauth:// link or setup key"))
                    if QRScanner.isAvailable {
                        Button { scanning = true } label: { Label("Scan QR code", systemImage: "qrcode.viewfinder") }
                    }
                    Button { pasteSetup() } label: { Label("Paste link or QR screenshot", systemImage: "doc.on.clipboard") }
                    if !otp.isEmpty { Button("Remove one-time code", role: .destructive) { otp = "" } }
                } footer: { Text("From the site's two-factor setup page. Hush then shows the code next to this login.") }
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
                        Task { if await model.save(id: existing?.id, title: title, url: url, username: username, password: password, notes: notes, otp: otp) { dismiss() } }
                    }.disabled(title.isEmpty && url.isEmpty || password.isEmpty)
                }
            }
            .onAppear {
                if let e = existing { title = e.title; url = e.url; username = e.username; password = e.password; notes = e.notes; otp = e.otp }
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
