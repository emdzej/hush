import AppKit
import SwiftUI
import HushKit

// MARK: model

@MainActor
final class PopupModel: ObservableObject {
    enum Mode { case clips, passwords }

    @Published var mode: Mode = .clips
    @Published var query = ""
    @Published var selected = 0
    @Published var clips: [ClipSummary] = []
    @Published var entries: [EntrySummary] = []
    @Published var chip: String?
    /// Set by the first Enter on a list narrowed by the window title, which a web page chooses: a login picked that
    /// way is typed only on a second press (M25).
    var chipConfirmed = false
    @Published var revealed: [String: String] = [:]
    @Published var message: String?
    @Published var loading = false
    var nowMs: UInt64 = UInt64(Date().timeIntervalSince1970 * 1000)
    /// All logins; `entries` is these narrowed by `chip` when one is active.
    var allEntries: [EntrySummary] = []

    var visibleClips: [ClipSummary] { Display.filter(clips, query: query) }
    var visibleEntries: [EntrySummary] { Display.filter(entries, query: query) }
    var count: Int { mode == .clips ? visibleClips.count : visibleEntries.count }

    func reset(_ mode: Mode) {
        self.mode = mode
        query = ""; selected = 0; clips = []; entries = []; allEntries = []; chip = nil; chipConfirmed = false
        revealed.removeAll(); message = nil; loading = true
        nowMs = UInt64(Date().timeIntervalSince1970 * 1000)
    }

    func move(_ delta: Int) {
        guard count > 0 else { return }
        selected = min(max(selected + delta, 0), count - 1)
    }

    func clampSelection() { selected = count == 0 ? 0 : min(selected, count - 1) }

    func setEntries(_ all: [EntrySummary], terms: [String]) {
        allEntries = all
        if let n = ContextFilter.narrow(all, terms: terms) { entries = n.entries; chip = n.chip } else { entries = all; chip = nil }
        chipConfirmed = false
        clampSelection()
    }

    func dropChip() { chip = nil; entries = allEntries; selected = 0 }
}

// MARK: panel

/// A panel that takes keyboard input without activating Hush, so the app you are typing in stays frontmost.
final class PopupPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    init(size: CGSize) {
        super.init(contentRect: CGRect(origin: .zero, size: size),
                   styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isFloatingPanel = true
        level = .popUpMenu
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        animationBehavior = .none
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        sharingType = .none // keep passwords and clips out of screen recordings and captures
    }
}

// MARK: controller

struct DebugOptions {
    var capturable = false
    var snapshotPath: String?
}

@MainActor
final class PopupController {
    static let size = CGSize(width: 520, height: 378)

    let client: HushClient
    let model = PopupModel()
    private(set) var panel: PopupPanel
    private var monitor: Any?
    private var front: NSRunningApplication?
    private var context = FrontContext()
    private(set) var anchor: Anchor?
    var onNotice: ((String) -> Void)?

    init(client: HushClient) {
        self.client = client
        panel = PopupPanel(size: Self.size)
        let host = NSHostingView(rootView: PopupView(model: model))
        host.frame = CGRect(origin: .zero, size: Self.size)
        panel.contentView = host
    }

    var isVisible: Bool { panel.isVisible }
    var mode: PopupModel.Mode { model.mode }

    func toggle(_ mode: PopupModel.Mode, debug: DebugOptions? = nil) async {
        if panel.isVisible { hide(); if model.mode == mode { return } }
        await present(mode, debug: debug)
    }

    func present(_ mode: PopupModel.Mode, debug: DebugOptions? = nil) async {
        front = AX.frontmost()
        context = AX.context(for: front)
        let a = AX.resolveAnchor(for: front)
        anchor = a
        model.reset(mode)
        if debug?.capturable == true { panel.sharingType = .readOnly } else { panel.sharingType = .none }

        let screens = NSScreen.screens.map(\.visibleFrame)
        panel.setFrameOrigin(Geometry.popupOrigin(anchor: a.rect, size: Self.size, screens: screens))
        panel.makeKeyAndOrderFront(nil) // deliberately no NSApp.activate: the app in front keeps focus
        installMonitor()
        await load()
    }

    func hide() {
        panel.orderOut(nil)
        if let m = monitor { NSEvent.removeMonitor(m); monitor = nil }
        model.revealed.removeAll()
    }

    private func load() async {
        do {
            switch model.mode {
            case .clips:
                model.clips = try await client.clipList(limit: 50)
            case .passwords:
                let all = try await client.vaultList()
                model.setEntries(all, terms: ContextFilter.terms(appName: context.appName, windowTitle: context.windowTitle))
            }
            model.message = nil
        } catch {
            model.message = error.localizedDescription
        }
        model.loading = false
        model.clampSelection()
    }

    // MARK: keyboard

    private func installMonitor() {
        if monitor != nil { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self = self, event.window === self.panel else { return event }
            return self.handle(event) ? nil : event
        }
    }

    /// Returns true when the key was ours. Plain typing falls through to the search field.
    func handle(_ e: NSEvent) -> Bool {
        let cmd = e.modifierFlags.contains(.command)
        let chars = e.charactersIgnoringModifiers?.lowercased() ?? ""
        switch e.keyCode {
        case 126: model.move(-1); return true            // up
        case 125: model.move(1); return true             // down
        case 53: hide(); return true                     // esc
        case 36, 76:                                     // return, enter
            activate(.primary); return true
        case 48:                                         // tab: user, tab, password
            if model.mode == .passwords { activate(.userThenPass) }; return true
        case 51 where model.query.isEmpty && model.chip != nil && model.mode == .passwords:
            model.dropChip(); return true                // backspace on an empty search removes the chip
        default: break
        }
        if cmd {
            switch chars {
            case "r" where model.mode == .passwords: reveal(); return true
            case "c" where model.mode == .passwords: activate(.copy); return true
            case "u" where model.mode == .passwords: activate(.userOnly); return true
            case "o" where model.mode == .passwords: activate(.code); return true
            case "p" where model.mode == .clips: pin(); return true
            case "1", "2", "3", "4", "5", "6", "7", "8", "9": quick(Int(chars)! - 1); return true
            default: return false
            }
        }
        // A bare digit picks a clip, never a password: one stray key would type it into the app in front (M25).
        if model.mode == .clips, model.query.isEmpty, e.modifierFlags.intersection([.control, .option]).isEmpty,
           let d = Int(chars), (1...9).contains(d) {
            quick(d - 1); return true
        }
        return false
    }

    private func quick(_ index: Int) {
        guard index < model.count else { return }
        model.selected = index
        activate(.primary)
    }

    // MARK: actions

    enum Action { case primary, userThenPass, userOnly, copy, code }

    func activate(_ action: Action) {
        guard model.count > 0 else { return }
        switch model.mode {
        case .clips: chooseClip(model.visibleClips[model.selected])
        case .passwords:
            if action != .copy, model.chip != nil, !model.chipConfirmed {
                model.chipConfirmed = true
                model.message = String(localized: "Matched by the window title, which a web page can choose. Check the site, then press again to type.")
                return
            }
            chooseEntry(model.visibleEntries[model.selected], action)
        }
    }

    func chooseClip(_ c: ClipSummary) {
        if Display.state(c) == .deviceOffline { model.message = String(localized: "\(c.originName) is offline, so this clip cannot be fetched"); return }
        if !c.cached { model.message = String(localized: "Fetching from \(c.originName)…") }
        Task {
            do {
                let content = try await client.clipGet(id: c.id)
                hide()
                try? await Task.sleep(nanoseconds: 60_000_000) // let the previous window regain key
                try await Paster.pasteClip(content)
            } catch {
                if panel.isVisible { model.message = error.localizedDescription } else { onNotice?(error.localizedDescription) }
            }
        }
    }

    func chooseEntry(_ e: EntrySummary, _ action: Action) {
        Task {
            do {
                if action == .code {
                    // The one-time code: computed now by hushd, typed like a password, never on the clipboard.
                    guard e.hasOtp else { model.message = String(localized: "\(e.title) has no one-time code. Add one in Hush > Passwords > Edit."); return }
                    let c = try await client.vaultCode(query: e.id)
                    hide()
                    try? await Task.sleep(nanoseconds: 120_000_000)
                    try await Paster.typeLogin(username: nil, password: c.code, tabBetween: false, into: front?.processIdentifier)
                    return
                }
                // The password is fetched now, at the moment of choosing, never when listing.
                let full = try await client.vaultGet(query: e.id)
                if action == .copy {
                    Paster.copySecret(full.password)
                    hide()
                    return
                }
                hide()
                try? await Task.sleep(nanoseconds: 120_000_000)
                switch action {
                case .userOnly: try await Paster.typeLogin(username: nil, password: full.username, tabBetween: false, into: front?.processIdentifier)
                case .userThenPass: try await Paster.typeLogin(username: full.username, password: full.password, tabBetween: true, into: front?.processIdentifier)
                default: try await Paster.typeLogin(username: nil, password: full.password, tabBetween: false, into: front?.processIdentifier)
                }
            } catch {
                if panel.isVisible { model.message = error.localizedDescription } else { onNotice?(error.localizedDescription) }
            }
        }
    }

    func reveal() {
        guard model.mode == .passwords, model.count > 0 else { return }
        let e = model.visibleEntries[model.selected]
        if model.revealed[e.id] != nil { model.revealed[e.id] = nil; return }
        Task {
            if let full = try? await client.vaultGet(query: e.id) {
                model.revealed[e.id] = full.password
                try? await Task.sleep(nanoseconds: 10_000_000_000) // hide again after 10 s
                model.revealed[e.id] = nil
            }
        }
    }

    func pin() {
        guard model.mode == .clips, model.count > 0 else { return }
        let c = model.visibleClips[model.selected]
        Task {
            try? await client.clipPin(id: c.id, pinned: !c.pinned)
            if let l = try? await client.clipList(limit: 50) { model.clips = l }
        }
    }

    // MARK: debugging

    /// Render the popup to a PNG without needing Screen Recording permission.
    func snapshot(to path: String) {
        guard let view = panel.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        if let png = rep.representation(using: .png, properties: [:]) { try? png.write(to: URL(fileURLWithPath: path)) }
    }
}

// MARK: views

struct PopupView: View {
    @ObservedObject var model: PopupModel

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.5)
            ZStack {
                rows
                if model.loading { ProgressView().controlSize(.small) }
                else if model.count == 0 { empty }
            }
            .frame(height: 6 * 48)
            Divider().opacity(0.5)
            footer
        }
        .frame(width: PopupController.size.width, height: PopupController.size.height)
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.regularMaterial))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Color.primary.opacity(0.12)))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    var header: some View {
        HStack(spacing: 10) {
            Image(systemName: model.mode == .clips ? "doc.on.clipboard" : "key.fill").foregroundStyle(.secondary)
            SearchField(text: $model.query, placeholder: model.mode == .clips ? String(localized: "Search clips") : String(localized: "Search logins"))
                .frame(height: 24)
            if let chip = model.chip, model.mode == .passwords {
                Button { model.dropChip() } label: {
                    HStack(spacing: 4) { Text(chip); Image(systemName: "xmark").font(.system(size: 9, weight: .bold)) }
                        .font(.system(size: 12, weight: .medium))
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(Capsule().fill(Color.accentColor.opacity(0.18)))
                }.buttonStyle(.plain).help("Show every login")
            } else if model.mode == .clips {
                Text("24 h").font(.system(size: 11)).foregroundStyle(.tertiary)
            }
        }
        .padding(.horizontal, 14).frame(height: 48)
    }

    var rows: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    if model.mode == .clips {
                        ForEach(Array(model.visibleClips.enumerated()), id: \.element.id) { i, c in
                            ClipRow(index: i, clip: c, selected: i == model.selected, nowMs: model.nowMs).id(i)
                        }
                    } else {
                        ForEach(Array(model.visibleEntries.enumerated()), id: \.element.id) { i, e in
                            EntryRow(index: i, entry: e, selected: i == model.selected, revealed: model.revealed[e.id]).id(i)
                        }
                    }
                }
            }
            .onChange(of: model.selected) { _, i in withAnimation(.none) { proxy.scrollTo(i) } }
        }
    }

    var empty: some View {
        VStack(spacing: 6) {
            Image(systemName: model.mode == .clips ? "tray" : "lock").font(.system(size: 22)).foregroundStyle(.tertiary)
            Text(model.message ?? (model.query.isEmpty
                 ? (model.mode == .clips ? String(localized: "Nothing copied in the last 24 hours") : String(localized: "The vault is empty"))
                 : String(localized: "No matches")))
                .font(.system(size: 12)).foregroundStyle(.secondary).multilineTextAlignment(.center).padding(.horizontal, 24)
        }
    }

    var footer: some View {
        HStack(spacing: 14) {
            if let m = model.message, model.count > 0 {
                Text(m).foregroundStyle(.orange).lineLimit(1)
            } else if model.mode == .clips {
                Hint("↵", String(localized: "paste")); Hint("⌘P", String(localized: "pin")); Hint("1–9", String(localized: "quick pick")); Hint("esc", String(localized: "close"))
            } else {
                Hint("↵", String(localized: "password")); Hint("⇥", String(localized: "user, then pass")); Hint("⌘U", String(localized: "user")); Hint("⌘O", String(localized: "code")); Hint("⌘R", String(localized: "reveal")); Hint("⌘C", String(localized: "copy"))
            }
            Spacer(minLength: 0)
        }
        .font(.system(size: 11)).foregroundStyle(.secondary)
        .padding(.horizontal, 14).frame(height: 32)
    }
}

struct Hint: View {
    let key: String, label: String
    init(_ k: String, _ l: String) { key = k; label = l }
    var body: some View {
        HStack(spacing: 4) {
            Text(key).font(.system(size: 10, weight: .semibold, design: .rounded))
                .padding(.horizontal, 4).padding(.vertical, 1)
                .background(RoundedRectangle(cornerRadius: 4).fill(Color.primary.opacity(0.1)))
            Text(label)
        }
    }
}

struct NumberBadge: View {
    let index: Int
    var body: some View {
        Text(index < 9 ? "\(index + 1)" : "").font(.system(size: 11, weight: .medium, design: .rounded))
            .foregroundStyle(.tertiary).frame(width: 14)
    }
}

struct ClipRow: View {
    let index: Int, clip: ClipSummary, selected: Bool, nowMs: UInt64

    var icon: String {
        switch Display.kind(mime: clip.mime) { case .text: return "text.alignleft"; case .image: return "photo"; case .file: return "doc" }
    }

    var body: some View {
        let state = Display.state(clip)
        HStack(spacing: 10) {
            NumberBadge(index: index)
            Image(systemName: icon).frame(width: 18).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                Text(Display.title(clip)).font(.system(size: 13)).lineLimit(1)
                Text(Display.subtitle(clip, nowMs: nowMs)).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            if clip.pinned { Image(systemName: "pin.fill").font(.system(size: 10)).foregroundStyle(.orange) }
            if state == .onDemand { Image(systemName: "icloud.and.arrow.down").font(.system(size: 11)).foregroundStyle(.tertiary) }
        }
        .padding(.horizontal, 14).frame(height: 48)
        .opacity(state == .deviceOffline ? 0.45 : 1)
        .background(selected ? Color.accentColor.opacity(0.22) : .clear)
    }
}

struct EntryRow: View {
    let index: Int, entry: EntrySummary, selected: Bool, revealed: String?
    var body: some View {
        HStack(spacing: 10) {
            NumberBadge(index: index)
            Image(systemName: "key.fill").frame(width: 18).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.title).font(.system(size: 13)).lineLimit(1)
                Text(entry.username).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            if entry.hasOtp {
                Image(systemName: "clock.badge.checkmark").font(.system(size: 11)).foregroundStyle(.secondary)
                    .help("Has a one-time code: ⌘O types it").accessibilityLabel("Has a one-time code")
            }
            Text(revealed ?? Display.mask()).font(.system(size: 12, design: .monospaced)).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.horizontal, 14).frame(height: 48)
        .background(selected ? Color.accentColor.opacity(0.22) : .clear)
    }
}

// MARK: search field

/// An NSTextField that grabs first responder as soon as the panel shows it; SwiftUI focus is unreliable
/// in a non-activating panel.
struct SearchField: NSViewRepresentable {
    @Binding var text: String
    let placeholder: String

    func makeNSView(context: Context) -> NSTextField {
        let f = FocusingField()
        f.isBordered = false
        f.drawsBackground = false
        f.focusRingType = .none
        f.font = .systemFont(ofSize: 16)
        f.placeholderString = placeholder
        f.delegate = context.coordinator
        f.cell?.usesSingleLineMode = true
        return f
    }

    func updateNSView(_ f: NSTextField, context: Context) {
        if f.stringValue != text { f.stringValue = text }
        f.placeholderString = placeholder
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: SearchField
        init(_ p: SearchField) { parent = p }
        func controlTextDidChange(_ n: Notification) {
            if let f = n.object as? NSTextField { parent.text = f.stringValue }
        }
    }

    final class FocusingField: NSTextField {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            DispatchQueue.main.async { [weak self] in if let f = self { f.window?.makeFirstResponder(f) } }
        }
    }
}
