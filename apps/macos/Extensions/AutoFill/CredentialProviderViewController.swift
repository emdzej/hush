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
        list(for: serviceIdentifiers, codes: false)
    }

    /// A one-time-code field (macOS 15+): the logins that have a code, for the site being filled.
    override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        list(for: serviceIdentifiers, codes: true)
    }

    private func list(for serviceIdentifiers: [ASCredentialServiceIdentifier], codes: Bool) {
        let services = serviceIdentifiers.map(\.identifier)
        guard let client else { return show(Message(text: String(localized: "Open Hush once to set it up."), cancel: cancel)) }
        Task { @MainActor in
            do {
                let all = try await client.vaultList().filter { !$0.wifi && (!codes || $0.hasOtp) }
                // The engine decides what belongs to the site (Public Suffix List rules, M7).
                var keep = Set<String>()
                for s in services {
                    let ok = try await client.sameSite(urls: all.map(\.url), service: s)
                    for (e, m) in zip(all, ok) where m { keep.insert(e.id) }
                }
                let matching = all.filter { keep.contains($0.id) }
                show(CredentialList(matching: matching, all: all, site: services.first.map(ContextFilter.host) ?? "",
                                    codes: codes,
                                    pick: { [weak self] id in self?.authenticate { ok in if ok { codes ? self?.chooseCode(id) : self?.choose(id) } } },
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

    // Requests of every type (passwords and, on macOS 15+, one-time codes) arrive here on macOS 14+.
    override func provideCredentialWithoutUserInteraction(for credentialRequest: any ASCredentialRequest) {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userInteractionRequired.rawValue))
    }

    override func prepareInterfaceToProvideCredential(for credentialRequest: any ASCredentialRequest) {
        let id = credentialRequest.credentialIdentity.recordIdentifier
        let isCode: Bool
        if #available(macOS 15.0, *) { isCode = credentialRequest.type == .oneTimeCode } else { isCode = false }
        show(Message(text: String(localized: "Unlocking…"), cancel: { [weak self] in self?.cancel() }))
        authenticate { [weak self] ok in
            guard let self else { return }
            guard ok, let id else { return self.cancel() }
            isCode ? self.chooseCode(id) : self.choose(id)
        }
    }

    // MARK: helpers

    private func chooseCode(_ id: String) {
        guard let client else { return cancel() }
        Task { @MainActor in
            let c = try? await client.vaultCode(query: id)
            guard #available(macOS 15.0, *), let c else {
                return extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.credentialIdentityNotFound.rawValue))
            }
            await extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: c.code))
        }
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
    /// The logins saved for this site, and every login (offered only on request, M23).
    let matching: [EntrySummary]
    let all: [EntrySummary]
    let site: String
    var codes = false
    let pick: (String) -> Void
    let cancel: () -> Void
    @State private var query = ""
    @State private var showAll = false

    private var entries: [EntrySummary] { showAll ? all : matching }
    private var shown: [EntrySummary] { Display.filter(entries, query: query) }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                MeshMark(ink: .secondary.opacity(0.6), lit: .accentColor).frame(height: 18)
                Text(showAll ? String(localized: "All logins") :
                     codes ? (site.isEmpty ? String(localized: "Hush one-time codes") : String(localized: "One-time codes for \(site)"))
                           : (site.isEmpty ? String(localized: "Hush passwords") : String(localized: "Logins for \(site)"))).font(.headline)
                Spacer()
            }
            if matching.isEmpty && !showAll {
                // The moment a look-alike site asks is when nothing matches: say so, and list nothing by default.
                VStack(alignment: .leading, spacing: 8) {
                    Text(site.isEmpty ? String(localized: "No login is saved for this site.") : String(localized: "No login is saved for \(site)."))
                    Text("Check the address before filling anything here. A site that only looks like yours is how passwords get stolen.")
                        .font(.callout).foregroundStyle(.secondary)
                    Button("Show All Logins") { showAll = true }
                }
                Spacer()
            } else {
                if showAll && !site.isEmpty {
                    Text("None of these is saved for \(site).").font(.callout).foregroundStyle(.orange)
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
                .overlay { if shown.isEmpty { Text(codes ? "No logins with a one-time code yet." : "No passwords").foregroundStyle(.secondary) } }
            }
            HStack { Spacer(); Button("Cancel", action: cancel).keyboardShortcut(.cancelAction) }
        }
        .padding(16)
    }
}
