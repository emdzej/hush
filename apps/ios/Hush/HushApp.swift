import SwiftUI
import AuthenticationServices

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
                .onContinueUserActivity(ASCredentialExchangeActivityName) { activity in
                    guard let token = activity.userInfo?[ASCredentialImportTokenKey] as? UUID else { return }
                    Task { await model.importFromPasswords(token: token) }
                }
                .onChange(of: phase) { _, new in
                    // Hold no database lock while suspended (iOS kills apps that do in shared containers).
                    if new == .background { model.stop(); model.endGrace() } else if new == .active { model.start() }
                }
        }
    }
}

// The constants are iOS 26+; their values are fixed strings, so the app (iOS 17+) can match on them everywhere.
let ASCredentialExchangeActivityName = "ASCredentialExchangeActivity"
let ASCredentialImportTokenKey = "ASCredentialImportToken"
