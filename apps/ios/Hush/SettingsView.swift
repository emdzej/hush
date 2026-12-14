import SwiftUI
import UniformTypeIdentifiers

struct BackupFile: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    var data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws { data = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}

struct SettingsView: View {
    @EnvironmentObject var model: AppModel
    @State private var askExport = false
    @State private var passphrase = ""
    @State private var passphrase2 = ""
    @State private var exportDoc: BackupFile?
    @State private var exporting = false
    @State private var exportName = "hush-backup.hush"
    @State private var importingBackup = false
    @State private var restoreData: Data?
    @State private var restoreWords = ""
    @State private var newName = ""
    #if DEBUG
    private var readerReport: String { ReaderCheck.report() }
    #endif

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    LabeledContent("Name", value: model.status?.identityName ?? "Unnamed")
                    HStack {
                        TextField("New name", text: $newName).submitLabel(.done)
                        Button("Rename") {
                            let n = newName.trimmingCharacters(in: .whitespaces)
                            Task { await model.renameIdentity(n); newName = "" }
                        }
                        .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                } header: { Text("Identity") } footer: { Text("Devices that join see this name. A rename reaches your other devices when they next connect.") }
                Section("Network") {
                    LabeledContent("Devices", value: "\(model.status?.devices ?? 0)")
                    LabeledContent("Connected", value: "\(model.status?.connected ?? 0)")
                    if let n = model.status?.netId { LabeledContent("Network id", value: n) }
                    if let e = model.status?.keyEpoch { LabeledContent("Key epoch", value: "\(e)") }
                }
                Section {
                    Toggle("Pause sending", isOn: Binding(get: { model.status?.paused ?? false }, set: { v in Task { await model.setPaused(v) } }))
                } footer: { Text("iOS does not let apps watch the clipboard in the background, so Hush only sends when you tap the send button. Use the Hush keyboard to paste clips from your other devices.") }
                Section {
                    Toggle("Show previews on my other devices", isOn: Binding(get: { model.status?.previews ?? false }, set: { v in Task { await model.setPreviews(v) } }))
                } footer: { Text("When on, your other devices see the first 80 characters of text you send from here at once. When off, they see only that it is text and its size until you paste it there.") }
                Section {
                    Picker("Keep clips for", selection: Binding(get: { model.status?.clipKeepMs ?? ClipKeep.day }, set: { v in Task { await model.setClipKeep(ms: v, count: model.status?.clipKeepCount ?? 0) } })) {
                        ForEach(ClipKeep.forChoices(with: model.status?.clipKeepMs), id: \.self) { Text(ClipKeep.label($0)).tag($0) }
                    }
                    Picker("Keep at most", selection: Binding(get: { model.status?.clipKeepCount ?? 0 }, set: { v in Task { await model.setClipKeep(ms: model.status?.clipKeepMs ?? ClipKeep.day, count: v) } })) {
                        ForEach(ClipKeep.countChoices(with: model.status?.clipKeepCount), id: \.self) { n in
                            if n == 0 { Text("No limit").tag(n) } else { Text(verbatim: "\(n)").tag(n) }
                        }
                    }
                } header: { Text("Clip history") } footer: { Text("Pinned clips are always kept. The time also sets how long what you send from here stays on your other devices.") }
                Section {
                    LabeledContent("Last backup", value: model.status?.lastBackupMs.map { Date(timeIntervalSince1970: Double($0) / 1000).formatted(date: .abbreviated, time: .shortened) } ?? String(localized: "None yet"))
                    Button("Save a backup…") {
                        Task { if let d = await model.backupData() { exportName = backupFileName(); exportDoc = BackupFile(data: d); exporting = true } }
                    }
                    Button("Restore from a backup…") { importingBackup = true }
                    Button("Export passwords (encrypted)…") { askExport = true }
                } header: { Text("Backup") } footer: { Text("Every day Hush keeps a backup on this iPhone that only your 24 recovery words open; the iPhone's own backup includes it. Save one elsewhere as well, in case you lose this iPhone. An encrypted export opens with a passphrase instead.") }
                Section("AutoFill and keyboard") {
                    Text("Settings → General → AutoFill & Passwords → turn on Hush.\nSettings → General → Keyboard → Keyboards → add Hush Clips.")
                        .font(.footnote).foregroundStyle(Brand.secondaryText)
                }
                #if DEBUG
                Section("Debug: extension reader") {
                    // What the keyboard and AutoFill extensions do: open the shared database read-only, no network.
                    Text(readerReport).font(.footnote.monospaced())
                }
                #endif
                Section("About") {
                    LabeledContent("Device", value: model.status?.deviceName ?? "")
                    LabeledContent("Version", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                }
            }
            .navigationTitle("Settings")
            // Two fields and at least 8 characters, as on the other apps; the engine refuses shorter ones too (M27).
            .alert("Passphrase for the backup", isPresented: $askExport) {
                SecureField("Passphrase", text: $passphrase)
                SecureField("Repeat it", text: $passphrase2)
                Button("Export") {
                    let p = passphrase; passphrase = ""; passphrase2 = ""
                    Task { if let d = await model.exportEncrypted(passphrase: p) { exportName = "hush-backup.hush"; exportDoc = BackupFile(data: d); exporting = true } }
                }
                .disabled(passphrase.count < 8 || passphrase != passphrase2)
                Button("Cancel", role: .cancel) { passphrase = ""; passphrase2 = "" }
            } message: {
                Text("At least 8 characters, typed twice. You will need it to import the backup. It cannot be recovered.")
            }
            .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .data, defaultFilename: exportName) { _ in exportDoc = nil }
            .fileImporter(isPresented: $importingBackup, allowedContentTypes: [.data]) { r in
                guard case .success(let url) = r else { return }
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                restoreData = try? Data(contentsOf: url)
            }
            // The recovery words open the backup; the passwords missing here come back (H3).
            .alert("Restore from a backup", isPresented: Binding(get: { restoreData != nil }, set: { if !$0 { restoreData = nil; restoreWords = "" } })) {
                TextField("Your 24 recovery words", text: $restoreWords).autocorrectionDisabled().textInputAutocapitalization(.never)
                Button("Restore") {
                    let (w, d) = (restoreWords, restoreData); restoreWords = ""; restoreData = nil
                    if let d { Task { if let n = await model.restoreBackup(phrase: w, data: d) { model.message = String(localized: "\(n) passwords restored") } } }
                }
                .disabled(restoreWords.split(whereSeparator: \.isWhitespace).count != 24)
                Button("Cancel", role: .cancel) { restoreData = nil; restoreWords = "" }
            } message: {
                Text("Passwords that are missing come back; those you still have, or deleted since, are left as they are.")
            }
        }
    }
}

/// The choices for how long, and how many, clips are kept (the engine takes any value; the command line on a
/// computer can set others, so the current one is added when it is not a choice).
enum ClipKeep {
    static let day: UInt64 = 24 * 3_600_000
    static let forChoices: [UInt64] = [10 * 60_000, 3_600_000, 8 * 3_600_000, day]
    static let countChoices: [UInt32] = [10, 25, 50, 100, 0]

    static func forChoices(with current: UInt64?) -> [UInt64] {
        guard let c = current, !forChoices.contains(c) else { return forChoices }
        return (forChoices + [c]).sorted()
    }

    static func countChoices(with current: UInt32?) -> [UInt32] {
        guard let c = current, !countChoices.contains(c) else { return countChoices }
        return (countChoices.filter { $0 != 0 } + [c]).sorted() + [0]
    }

    static func label(_ ms: UInt64) -> String {
        switch ms {
        case 10 * 60_000: String(localized: "10 minutes")
        case 3_600_000: String(localized: "1 hour")
        case 8 * 3_600_000: String(localized: "8 hours")
        case day: String(localized: "24 hours")
        default: ms % 3_600_000 == 0 ? String(localized: "\(ms / 3_600_000) h") : String(localized: "\(ms / 60_000) min")
        }
    }
}
