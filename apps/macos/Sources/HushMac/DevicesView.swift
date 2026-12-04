import SwiftUI
import HushKit

struct DevicesView: View {
    @ObservedObject var model: AppModel
    @State private var removing: DeviceInfo?
    @State private var address = ""
    @State private var newName = ""

    private func connected(_ d: DeviceInfo) -> Bool { model.peers.first { $0.key == d.key }?.connected ?? false }

    var body: some View {
        Form {
            if !model.pending.isEmpty {
                Section("Waiting for your approval") {
                    ForEach(model.pending) { p in PendingRow(model: model, request: p) }
                }
            }

            Section("Identity") {
                LabeledContent("Name") {
                    HStack {
                        TextField("Identity name", text: $newName, prompt: Text(model.status?.identityName ?? "Unnamed"))
                            .frame(maxWidth: 220).testID("identity-rename")
                        Button("Rename") {
                            Task {
                                let n = newName.trimmingCharacters(in: .whitespaces)
                                if await model.attempt({ try await model.client.renameIdentity(n) }) != nil {
                                    model.show("Renamed to \(n). Your other devices pick it up when they connect."); newName = ""
                                    await model.refresh()
                                }
                            }
                        }
                        .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }
                Text("Devices that join see this name, so they know which identity they are joining.")
                    .font(.callout).foregroundStyle(.secondary)
            }

            Section("Your devices") {
                ForEach(model.devices) { d in
                    HStack(spacing: 12) {
                        Image(systemName: "circle.fill").font(.system(size: 8))
                            .foregroundStyle(d.this || connected(d) ? Color.green : Color.secondary.opacity(0.5))
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(d.name).fontWeight(.semibold)
                            Text(d.this ? "This device" : (connected(d) ? "Connected" : "Offline")).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Text(String(d.key.prefix(8))).font(.caption.monospaced()).foregroundStyle(.secondary)
                        if !d.this {
                            Button("Remove…", role: .destructive) { removing = d }
                                .accessibilityLabel("Remove \(d.name)").testID("remove-\(d.name)")
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .testID("device-\(d.name)")
                }
            }

            Section("Add another device") {
                Text("Install Hush on the new device and choose “Join a network”. It finds this Mac by itself on the same network, shows a 6-digit code, and the request appears here for you to approve.")
                    .foregroundStyle(.secondary)
                if let s = model.status, let port = LocalAddresses.port(of: s.listen) {
                    let addrs = LocalAddresses.current()
                    if addrs.isEmpty {
                        LabeledContent("This Mac's address") { Text("No network").foregroundStyle(.secondary) }
                    }
                    ForEach(addrs) { a in
                        LabeledContent("This Mac on \(a.kind.rawValue)") {
                            Text(a.withPort(port)).font(.body.monospaced()).textSelection(.enabled)
                        }
                    }
                }
                LabeledContent("Connect by address") {
                    HStack {
                        TextField("Other device, host:port", text: $address).testID("peer-address")
                            .frame(maxWidth: 220)
                        Button("Connect") {
                            Task {
                                let a = address.trimmingCharacters(in: .whitespaces)
                                if await model.attempt({ try await model.client.addPeer(address: a) }) != nil {
                                    model.show("Will connect to \(a) when it is reachable"); address = ""
                                }
                            }
                        }
                        .disabled(!Onboarding.isValidAddress(address)).testID("peer-connect")
                    }
                }
                Text("Over a VPN such as Tailscale, where devices cannot find each other automatically, connect by address.")
                    .font(.callout).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .sheet(item: $removing) { d in RemoveSheet(model: model, device: d) }
    }
}

struct PendingRow: View {
    @ObservedObject var model: AppModel
    let request: PendingJoin

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("“\(request.name)” wants to join your network").font(.headline)
            Text(request.code)
                .font(.system(size: 38, weight: .bold, design: .monospaced)).foregroundStyle(.tint)
                .accessibilityLabel("Join code").accessibilityValue(request.code).testID("pending-code")
            Text("Approve only if this exact code is shown on \(request.name). If it is not, deny it.")
                .font(.callout).foregroundStyle(.secondary)
            HStack {
                Button("Approve") { act(approve: true) }.buttonStyle(.borderedProminent).testID("pending-approve")
                Button("Deny", role: .destructive) { act(approve: false) }.testID("pending-deny")
            }
        }
        .padding(.vertical, 4)
    }

    private func act(approve: Bool) {
        Task {
            let result: Void? = await model.attempt {
                if approve { try await model.client.approve(code: request.code) } else { try await model.client.deny(code: request.code) }
            }
            if result != nil { model.show(approve ? "Approved \(request.name)" : "Denied \(request.name)") }
            await model.refresh()
        }
    }
}

struct RemoveSheet: View {
    @ObservedObject var model: AppModel
    let device: DeviceInfo
    @Environment(\.dismiss) private var dismiss
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Remove “\(device.name)”?").font(.title2.weight(.semibold))
            VStack(alignment: .leading, spacing: 8) {
                Label("Your other devices stop trusting it, and it can no longer sync.", systemImage: "checkmark.circle").foregroundStyle(.green)
                Label("New passwords are protected with a new key that it never receives.", systemImage: "checkmark.circle").foregroundStyle(.green)
                Label("It keeps everything it had already synced. If it was lost or stolen, also change the passwords that mattered.", systemImage: "exclamationmark.triangle").foregroundStyle(.red)
            }
            .font(.callout)
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).testID("remove-cancel")
                Spacer()
                Button("Remove", role: .destructive) {
                    Task {
                        busy = true
                        if await model.attempt({ try await model.client.removeDevice(target: device.key) }) != nil {
                            model.show("Removed \(device.name)")
                            await model.refresh()
                            dismiss()
                        }
                        busy = false
                    }
                }
                .buttonStyle(.borderedProminent).tint(.red).disabled(busy).testID("remove-confirm")
            }
        }
        .padding(22).frame(width: 480)
    }
}
