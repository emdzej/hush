import SwiftUI

struct DevicesView: View {
    @EnvironmentObject var model: AppModel
    @State private var removing: DeviceInfo?

    var body: some View {
        NavigationStack {
            List {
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
                Button("Remove", role: .destructive) { if let d = removing { Task { await model.remove(d) } } }
                Button("Cancel", role: .cancel) {}
            } message: { Text("New passwords will use a key it never gets, and it erases its passwords and clips when it next comes online. If it was lost or stolen, also change the passwords that mattered.") }
        }
    }
}
