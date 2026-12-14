import SwiftUI
import AppKit
import ServiceManagement
import HushKit

struct SettingsView: View {
    @ObservedObject var model: AppModel
    @State private var axTrusted = AX.trusted
    @State private var launchAtLogin = false
    @State private var launchNote: String?
    @State private var newName = ""
    @State private var restoring: Data?

    private var inApp: Bool { Bundle.main.bundlePath.hasSuffix(".app") }
    private var version: String { (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? String(localized: "development build") }

    private func rename() async {
        let n = newName.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty, await model.attempt({ try await model.client.renameIdentity(n) }) != nil else { return }
        newName = ""
        model.show(String(localized: "Identity renamed to \(n)"))
        await model.refresh()
    }

    var body: some View {
        Form {
            Section {
                LabeledContent("Name") {
                    Text(model.status?.identityName ?? String(localized: "Unnamed")).foregroundStyle(model.status?.identityName == nil ? .secondary : .primary)
                        .testID("identity-name-current")
                }
                HStack {
                    TextField("New name", text: $newName).testID("identity-rename")
                        .onSubmit { Task { await rename() } }
                    Button("Rename") { Task { await rename() } }
                        .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty).testID("identity-rename-button")
                }
            } header: { Text("Identity") } footer: {
                Text("Devices that join see this name, so they know which identity they are joining. A rename reaches your other devices when they next connect.")
            }

            Section {
                Toggle("Pause recording what I copy", isOn: Binding(
                    get: { model.status?.paused ?? false },
                    set: { v in Task { _ = await model.attempt { try await model.client.pause(v) }; await model.refresh() } }))
                    .testID("settings-pause")
                Text("While paused, nothing you copy on this Mac is recorded or announced. Use it before handling sensitive data. Anything a password manager marks as concealed is never recorded either way.")
                    .font(.callout).foregroundStyle(.secondary)
                Toggle("Show previews on my other devices", isOn: Binding(
                    get: { model.status?.previews ?? false },
                    set: { v in Task { _ = await model.attempt { try await model.client.setPreviews(v) }; await model.refresh() } }))
                    .testID("settings-previews")
                Text("When on, your other devices see the first 80 characters of text you copy here as soon as you copy it. When off, they see only that it is text and its size until you paste it there.")
                    .font(.callout).foregroundStyle(.secondary)
                Picker("Keep clips for", selection: Binding(
                    get: { model.status?.clipKeepMs ?? 24 * 3_600_000 },
                    set: { v in Task { _ = await model.attempt { try await model.client.setClipKeep(ms: v, count: model.status?.clipKeepCount ?? 0) }; await model.refresh() } })) {
                    ForEach(HushClient.keepForChoices(with: model.status?.clipKeepMs), id: \.self) { Text(keepForLabel($0)).tag($0) }
                }.testID("settings-keep-for")
                Picker("Keep at most", selection: Binding(
                    get: { model.status?.clipKeepCount ?? 0 },
                    set: { v in Task { _ = await model.attempt { try await model.client.setClipKeep(ms: model.status?.clipKeepMs ?? 24 * 3_600_000, count: v) }; await model.refresh() } })) {
                    ForEach(HushClient.keepCountChoices(with: model.status?.clipKeepCount), id: \.self) { n in
                        if n == 0 { Text("No limit").tag(n) } else { Text(verbatim: "\(n)").tag(n) }
                    }
                }.testID("settings-keep-count")
                Text("Pinned clips are always kept. The time also sets how long what you copy here stays on your other devices.")
                    .font(.callout).foregroundStyle(.secondary)
            } header: { Text("Clipboard") }

            Section("Backups") {
                LabeledContent("Folder") {
                    Text(model.status?.backupDir == nil ? String(localized: "Off")
                         : BackupFolder.url?.path ?? String(localized: "Inside Hush only"))
                        .textSelection(.enabled).testID("settings-backup-dir")
                }
                LabeledContent("Last backup") {
                    Text(model.status?.lastBackupMs.map { Date(timeIntervalSince1970: Double($0) / 1000).formatted(date: .abbreviated, time: .shortened) } ?? String(localized: "None yet"))
                        .testID("settings-backup-last")
                }
                HStack {
                    Button("Back Up Now") {
                        Task {
                            if let p = await model.attempt({ try await model.client.backupNow() }) {
                                await model.refresh()
                                BackupFolder.mirror(from: model.status?.backupDir, lastBackup: model.status?.lastBackupMs, force: true)
                                model.show(String(localized: "Backed up to \(BackupFolder.url?.path ?? p)"))
                            }
                            await model.refresh()
                        }
                    }.disabled(model.status?.backupDir == nil).testID("settings-backup-now")
                    Button("Choose Folder…") { chooseBackupFolder() }.testID("settings-backup-choose")
                    Button("Restore from Backup…") { chooseBackupFile() }.testID("settings-backup-restore")
                    if model.status?.backupDir != nil {
                        Button("Turn Off") {
                            try? BackupFolder.set(nil)
                            Task { _ = await model.attempt { try await model.client.setBackupDir(nil) }; await model.refresh() }
                        }
                    }
                }
                Text("Every day Hush writes a backup of your passwords and keeps the last seven. Only your 24 recovery words open it, so it is safe on a shared drive or a USB stick. To keep copies off this Mac, choose a folder that a sync service copies, or an external drive.")
                    .font(.callout).foregroundStyle(.secondary)
            }

            Section("Shortcuts") {
                LabeledContent("⌥⌘V") { Text("Paste the newest clip copied on another device") }
                LabeledContent("⌥⇧⌘V") { Text("Open the clips picker") }
                LabeledContent("⌥⌘P") { Text("Open the credentials picker") }
                Text("They work in any app. These combinations are fixed for now.").font(.callout).foregroundStyle(.secondary)
            }

            Section("Accessibility") {
                LabeledContent("Status") {
                    HStack {
                        Image(systemName: axTrusted ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                            .foregroundStyle(axTrusted ? Color.green : Color.red)
                        Text(axTrusted ? String(localized: "Allowed") : String(localized: "Not allowed yet")).testID("settings-ax-status")
                        if !axTrusted { Button("Open System Settings") { AX.openSettings() }.testID("settings-ax-open") }
                    }
                }
                Text("Needed to open the pickers at your text cursor, to paste, and to type passwords. Without it the picker opens at the mouse pointer and clips are left on the clipboard for you to paste.")
                    .font(.callout).foregroundStyle(.secondary)
            }

            Section("Startup") {
                Toggle("Open Hush at login", isOn: Binding(get: { launchAtLogin }, set: { setLaunch($0) }))
                    .disabled(!inApp).testID("settings-login")
                if let n = launchNote { Text(n).font(.callout).foregroundStyle(.red) }
                if !inApp {
                    Text("Available in the installed app (Hush.app), not in a development build.").font(.callout).foregroundStyle(.secondary)
                }
            }

            Section("About") {
                LabeledContent("Version") { Text(version) }
                if let s = model.status {
                    LabeledContent("This device") { Text(s.deviceName) }
                    if let n = s.netId { LabeledContent("Network") { Text(n).textSelection(.enabled) } }
                    if let e = s.keyEpoch { LabeledContent("Key epoch") { Text("\(e)") } }
                    LabeledContent("Listening on") { Text(s.listen).textSelection(.enabled) }
                }
                LabeledContent("Control socket") { Text(HushPaths.socketPath()).textSelection(.enabled).lineLimit(2) }
            }
        }
        .formStyle(.grouped)
        .sheet(isPresented: Binding(get: { restoring != nil }, set: { if !$0 { restoring = nil } })) {
            if let d = restoring { RestoreBackupSheet(model: model, data: d) }
        }
        .onAppear { axTrusted = AX.trusted; if inApp { launchAtLogin = SMAppService.mainApp.status == .enabled } }
        .task { while !Task.isCancelled { axTrusted = AX.trusted; try? await Task.sleep(nanoseconds: 2_000_000_000) } }
    }

    /// A backup file to restore from; the recovery words are asked for next (H3).
    private func chooseBackupFile() {
        let p = NSOpenPanel()
        p.canChooseFiles = true
        p.canChooseDirectories = false
        p.directoryURL = BackupFolder.url ?? model.status?.backupDir.map { URL(fileURLWithPath: $0) }
        p.prompt = String(localized: "Restore")
        guard p.runModal() == .OK, let url = p.url, let data = try? Data(contentsOf: url) else { return }
        restoring = data
    }

    private func chooseBackupFolder() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true
        p.canChooseFiles = false
        p.canCreateDirectories = true
        p.prompt = String(localized: "Use This Folder")
        guard p.runModal() == .OK, let url = p.url else { return }
        // hushd keeps writing inside Hush's container (the sandbox allows nothing else); the app copies each
        // backup into the chosen folder (BackupFolder).
        guard (try? BackupFolder.set(url)) != nil else {
            model.show(String(localized: "Hush could not keep access to that folder. Choose another one."), error: true)
            return
        }
        Task {
            let own = HushPaths.dataDir() + "/backups"
            if model.status?.backupDir != own { _ = await model.attempt { try await model.client.setBackupDir(own) } }
            _ = await model.attempt { try await model.client.backupNow() }
            await model.refresh()
            BackupFolder.mirror(from: model.status?.backupDir, lastBackup: model.status?.lastBackupMs, force: true)
        }
    }

    private func setLaunch(_ on: Bool) {
        launchNote = nil
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            launchAtLogin = SMAppService.mainApp.status == .enabled
        } catch {
            launchAtLogin = SMAppService.mainApp.status == .enabled
            launchNote = String(localized: "Could not change this: \(error.localizedDescription)")
        }
    }
}

/// The recovery words that open a backup, then the passwords in it come back (H3).
struct RestoreBackupSheet: View {
    @ObservedObject var model: AppModel
    let data: Data
    @Environment(\.dismiss) private var dismiss
    @State private var phrase = ""
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Restore from Backup").font(.title2.weight(.semibold))
            Text("Type your 24 recovery words. They open the backup. Passwords that are missing come back; those you still have, or deleted since, are left as they are.")
                .font(.callout)
            TextField("Recovery words", text: $phrase, axis: .vertical).lineLimit(3...5)
                .textFieldStyle(.roundedBorder).font(.system(.body, design: .monospaced)).testID("restore-backup-phrase")
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Spacer()
                Button("Restore") {
                    Task {
                        busy = true
                        let words = phrase.trimmingCharacters(in: .whitespacesAndNewlines)
                        phrase = ""
                        if let n = await model.attempt({ try await model.client.restoreBackup(phrase: words, data: data) }) {
                            model.show(String(localized: "\(n) passwords restored"))
                            await model.refresh()
                            dismiss()
                        }
                        busy = false
                    }
                }
                .buttonStyle(.borderedProminent).disabled(busy || phrase.split(whereSeparator: \.isWhitespace).count != 24)
                .testID("restore-backup-confirm")
            }
        }
        .padding(22).frame(width: 480)
    }
}

/// "10 minutes", "1 hour", "8 hours", "24 hours".
func keepForLabel(_ ms: UInt64) -> String {
    switch ms {
    case 10 * 60_000: String(localized: "10 minutes")
    case 3_600_000: String(localized: "1 hour")
    case 8 * 3_600_000: String(localized: "8 hours")
    case 24 * 3_600_000: String(localized: "24 hours")
    default: ms % 3_600_000 == 0 ? String(localized: "\(ms / 3_600_000) h") : String(localized: "\(ms / 60_000) min")
    }
}
