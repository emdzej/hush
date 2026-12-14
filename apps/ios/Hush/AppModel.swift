import SwiftUI
import NetworkExtension
import AuthenticationServices
import UIKit
import LocalAuthentication
import UniformTypeIdentifiers


/// Everything the UI shows, fetched together so a screen never mixes two moments in time.
struct Snapshot {
    var status: StatusInfo
    var devices: [DeviceInfo] = []
    var pending: [PendingInfo] = []
    var discovered: [DiscoveredInfo] = []
    var clips: [ClipInfo] = []
    var entries: [EntrySummary] = []
    var advertisement: Advertisement?
}

/// Owns the Rust engine and mirrors its state for SwiftUI. Every engine call can block (network, disk),
/// so they all run on one background queue and never on the main thread.
@MainActor
final class AppModel: ObservableObject {
    @Published private(set) var status: StatusInfo?
    @Published private(set) var devices: [DeviceInfo] = []
    @Published private(set) var pending: [PendingInfo] = []
    @Published private(set) var discovered: [DiscoveredInfo] = []
    @Published private(set) var clips: [ClipInfo] = []
    @Published private(set) var entries: [EntrySummary] = []
    /// Shown once after creating an identity, then dropped from memory.
    @Published var recoveryPhrase: String?
    @Published var message: String?
    @Published var failure: String?

    private var hush: Hush?
    /// Whether the engine should be running (the app is in front), and whether a start is under way. A start
    /// that finishes after the app went to the background shuts the engine down again at once.
    private var wanted = false
    private var starting = false
    private var poller: Task<Void, Never>?
    private let queue = DispatchQueue(label: "app.hush.engine", qos: .userInitiated)
    private var lastIdentitySync = ""
    /// Bonjour browse and advertise; the engine's own mDNS is off on iOS (see BonjourDiscovery).
    private var bonjour: BonjourDiscovery?
    /// Bluetooth LE: lets the Mac or PC reach this phone when there is no shared network.
    private var ble: BleLink?

    // MARK: lifecycle

    func start() {
        wanted = true
        guard hush == nil, !starting else { return }
        starting = true
        let dir = HushShared.dataDir.path
        let group = HushShared.keychainGroup
        let name = UIDevice.current.name
        Task {
            defer { starting = false }
            do {
                let h = try await run { try Hush.start(dataDir: dir, deviceName: name, keychainGroup: group, useFileKeystore: false, listenPort: 0, discovery: false) }
                guard wanted else { h.shutdown(); return }
                hush = h
                // The clips keyboard reads the database key from a group of its own (L33).
                if let from = group, let to = HushShared.clipsGroup { try? publishClipKey(fromGroup: from, toGroup: to) }
                startBonjour()
                let link = BleLink(hush: h)
                ble = link
                link.start()
                poll()
            } catch { failure = describe(error) }
        }
    }

    /// Stop networking and release the database. Called when the app goes to the background: iOS kills
    /// apps that are suspended while holding a lock on a database in a shared container.
    func stop() {
        wanted = false
        // Finish releasing the database before iOS suspends the app.
        let task = UIApplication.shared.beginBackgroundTask(withName: "Hush stop")
        defer { if task != .invalid { UIApplication.shared.endBackgroundTask(task) } }
        poller?.cancel()
        poller = nil
        bonjour?.stop()
        bonjour = nil
        ble?.stop()
        ble = nil
        hush?.shutdown()
        hush = nil
    }

    private func startBonjour() {
        let b = BonjourDiscovery(
            onFound: { [weak self] f in
                Task { @MainActor in
                    _ = try? await self?.engine { $0.noteDiscovered(name: f.txt.name, key: f.txt.key, net: f.txt.net, identityName: f.txt.identityName, addrs: f.addrs) }
                }
            },
            onLost: { [weak self] key in
                Task { @MainActor in _ = try? await self?.engine { $0.forgetDiscovered(key: key) } }
            })
        bonjour = b
        b.start()
    }

    private func poll() {
        poller?.cancel()
        poller = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refresh()
                try? await Task.sleep(for: .seconds(1.5))
            }
        }
    }

    // MARK: engine access

    private func run<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { cont in
            queue.async { cont.resume(with: Result { try work() }) }
        }
    }

    private func engine<T: Sendable>(_ work: @escaping @Sendable (Hush) throws -> T) async throws -> T {
        guard let h = hush else { throw HushError.Failed(message: String(localized: "The engine is not running")) }
        return try await run { try work(h) }
    }

    func describe(_ e: Error) -> String {
        if case let HushError.Failed(message) = e { return message }
        return e.localizedDescription
    }

    private func attempt(_ work: () async throws -> Void) async {
        do { try await work() } catch { failure = describe(error) }
    }

    func refresh() async {
        guard let h = hush else { return }
        let snap: Snapshot? = try? await run {
            let st = h.status()
            var s = Snapshot(status: st)
            s.advertisement = h.advertisement()
            s.discovered = h.discovered()
            #if DEBUG
            // Screenshot runs: `-demoOnly "<device name>"` hides every other device on the network.
            if let only = UserDefaults.standard.string(forKey: "demoOnly") { s.discovered = s.discovered.filter { $0.name == only } }
            #endif
            if st.initialized {
                s.devices = (try? h.devices()) ?? []
                s.pending = h.pending()
                s.clips = (try? h.clipList(limit: 100)) ?? []
                s.entries = (try? h.vaultList()) ?? []
            }
            return s
        }
        guard let s = snap else { return }
        // Advertise once the port is known; re-advertises when the net id changes after joining.
        if let ad = s.advertisement { bonjour?.advertise(ad) }
        status = s.status
        devices = s.devices
        pending = s.pending
        discovered = s.discovered
        clips = s.clips
        if entries.map(\.id) != s.entries.map(\.id) || entries.map(\.title) != s.entries.map(\.title) { entries = s.entries }
        syncAutoFillIdentities()
        if s.status.initialized { await sendShared() }
        #if DEBUG
        await demoJoinIfRequested()
        await demoFetchIfRequested()
        if UserDefaults.standard.bool(forKey: "demoReader"), !demoReported, status?.initialized == true {
            demoReported = true
            FileHandle.standardError.write(Data(("READER-CHECK\n" + ReaderCheck.report() + "\n").utf8))
        }
        #endif
    }

    #if DEBUG
    /// Debug builds only: `-demoJoin "<device name>"` joins that discovered device, so the simulator can be
    /// driven from a script without UI automation.
    private var demoFetched = Set<String>()
    /// Debug builds only: `-demoFetch YES` fetches every uncached clip, exactly as tapping it would.
    private func demoFetchIfRequested() async {
        guard UserDefaults.standard.bool(forKey: "demoFetch") else { return }
        for c in clips where !c.cached && c.online && !demoFetched.contains(c.id) {
            demoFetched.insert(c.id)
            _ = try? await engine { try $0.clipContent(id: c.id) }
        }
    }
    private var demoReported = false
    private var demoJoined = false
    private var demoCodeShown: Date?
    private func demoJoinIfRequested() async {
        // The join waits for "Yes, the same code" on this side too: press it a few seconds after the code appears,
        // so a script has time to take a picture of it.
        if demoJoined, status?.joiningCode != nil, UserDefaults.standard.string(forKey: "demoJoin") != nil {
            if let t = demoCodeShown {
                if Date().timeIntervalSince(t) > 4 { demoCodeShown = .distantFuture; await joinConfirm(true) }
            } else { demoCodeShown = Date() }
            return
        }
        guard !demoJoined, let want = UserDefaults.standard.string(forKey: "demoJoin"),
              status?.initialized == false, status?.joiningCode == nil,
              let d = discovered.first(where: { $0.name == want && !$0.net.isEmpty }) else { return }
        demoJoined = true
        await join(addresses: d.addrs)
    }
    #endif

    // MARK: identity and joining

    /// `name` is what devices joining this identity see ("Michał", "Family").
    func createIdentity(name: String) async {
        await attempt { recoveryPhrase = try await engine { try $0.initNamed(name: name) } }
        await refresh()
    }

    /// Send whatever was shared to Hush from other apps while it was closed (see Outbox).
    private var sending = false
    func sendShared() async {
        guard !sending, !Outbox.shared.pending().isEmpty else { return }
        sending = true; defer { sending = false }
        let n = (try? await engine { h in
            Outbox.shared.drain { item in
                let data = try Data(contentsOf: item.data)
                _ = try h.clipSend(data: data, mime: item.meta.mime, name: item.meta.name, concealed: item.meta.concealed)
            }
        }) ?? 0
        if n > 0 { message = String(localized: "Sent \(n) shared items to your devices") }
    }

    /// Apple Passwords' "Export Data to Another App": fetch the logins with the one-time token and add them.
    func importFromPasswords(token: UUID) async {
        guard #available(iOS 26.0, *) else { failure = String(localized: "Importing from Passwords needs iOS 26."); return }
        guard status?.initialized == true else {
            failure = String(localized: "Create or join an identity first, then export from Passwords again."); return
        }
        do {
            let export = try await ASCredentialImportManager().importCredentials(token: token)
            let (logins, skipped) = CredentialExchange.logins(from: export)
            let n = try await engine { h in
                for l in logins { _ = try h.vaultPut(id: nil, title: l.title, url: l.url, username: l.username, password: l.password, notes: l.notes, otp: l.otp, fields: []) }
                return logins.count
            }
            var text = String(localized: "Imported \(n) logins from \(export.exporterDisplayName)")
            if skipped > 0 { text += " " + String(localized: "Skipped \(skipped) items Hush does not store, such as passkeys or cards.") }
            message = text
        } catch {
            failure = String(localized: "Import from Passwords failed: \(describe(error))")
        }
        await refresh()
    }

    func renameIdentity(_ name: String) async {
        await attempt { try await engine { try $0.setIdentityName(name: name) } }
        await refresh()
    }

    func restore(phrase: String, name: String) async {
        await attempt { try await engine { try $0.restoreNamed(phrase: phrase, name: name) } }
        await refresh()
    }

    /// Returns the code to compare with the other device's screen.
    func join(addresses: [String]) async {
        await attempt { _ = try await engine { try $0.joinStart(addrs: addresses) } }
        await refresh()
    }

    /// On this (joining) device: whether the other device shows the same code. The join finishes only after true.
    func joinConfirm(_ same: Bool) async {
        await attempt { try await engine { try $0.joinConfirm(sameCode: same) } }
        await refresh()
    }

    // MARK: the gate

    private var authenticatedAt: Date?

    /// Asked before a password is shown or copied, before exporting, and before a device is approved or removed (H2,
    /// H6): Face ID, Touch ID or the passcode, then not again for five minutes. A phone with no passcode has nothing
    /// to ask for, so the action goes ahead, as on Android.
    func authenticate(_ reason: String) async -> Bool {
        if let t = authenticatedAt, Date().timeIntervalSince(t) < 300 { return true }
        let ctx = LAContext()
        var err: NSError?
        guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else { return true }
        do {
            let ok = try await ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
            if ok { authenticatedAt = Date() }
            return ok
        } catch { return false }
    }

    /// The grace period ends when the app leaves the screen.
    func endGrace() { authenticatedAt = nil }

    /// Copies a password or code after the gate.
    func copyGated(_ s: String) async {
        guard await authenticate(String(localized: "Copy a password")) else { return }
        copySecret(s)
    }

    func approve(_ p: PendingInfo) async {
        guard await authenticate(String(localized: "Approve “\(p.name)” joining your devices")) else { return }
        await attempt { try await engine { try $0.approve(code: p.code) } }
        await refresh()
    }

    func deny(_ p: PendingInfo) async {
        await attempt { try await engine { try $0.deny(code: p.code) } }
        await refresh()
    }

    func remove(_ d: DeviceInfo) async {
        guard await authenticate(String(localized: "Remove “\(d.name)” from your devices")) else { return }
        await attempt { try await engine { try $0.removeDevice(key: d.key) } ; message = String(localized: "\(d.name) removed") }
        await refresh()
    }

    // MARK: clips

    /// Fetch (if needed) and put the clip on the pasteboard, or hand back a file to share.
    func copy(_ c: ClipInfo) async -> URL? {
        do {
            let data = try await engine { try $0.clipContent(id: c.id) }
            // On this iPhone only: Universal Clipboard would carry it through Apple's servers to the user's other
            // Apple devices, which have Hush for that (L10).
            if c.mime.hasPrefix("text/"), let s = String(data: data, encoding: .utf8) {
                UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: s]], options: [.localOnly: true])
                message = String(localized: "Copied")
            } else if c.mime.hasPrefix("image/"), UIImage(data: data) != nil {
                let type = UTType(mimeType: c.mime) ?? .png
                UIPasteboard.general.setItems([[type.identifier: data]], options: [.localOnly: true])
                message = String(localized: "Image copied")
            } else {
                // Shared from a folder of their own, under a cleaned name, and removed after ten minutes (L29).
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("clips", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                Fmt.pruneOldFiles(in: dir)
                let url = dir.appendingPathComponent(Fmt.safeFileName(c.name, fallback: "clip-\(c.id.prefix(6))"))
                try data.write(to: url, options: [.completeFileProtection])
                return url
            }
        } catch { failure = describe(error) }
        return nil
    }

    func image(for c: ClipInfo) async -> UIImage? {
        guard c.cached else { return nil }
        return try? await engine { UIImage(data: try $0.clipContent(id: c.id)) }
    }

    func sendPasteboard() async {
        let pb = UIPasteboard.general
        await attempt {
            if pb.hasImages, let png = pb.image?.pngData() {
                _ = try await engine { try $0.clipSend(data: png, mime: "image/png", name: "Image.png", concealed: false) }
            } else if let s = pb.string, !s.isEmpty {
                _ = try await engine { try $0.clipSend(data: Data(s.utf8), mime: "text/plain", name: nil, concealed: false) }
            } else {
                throw HushError.Failed(message: String(localized: "The pasteboard is empty"))
            }
            message = String(localized: "Sent to your other devices")
        }
        await refresh()
    }

    func pin(_ c: ClipInfo) async {
        await attempt { try await engine { try $0.clipPin(id: c.id, pinned: !c.pinned) } }
        await refresh()
    }

    // MARK: passwords

    /// The login's current one-time code (nil if it has none or the setup cannot be read).
    func code(_ id: String) async -> OtpCode? {
        try? await engine { try $0.vaultCode(id: id) }
    }

    func detail(_ id: String) async -> EntryDetail? {
        do { return try await engine { try $0.vaultGet(id: id) } } catch { failure = describe(error); return nil }
    }

    /// Saves and returns true, or shows why not (an unreadable one-time-code setup, for one).
    @discardableResult
    func save(id: String?, title: String, url: String, username: String, password: String, notes: String, otp: String,
              fields: [FieldInfo]) async -> Bool {
        do { _ = try otpNormalise(input: otp, issuer: title, account: username) } catch { failure = describe(error); return false }
        await attempt { _ = try await engine { try $0.vaultPut(id: id, title: title, url: url, username: username, password: password, notes: notes, otp: otp, fields: fields) } }
        await refresh()
        return failure == nil
    }

    /// Saves a Wi-Fi network and returns true, or shows why not (a WPA password under 8 characters, for one).
    @discardableResult
    func saveWifi(id: String?, title: String, wifi: WifiInfo, password: String, notes: String) async -> Bool {
        if let problem = wifiCheck(wifi: wifi, password: password) { failure = problem; return false }
        await attempt { _ = try await engine { try $0.vaultPutWifi(id: id, title: title, wifi: wifi, password: password, notes: notes) } }
        await refresh()
        return failure == nil
    }

    /// Ask iOS to join the network; it shows its own confirmation first.
    func join(_ wifi: WifiInfo, password: String) async {
        let c: NEHotspotConfiguration
        switch wifi.security {
        case "none": c = NEHotspotConfiguration(ssid: wifi.ssid)
        case "wep": c = NEHotspotConfiguration(ssid: wifi.ssid, passphrase: password, isWEP: true)
        default: c = NEHotspotConfiguration(ssid: wifi.ssid, passphrase: password, isWEP: false)
        }
        c.hidden = wifi.hidden
        do {
            try await NEHotspotConfigurationManager.shared.apply(c)
            message = String(localized: "Joining \(wifi.ssid)")
        } catch let e as NSError where e.domain == NEHotspotConfigurationErrorDomain && e.code == NEHotspotConfigurationError.alreadyAssociated.rawValue {
            message = String(localized: "Already on \(wifi.ssid)")
        } catch let e as NSError where e.domain == NEHotspotConfigurationErrorDomain && e.code == NEHotspotConfigurationError.userDenied.rawValue {
            // The user said no in the system prompt: nothing to report.
        } catch {
            failure = describe(error)
        }
    }

    func delete(_ e: EntrySummary) async {
        await attempt { try await engine { try $0.vaultDelete(id: e.id) } }
        await refresh()
    }

    func importCSV(_ data: Data) async {
        await attempt {
            let n = try await engine { try $0.importCsv(data: data) }
            message = String(localized: "Imported \(n) passwords. Delete the CSV file now: it holds them in plain text.")
        }
        await refresh()
    }

    /// A backup that only the recovery phrase opens, to save somewhere else (H3). Hush also keeps one a day here.
    func backupData() async -> Data? {
        guard await authenticate(String(localized: "Save a backup of every password")) else { return nil }
        do { return try await engine { try $0.backupData() } } catch { failure = describe(error); return nil }
    }

    /// Bring back the passwords in a backup, opened with the recovery phrase. Returns how many came back.
    func restoreBackup(phrase: String, data: Data) async -> UInt32? {
        do {
            let n = try await engine { try $0.restoreBackup(phrase: phrase, data: data) }
            await refresh()
            return n
        } catch { failure = describe(error); return nil }
    }

    /// Two devices removed each other: a removal the recovery phrase signs settles it (H1).
    func remove(_ d: DeviceInfo, phrase: String) async {
        guard await authenticate(String(localized: "Remove “\(d.name)” from your devices")) else { return }
        await attempt { try await engine { try $0.removeDeviceWithPhrase(key: d.key, phrase: phrase) } ; message = String(localized: "\(d.name) removed") }
        await refresh()
    }

    func exportEncrypted(passphrase: String) async -> Data? {
        guard await authenticate(String(localized: "Export every password")) else { return nil }
        do { return try await engine { try $0.exportEncrypted(passphrase: passphrase) } } catch { failure = describe(error); return nil }
    }

    func setPaused(_ p: Bool) async {
        await attempt { try await engine { $0.setPaused(paused: p) } }
        await refresh()
    }

    func setClipKeep(ms: UInt64, count: UInt32) async {
        await attempt { try await engine { try $0.setClipKeep(keepMs: ms, keepCount: count) } }
        await refresh()
    }

    func setPreviews(_ on: Bool) async {
        await attempt { try await engine { try $0.setPreviews(on: on) } }
        await refresh()
    }

    /// Copy a secret that clears itself: expires from the pasteboard after 30 s and never goes to other devices.
    func copySecret(_ s: String) {
        UIPasteboard.general.setItems([["public.utf8-plain-text": s]], options: [.expirationDate: Date().addingTimeInterval(30), .localOnly: true])
        message = String(localized: "Copied. Clears in 30 seconds.")
    }

    // MARK: system AutoFill suggestions

    private func syncAutoFillIdentities() {
        let key = entries.map { $0.id + $0.url + $0.username }.joined(separator: "|")
        guard key != lastIdentitySync else { return }
        lastIdentitySync = key
        IdentitySync.replace(with: entries)
    }
}
