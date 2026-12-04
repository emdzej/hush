import AppKit
import AuthenticationServices
import HushKit
import LocalAuthentication
import SwiftUI

/// Hush as a macOS password provider (Safari and other apps' password fields). It asks the running hushd over the
/// App Group socket; every fill asks for Touch ID or the login password first. Never fills silently.
final class CredentialProviderViewController: ASCredentialProviderViewController {
    private var client: HushClient? { HushPaths.groupSocketPath().map { HushClient(socketPath: $0) } }

    override func loadView() { view = NSView(frame: NSRect(x: 0, y: 0, width: 420, height: 380)) }

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        let services = serviceIdentifiers.map(\.identifier)
        guard let client else { return show(Message(text: String(localized: "Open Hush once to set it up."), cancel: cancel)) }
        Task { @MainActor in
            do {
                let all = try await client.vaultList()
                let matching = all.filter { e in services.contains { Self.matches(entryURL: e.url, service: $0) } }
                show(CredentialList(entries: matching.isEmpty ? all : matching, site: matching.isEmpty ? "" : (services.first.map(ContextFilter.host) ?? ""),
                                    pick: { [weak self] id in self?.authenticate { ok in if ok { self?.choose(id) } } },
                                    cancel: { [weak self] in self?.cancel() }))
            } catch {
                show(Message(text: String(localized: "Hush is not running. Open Hush, then try again."), cancel: { [weak self] in self?.cancel() }))
            }
        }
    }

    override func provideCredentialWithoutUserInteraction(for credentialIdentity: ASPasswordCredentialIdentity) {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userInteractionRequired.rawValue))
    }

    override func prepareInterfaceToProvideCredential(for credentialIdentity: ASPasswordCredentialIdentity) {
        show(Message(text: String(localized: "Unlocking…"), cancel: { [weak self] in self?.cancel() }))
        authenticate { [weak self] ok in
            guard let self else { return }
            guard ok, let id = credentialIdentity.recordIdentifier else { return self.cancel() }
            self.choose(id)
        }
    }

    // MARK: helpers

    static func matches(entryURL: String, service: String) -> Bool {
        let a = ContextFilter.host(entryURL).replacingOccurrences(of: "www.", with: ""),
            b = ContextFilter.host(service).replacingOccurrences(of: "www.", with: "")
        guard !a.isEmpty, !b.isEmpty else { return false }
        return a == b || a.hasSuffix("." + b) || b.hasSuffix("." + a)
    }

    private func choose(_ id: String) {
        guard let client else { return cancel() }
        Task { @MainActor in
            do {
                let e = try await client.vaultGet(query: id)
                extensionContext.completeRequest(withSelectedCredential: ASPasswordCredential(user: e.username, password: e.password))
            } catch {
                extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.credentialIdentityNotFound.rawValue))
            }
        }
    }

    private func cancel() {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userCanceled.rawValue))
    }

    private func authenticate(_ done: @escaping (Bool) -> Void) {
        let ctx = LAContext()
        var err: NSError?
        guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else { return done(false) }
        ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "fill a password from Hush") { ok, _ in
            DispatchQueue.main.async { done(ok) }
        }
    }

    private func show<V: View>(_ v: V) {
        view.subviews.forEach { $0.removeFromSuperview() }
        let host = NSHostingView(rootView: v)
        host.frame = view.bounds
        host.autoresizingMask = [.width, .height]
        view.addSubview(host)
    }
}

private struct Message: View {
    let text: String
    let cancel: () -> Void
    var body: some View {
        VStack(spacing: 14) {
            MeshMark(ink: .secondary.opacity(0.5), lit: .accentColor).frame(height: 40)
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center)
            Button("Cancel", action: cancel).keyboardShortcut(.cancelAction)
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct CredentialList: View {
    let entries: [EntrySummary]
    let site: String
    let pick: (String) -> Void
    let cancel: () -> Void
    @State private var query = ""

    private var shown: [EntrySummary] { Display.filter(entries, query: query) }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                MeshMark(ink: .secondary.opacity(0.6), lit: .accentColor).frame(height: 18)
                Text(site.isEmpty ? String(localized: "Hush passwords") : String(localized: "Logins for \(site)")).font(.headline)
                Spacer()
            }
            TextField("Search", text: $query).textFieldStyle(.roundedBorder)
            List(shown) { e in
                Button { pick(e.id) } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(e.title.isEmpty ? ContextFilter.host(e.url) : e.title)
                        Text(e.username).font(.caption).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .overlay { if shown.isEmpty { Text("No passwords").foregroundStyle(.secondary) } }
            HStack { Spacer(); Button("Cancel", action: cancel).keyboardShortcut(.cancelAction) }
        }
        .padding(16)
    }
}
