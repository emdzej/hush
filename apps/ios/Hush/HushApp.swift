import SwiftUI

@main
struct HushApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .tint(Brand.accent)
                .onAppear { model.start() }
                .onChange(of: phase) { _, new in
                    // Hold no database lock while suspended (iOS kills apps that do in shared containers).
                    if new == .background { model.stop() } else if new == .active { model.start() }
                }
        }
    }
}
