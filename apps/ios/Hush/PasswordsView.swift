import SwiftUI
import UniformTypeIdentifiers

struct PasswordsView: View {
    @EnvironmentObject var model: AppModel
    @State private var query = ""
    @State private var adding = false
    @State private var importing = false
    @State private var path: [EntrySummary] = []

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
                        VStack(alignment: .leading, spacing: 2) {
                            Text(e.title.isEmpty ? Fmt.host(e.url) : e.title)
                            Text(e.username).font(.caption).foregroundStyle(Brand.secondaryText)
                        }
                    }
                    .swipeActions { Button("Delete", role: .destructive) { Task { await model.delete(e) } } }
                }
            }
            .searchable(text: $query, prompt: "Search passwords")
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
                    Button { adding = true } label: { Label("Add", systemImage: "plus") }
                }
            }
            .sheet(isPresented: $adding) { EditEntryView(existing: nil) }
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
            if let d = detail {
                Section {
                    row(String(localized: "Username"), d.username) { model.copySecret(d.username) }
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Password").font(.caption).foregroundStyle(Brand.secondaryText)
                            Text(reveal ? d.password : String(repeating: "•", count: max(8, min(d.password.count, 16))))
                                .font(.system(.body, design: .monospaced))
                        }
                        Spacer()
                        Button { reveal.toggle() } label: { Image(systemName: reveal ? "eye.slash" : "eye") }.buttonStyle(.borderless)
                        Button { model.copySecret(d.password) } label: { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
                    }
                    if !d.url.isEmpty { row(String(localized: "Website"), d.url) { model.copySecret(d.url) } }
                }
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
        .sheet(isPresented: $editing, onDismiss: { Task { detail = await model.detail(summary.id) } }) { EditEntryView(existing: detail) }
    }

    private func row(_ label: String, _ value: String, copy: @escaping () -> Void) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) { Text(label).font(.caption).foregroundStyle(Brand.secondaryText); Text(value) }
            Spacer()
            Button(action: copy) { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
        }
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

    var body: some View {
        NavigationStack {
            Form {
                TextField("Title", text: $title)
                TextField(String(localized: "Website"), text: $url).textInputAutocapitalization(.never).keyboardType(.URL).autocorrectionDisabled()
                TextField(String(localized: "Username"), text: $username).textInputAutocapitalization(.never).autocorrectionDisabled()
                SecureField("Password", text: $password)
                TextField("Notes", text: $notes, axis: .vertical)
            }
            .navigationTitle(existing == nil ? String(localized: "New password") : String(localized: "Edit"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await model.save(id: existing?.id, title: title, url: url, username: username, password: password, notes: notes); dismiss() }
                    }.disabled(title.isEmpty && url.isEmpty || password.isEmpty)
                }
            }
            .onAppear {
                if let e = existing { title = e.title; url = e.url; username = e.username; password = e.password; notes = e.notes }
            }
        }
    }
}
