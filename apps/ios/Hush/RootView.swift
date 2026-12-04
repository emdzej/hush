import SwiftUI

struct RootView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Group {
            if let s = model.status {
                if s.initialized { MainTabs() } else { OnboardingView() }
            } else {
                ProgressView("Starting…").frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.background)
            }
        }
        .alert("Hush", isPresented: Binding(get: { model.failure != nil }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: { Text(model.failure ?? "") }
        .overlay(alignment: .bottom) { Toast() }
    }
}

struct Toast: View {
    @EnvironmentObject var model: AppModel
    var body: some View {
        if let m = model.message {
            Text(m)
                .font(.footnote.weight(.medium))
                .padding(.horizontal, 14).padding(.vertical, 10)
                .background(.thinMaterial, in: Capsule())
                .padding(.bottom, 70)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .task(id: m) {
                    try? await Task.sleep(for: .seconds(2.5))
                    withAnimation { if model.message == m { model.message = nil } }
                }
        }
    }
}

struct MainTabs: View {
    @EnvironmentObject var model: AppModel
    #if DEBUG
    @State private var tab = UserDefaults.standard.integer(forKey: "demoTab")   // debug builds: -demoTab 0..3
    #else
    @State private var tab = 0
    #endif
    var body: some View {
        TabView(selection: $tab) {
            ClipsView().meshBackground().tabItem { Label("Clips", systemImage: "doc.on.clipboard") }.tag(0)
            PasswordsView().meshBackground().tabItem { Label("Passwords", systemImage: "key") }.tag(1)
            DevicesView().meshBackground().tabItem { Label("Devices", systemImage: "laptopcomputer.and.iphone") }
                .badge(model.pending.count).tag(2)
            SettingsView().meshBackground().tabItem { Label("Settings", systemImage: "gearshape") }.tag(3)
        }
    }
}
