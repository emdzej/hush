import SwiftUI
import AppKit
import HushKit
import UniformTypeIdentifiers

/// State of the management window. The daemon is the source of truth; this polls it and offers the actions the
/// views need. It never logs secrets, and holds the recovery phrase only between creating an identity and the
/// user confirming they wrote it down.
@MainActor
final class AppModel: ObservableObject {
    enum Section: String, CaseIterable, Identifiable {
        case clips, passwords, devices, settings
        var id: String { rawValue }
        var title: String {
            switch self { case .clips: String(localized: "Clips"); case .passwords: String(localized: "Passwords"); case .devices: String(localized: "Devices"); case .settings: String(localized: "Settings") }
        }
        var symbol: String {
            switch self { case .clips: "doc.on.clipboard"; case .passwords: "key.fill"; case .devices: "laptopcomputer.and.iphone"; case .settings: "gearshape" }
        }
    }

    struct Banner: Identifiable, Equatable {
        let id = UUID()
        let text: String
        let isError: Bool
    }

    let client: HushClient
    @Published var reachable = false
    @Published var loaded = false
    @Published var status: HushStatus?
    @Published var devices: [DeviceInfo] = []
    @Published var peers: [HushPeer] = []
    @Published var pending: [PendingJoin] = []
    @Published var discovered: [DiscoveredDevice] = []
    @Published var clips: [ClipSummary] = []
    @Published var logins: [EntrySummary] = []
    @Published var section: Section = .clips
    @Published var banner: Banner?
    #if DEBUG
    /// Offscreen rendering only: put a phrase on the phrase screen without a daemon.
    func previewPhrase(_ p: String?) { recoveryPhrase = p }
    #endif

    /// The 24 words, from creating the identity until the user confirms. Never written anywhere by the app.
    @Published private(set) var recoveryPhrase: String?
    /// How many views show a secret right now (a revealed password, a one-time code, a Wi-Fi QR). While any do, the
    /// main window is kept out of screenshots and screen recordings (M18, L22).
    @Published var secretsOnScreen = 0

    init(client: HushClient) { self.client = client }

    var initialized: Bool { status?.initialized ?? false }
    /// While the recovery phrase is on screen the window is kept out of screenshots and screen recordings.
    var protectCapture: Bool { recoveryPhrase != nil }

    // MARK: polling

    func refresh() async {
        do {
            status = try await client.status()
            reachable = true
        } catch {
            reachable = false
            loaded = true
            return
        }
        loaded = true
        guard let s = status else { return }
        if s.initialized {
            devices = (try? await client.devices()) ?? devices
            peers = (try? await client.peers()) ?? peers
            pending = (try? await client.pending()) ?? pending
            clips = (try? await client.clipList(limit: 200)) ?? clips
            logins = (try? await client.vaultList()) ?? logins
        } else {
            devices = []; peers = []; pending = []; clips = []; logins = []
        }
    }

    func refreshDiscovered() async {
        discovered = (try? await client.discovered()) ?? []
    }

    // MARK: feedback

    func show(_ text: String, error: Bool = false) {
        let b = Banner(text: text, isError: error)
        banner = b
        Task {
            try? await Task.sleep(nanoseconds: error ? 9_000_000_000 : 5_000_000_000)
            if banner == b { banner = nil }
        }
    }

    /// Run an action, turning a failure into a visible message. Returns nil on failure.
    @discardableResult
    func attempt<T>(_ op: () async throws -> T) async -> T? {
        do { return try await op() } catch {
            show(error.localizedDescription, error: true)
            return nil
        }
    }

    // MARK: identity

    func createIdentity(name: String) async {
        guard let phrase = await attempt({ try await client.initIdentity(name: name) }) else { return }
        recoveryPhrase = phrase
        await refresh()
    }

    /// The user wrote the words down: forget them.
    func confirmPhrase() { recoveryPhrase = nil }

    func join(target: String) async -> String? {
        await attempt { try await client.join(target: target) }
    }

    func restore(phrase: String, name: String = "") async -> Bool {
        guard await attempt({ try await client.restore(phrase: phrase, name: name) }) != nil else { return false }
        await refresh()
        return true
    }
}

// MARK: file dialogs, with test hooks

/// Open and save panels. In debug builds only, the environment can supply the chosen path instead of showing a panel
/// (`HUSHMAC_TEST_OPEN_PATH`, `HUSHMAC_TEST_SAVE_PATH`) for automated verification; release builds always show the panel.
@MainActor
enum Files {
    static func open(message: String, types: [UTType] = []) -> URL? {
        #if DEBUG
        if let p = ProcessInfo.processInfo.environment["HUSHMAC_TEST_OPEN_PATH"], !p.isEmpty { return URL(fileURLWithPath: p) }
        #endif
        let panel = NSOpenPanel()
        panel.message = message
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        if !types.isEmpty { panel.allowedContentTypes = types }
        return panel.runModal() == .OK ? panel.url : nil
    }

    static func save(suggested: String, message: String) -> URL? {
        #if DEBUG
        if let p = ProcessInfo.processInfo.environment["HUSHMAC_TEST_SAVE_PATH"], !p.isEmpty { return URL(fileURLWithPath: p) }
        #endif
        let panel = NSSavePanel()
        panel.message = message
        panel.nameFieldStringValue = suggested
        panel.canCreateDirectories = true
        return panel.runModal() == .OK ? panel.url : nil
    }

    /// Write a file only the owner can read (backups hold every password, even though they are encrypted).
    static func writePrivate(_ data: Data, to url: URL) throws {
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    static func mime(for url: URL) -> String {
        UTType(filenameExtension: url.pathExtension.lowercased())?.preferredMIMEType ?? "application/octet-stream"
    }

    static let maxClipBytes = 100 * 1024 * 1024
}
