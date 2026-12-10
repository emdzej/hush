import SwiftUI
import HushKit

struct RootView: View {
    @ObservedObject var model: AppModel
    var startDaemon: () -> Void

    var body: some View {
        Group {
            if !model.loaded {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if !model.reachable {
                DaemonDownView(startDaemon: startDaemon)
            } else if !model.initialized || model.recoveryPhrase != nil {
                OnboardingView(model: model)
            } else {
                MainView(model: model)
            }
        }
        .frame(minWidth: 860, minHeight: 560)
        .tint(Brand.accent)
    }
}

struct DaemonDownView: View {
    var startDaemon: () -> Void
    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "bolt.horizontal.circle").font(.system(size: 44)).foregroundStyle(.secondary)
            Text("Hush is not running").font(.title2.weight(.semibold))
            Text("The background service (hushd) does the syncing. Start it to continue.").foregroundStyle(.secondary)
            Button("Start Hush") { startDaemon() }.buttonStyle(.borderedProminent).controlSize(.large).testID("start-daemon")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct MainView: View {
    @ObservedObject var model: AppModel

    private var selection: Binding<AppModel.Section?> {
        Binding(get: { model.section }, set: { if let s = $0 { model.section = s } })
    }

    var body: some View {
        NavigationSplitView {
            List(AppModel.Section.allCases, selection: selection) { s in
                Label(s.title, systemImage: s.symbol)
                    .badge(s == .devices ? model.pending.count : 0)
                    .tag(s)
                    .accessibilityLabel(s == .devices && !model.pending.isEmpty ? String(localized: "Devices, \(model.pending.count) waiting for approval") : s.title)
                    .testID("nav-\(s.rawValue)")
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 160, ideal: 180, max: 240)
            .safeAreaInset(edge: .bottom) {
                if let s = model.status {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(s.deviceName).font(.caption.weight(.semibold))
                        Text(s.connected == 0 ? String(localized: "No other device connected") : String(localized: "\(s.connected) connected")).font(.caption2).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(12)
                }
            }
        } detail: {
            VStack(spacing: 0) {
                if model.status?.removalConflict == true {
                    Label("Two of your devices removed each other, so both are out of the network. Settle it with your recovery words: in Devices, remove the one you no longer trust.", systemImage: "exclamationmark.triangle.fill")
                        .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.orange.opacity(0.12)).foregroundStyle(.orange)
                        .testID("conflict-banner")
                }
                if model.status?.revoked == true {
                    Label("This device was removed from the network, and erased its passwords and clips.", systemImage: "exclamationmark.triangle.fill")
                        .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.red.opacity(0.12)).foregroundStyle(.red)
                        .testID("revoked-banner")
                }
                if let b = model.banner { BannerView(banner: b).padding(.horizontal, 16).padding(.top, 10) }
                switch model.section {
                case .clips: ClipsView(model: model)
                case .passwords: PasswordsView(model: model)
                case .devices: DevicesView(model: model)
                case .settings: SettingsView(model: model)
                }
            }
            // Lists and forms let the window show through, so the faint mesh sits behind every section.
            .scrollContentBackground(.hidden)
            .background {
                ZStack { Color(nsColor: .windowBackgroundColor); MeshWatermark(tint: .accentColor) }.ignoresSafeArea()
            }
            .navigationTitle(model.section.title)
            .toolbar {
                // A heading, not a control: on macOS 26 the toolbar would put it in a glass pill too small for it.
                if #available(macOS 26.0, *) {
                    ToolbarItem(placement: .navigation) { title }.sharedBackgroundVisibility(.hidden)
                } else {
                    ToolbarItem(placement: .navigation) { title }
                }
            }
        }
    }

    private var title: some View {
        Text(model.section.title).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
    }
}
