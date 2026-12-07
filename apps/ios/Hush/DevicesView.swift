import SwiftUI

struct DevicesView: View {
    @EnvironmentObject var model: AppModel
    @State private var removing: DeviceInfo?
    @State private var words = ""
    /// Two devices removed each other: only a removal the recovery words sign settles it (H1).
    private var conflict: Bool { model.status?.removalConflict == true }

    var body: some View {
        NavigationStack {
            List {
                if conflict {
                    Section {
                        Label("Two of your devices removed each other, so both are out of the network. Settle it with your recovery words: remove the one you no longer trust.", systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                    }
                }
                if !model.pending.isEmpty {
                    Section("Waiting for your approval") {
                        ForEach(model.pending) { p in
                            VStack(alignment: .leading, spacing: 8) {
                                Text(p.name).font(.headline)
                                Text(p.code).font(.system(size: 30, weight: .bold, design: .monospaced)).foregroundStyle(Brand.accent)
                                Text("Approve only if this exact code is shown on that device.").font(.caption).foregroundStyle(Brand.secondaryText)
                                HStack {
                                    Button("Approve") { Task { await model.approve(p) } }.buttonStyle(.borderedProminent)
                                    Button("Deny", role: .destructive) { Task { await model.deny(p) } }.buttonStyle(.bordered)
                                }
                            }.padding(.vertical, 4)
                        }
                    }
                }
                Section("Your devices") {
                    ForEach(model.devices) { d in
                        HStack {
                            Circle().fill(d.isThis || d.connected ? Color.green : Color.gray.opacity(0.5)).frame(width: 9, height: 9)
                            VStack(alignment: .leading) {
                                Text(d.name)
                                Text(d.isThis ? String(localized: "This device") : (d.connected ? String(localized: "Connected") : String(localized: "Offline"))).font(.caption).foregroundStyle(Brand.secondaryText)
                            }
                            Spacer()
                            Text(String(d.key.prefix(8))).font(.caption.monospaced()).foregroundStyle(.secondary)
                        }
                        .swipeActions { if !d.isThis { Button("Remove", role: .destructive) { removing = d } } }
                    }
                }
                Section {
                    if let s = model.status { LabeledContent("Listening", value: s.listen) }
                } footer: { Text("Other devices on this network find this one automatically. Over a VPN, give them this port and your VPN address.") }
            }
            .navigationTitle("Devices")
            .alert("Remove \(removing?.name ?? "")?", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })) {
                if conflict {
                    TextField("Your 24 recovery words", text: $words).autocorrectionDisabled().textInputAutocapitalization(.never)
                }
                Button("Remove", role: .destructive) {
                    let w = words; words = ""
                    if let d = removing { Task { if conflict { await model.remove(d, phrase: w) } else { await model.remove(d) } } }
                }
                Button("Cancel", role: .cancel) { words = "" }
            } message: {
                if conflict {
                    Text("Two of your devices removed each other. Type your 24 recovery words to settle it: this removal is then signed with them, and the device you keep is back in your network.")
                } else {
                    Text("New passwords will use a key it never gets, and it erases its passwords and clips when it next comes online. If it was lost or stolen, also change the passwords that mattered.")
                }
            }
        }
    }
}
