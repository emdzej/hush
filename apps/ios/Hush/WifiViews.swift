import SwiftUI

// Wi-Fi networks in the vault: the detail with its join QR code and Join button, and the add/edit form (scan a
// network's QR code, or paste one). The QR code comes from the engine, the same on every platform.

struct WifiDetailView: View {
    @EnvironmentObject var model: AppModel
    let detail: EntryDetail
    let wifi: WifiInfo
    @State private var reveal = false
    /// The QR encodes the password: drawn only when asked for, and for a minute (M18).
    @State private var showQR = false

    private var qr: QrCode? { try? wifiQr(wifi: wifi, password: detail.password) }

    var body: some View {
        Section {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Network").font(.caption).foregroundStyle(Brand.secondaryText)
                    Text(wifi.ssid)
                }
                Spacer()
                Button { model.copySecret(wifi.ssid) } label: { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
                    .accessibilityLabel("Copy network name")
            }
            if wifi.security != "none" {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Password").font(.caption).foregroundStyle(Brand.secondaryText)
                        Text(reveal ? detail.password : String(repeating: "•", count: max(8, min(detail.password.count, 16))))
                            .font(.system(.body, design: .monospaced))
                    }
                    Spacer()
                    Button { if reveal { reveal = false } else { Task { reveal = await model.authenticate(String(localized: "Show a password")) } } } label: { Image(systemName: reveal ? "eye.slash" : "eye") }.buttonStyle(.borderless)
                    Button { Task { await model.copyGated(detail.password) } } label: { Image(systemName: "doc.on.doc") }.buttonStyle(.borderless)
                }
            }
            LabeledContent("Security", value: WifiSecurity.label(wifi.security))
            if wifi.hidden { LabeledContent("Hidden network", value: String(localized: "Yes")) }
        }
        Section {
            Button { Task { await model.join(wifi, password: detail.password) } } label: { Label("Join this network", systemImage: "wifi") }
        }
        if let q = qr {
            Section {
                if showQR {
                    VStack(spacing: 10) {
                        QRView(size: Int(q.size), modules: q.modules).frame(width: 220, height: 220)
                            .accessibilityLabel(String(localized: "QR code to join \(wifi.ssid)"))
                        Text("Point a phone's camera at this code to join.").font(.footnote).foregroundStyle(Brand.secondaryText)
                    }
                    .frame(maxWidth: .infinity).padding(.vertical, 6)
                    .task { try? await Task.sleep(for: .seconds(60)); showQR = false }
                } else {
                    Button { Task { showQR = await model.authenticate(String(localized: "Show the network's QR code")) } } label: { Label("Show QR code", systemImage: "qrcode") }
                }
            }
        }
    }
}

enum WifiSecurity {
    static let all = ["wpa", "wep", "none"]
    static func label(_ s: String) -> String {
        switch s {
        case "wep": "WEP"
        case "none": String(localized: "Open (no password)")
        default: "WPA/WPA2/WPA3"
        }
    }
}

/// Dark modules on white with a 4-module quiet zone: cameras need both, in dark mode too.
struct QRView: View {
    let size: Int
    let modules: [Bool]

    var body: some View {
        Canvas { ctx, area in
            let m = min(area.width, area.height) / CGFloat(size + 8)
            ctx.fill(Path(CGRect(origin: .zero, size: area)), with: .color(.white))
            for y in 0..<size {
                for x in 0..<size where modules[y * size + x] {
                    ctx.fill(Path(CGRect(x: (CGFloat(x) + 4) * m, y: (CGFloat(y) + 4) * m, width: m + 0.5, height: m + 0.5)), with: .color(.black))
                }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .opacity(modules.count == size * size ? 1 : 0)
    }
}

struct EditWifiView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let existing: EntryDetail?
    @State private var title = ""
    @State private var ssid = ""
    @State private var security = "wpa"
    @State private var hidden = false
    @State private var password = ""
    @State private var notes = ""
    @State private var scanning = false

    private var savable: Bool { !ssid.trimmingCharacters(in: .whitespaces).isEmpty && (security == "none" || !password.isEmpty) }

    var body: some View {
        NavigationStack {
            Form {
                TextField("Network name", text: $ssid).textInputAutocapitalization(.never).autocorrectionDisabled()
                Picker("Security", selection: $security) {
                    ForEach(WifiSecurity.all, id: \.self) { Text(WifiSecurity.label($0)).tag($0) }
                }
                if security != "none" { SecureField("Password", text: $password) }
                Toggle("Hidden network", isOn: $hidden)
                Section {
                    if QRScanner.isAvailable {
                        Button { scanning = true } label: { Label("Scan QR code", systemImage: "qrcode.viewfinder") }
                    }
                    Button { paste() } label: { Label("Paste QR screenshot", systemImage: "doc.on.clipboard") }
                } footer: { Text("Routers and other phones show a QR code for their Wi-Fi.") }
                TextField("Notes", text: $notes, axis: .vertical)
            }
            .sheet(isPresented: $scanning) {
                QRScanner { found in if use(found) { scanning = false } }.ignoresSafeArea()
            }
            .navigationTitle(existing == nil ? String(localized: "New Wi-Fi network") : String(localized: "Edit"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        let w = WifiInfo(ssid: ssid, security: security, hidden: hidden)
                        Task {
                            if await model.saveWifi(id: existing?.id, title: title, wifi: w, password: security == "none" ? "" : password, notes: notes) { dismiss() }
                        }
                    }.disabled(!savable)
                }
            }
            .onAppear {
                if let e = existing, let w = e.wifi {
                    title = e.title; ssid = w.ssid; security = w.security; hidden = w.hidden; password = e.password; notes = e.notes
                }
            }
        }
    }

    @discardableResult
    private func use(_ text: String) -> Bool {
        guard let s = wifiParseQr(text: text) else { return false }
        ssid = s.wifi.ssid; security = s.wifi.security; hidden = s.wifi.hidden; password = s.password
        return true
    }

    private func paste() {
        let pb = UIPasteboard.general
        if let s = pb.string, use(s) { return }
        if let img = pb.image, let found = QRScanner.decode(img), use(found) { return }
        model.failure = String(localized: "No Wi-Fi QR code to paste. Copy a screenshot of it, then try again.")
    }
}
