import Foundation
import Network

/// Finds and announces Hush devices with Apple's Bonjour APIs.
///
/// On a real iPhone the engine's own mDNS (raw multicast sockets on port 5353) needs the
/// `com.apple.developer.networking.multicast` entitlement, so the engine runs with it off and this
/// class does the work through mDNSResponder instead, which needs only Local Network permission and
/// the `NSBonjourServices` entry. Results are handed to the engine (`Hush.noteDiscovered`), which
/// treats them exactly like its own mDNS results.
///
/// * Browse: `NWBrowser` (`.bonjourWithTXTRecord`) for instances and their TXT, `NetService` to
///   resolve each instance to its IPv4 and IPv6 addresses.
/// * Advertise: `NetService.publish` with the engine's QUIC port and TXT. (`NWListener` cannot
///   advertise a port it does not own.) The TXT is updated in place when it changes, e.g. after joining.
///
/// Main thread only: NetService runs on the main run loop and the browser delivers on the main queue.
final class BonjourDiscovery: NSObject, NetServiceDelegate {
    struct Found {
        var txt: HushTXT
        var addrs: [String]
    }

    private let onFound: (Found) -> Void
    private let onLost: (String) -> Void
    /// Our own device key, so our advertisement is not reported back.
    private var ownKey: String?

    private var browser: NWBrowser?
    /// Instance name -> what the browser last told us.
    private var txtByInstance: [String: HushTXT] = [:]
    private var resolving: [String: NetService] = [:]

    private var published: NetService?
    private var publishedAd: Advertisement?

    init(onFound: @escaping (Found) -> Void, onLost: @escaping (String) -> Void) {
        self.onFound = onFound
        self.onLost = onLost
    }

    // MARK: browsing

    func start() {
        guard browser == nil else { return }
        let params = NWParameters()
        params.includePeerToPeer = false
        let b = NWBrowser(for: .bonjourWithTXTRecord(type: HushTXT.serviceType, domain: "local."), using: params)
        b.browseResultsChangedHandler = { [weak self] _, changes in
            for change in changes { self?.handle(change) }
        }
        b.stateUpdateHandler = { [weak self] state in
            // Waiting usually means Local Network permission is off; failed needs a fresh browser.
            if case .failed = state {
                self?.browser?.cancel()
                self?.browser = nil
                DispatchQueue.main.asyncAfter(deadline: .now() + 5) { self?.start() }
            }
        }
        browser = b
        b.start(queue: .main)
    }

    func stop() {
        browser?.cancel()
        browser = nil
        for s in resolving.values { s.stop(); s.delegate = nil }
        resolving.removeAll()
        txtByInstance.removeAll()
        published?.stop()
        published?.delegate = nil
        published = nil
        publishedAd = nil
    }

    private func handle(_ change: NWBrowser.Result.Change) {
        switch change {
        case let .added(r), let .changed(_, r, _):
            seen(r)
        case let .removed(r):
            guard case let .service(name, _, _, _) = r.endpoint else { return }
            resolving.removeValue(forKey: name)?.stop()
            if let txt = txtByInstance.removeValue(forKey: name) { onLost(txt.key) }
        case .identical:
            break
        @unknown default:
            break
        }
    }

    private func seen(_ r: NWBrowser.Result) {
        guard case let .service(name, type, domain, _) = r.endpoint else { return }
        if case let .bonjour(record) = r.metadata, let txt = HushTXT(record.dictionary) {
            txtByInstance[name] = txt
        }
        if let txt = txtByInstance[name], txt.key == ownKey { return }
        resolve(name: name, type: type, domain: domain)
    }

    private func resolve(name: String, type: String, domain: String) {
        resolving.removeValue(forKey: name)?.stop()
        let s = NetService(domain: domain, type: type, name: name)
        s.delegate = self
        resolving[name] = s
        s.resolve(withTimeout: 10)
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        // Called again as more addresses arrive; report the full list each time.
        let txt = txtByInstance[sender.name] ?? sender.txtRecordData().flatMap { HushTXT(NetService.dictionary(fromTXTRecord: $0)) }
        guard let txt, txt.key != ownKey, sender.port > 0 else { return }
        txtByInstance[sender.name] = txt
        let addrs = SockAddr.formatAll(sender.addresses ?? [], port: UInt16(sender.port))
        if !addrs.isEmpty { onFound(Found(txt: txt, addrs: addrs)) }
    }

    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        if resolving[sender.name] === sender { resolving.removeValue(forKey: sender.name) }
    }

    func netServiceDidStop(_ sender: NetService) {
        if resolving[sender.name] === sender { resolving.removeValue(forKey: sender.name) }
    }

    // MARK: advertising

    /// Publish (or update) this device's record. Cheap to call often: does nothing when unchanged.
    func advertise(_ ad: Advertisement) {
        ownKey = ad.key
        guard ad != publishedAd else { return }
        let txt = NetService.data(fromTXTRecord: HushTXT(key: ad.key, net: ad.net, name: ad.name, identityName: ad.identityName).encoded())
        if let s = published, let old = publishedAd, old.instance == ad.instance, old.port == ad.port {
            // Only the TXT changed (joined a network, renamed): update the live record.
            if s.setTXTRecord(txt) { publishedAd = ad; return }
        }
        published?.stop()
        published?.delegate = nil
        let s = NetService(domain: "local.", type: HushTXT.serviceType + ".", name: ad.instance, port: Int32(ad.port))
        s.includesPeerToPeer = false
        s.delegate = self
        _ = s.setTXTRecord(txt)
        s.publish()
        published = s
        publishedAd = ad
    }

    func netServiceDidPublish(_ sender: NetService) {
        guard sender === published, let ad = publishedAd else { return }
        // Re-apply the TXT now the record is registered.
        let txt = HushTXT(key: ad.key, net: ad.net, name: ad.name, identityName: ad.identityName)
        _ = sender.setTXTRecord(NetService.data(fromTXTRecord: txt.encoded()))
    }

    func netService(_ sender: NetService, didNotPublish errorDict: [String: NSNumber]) {
        guard sender === published else { return }
        published = nil
        publishedAd = nil // the next advertise() call tries again
    }
}
