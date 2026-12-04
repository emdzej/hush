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
            } header: { Text("Clipboard") }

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
        .onAppear { axTrusted = AX.trusted; if inApp { launchAtLogin = SMAppService.mainApp.status == .enabled } }
        .task { while !Task.isCancelled { axTrusted = AX.trusted; try? await Task.sleep(nanoseconds: 2_000_000_000) } }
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
