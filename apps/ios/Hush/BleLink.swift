import CoreBluetooth
import Foundation

/// Hush over Bluetooth LE, the phone's side: a peripheral your Mac or PC connects to when you share no network.
/// The engine does everything above the radio (QUIC, the same device-key handshake as on Wi-Fi); this only moves
/// frames. Layout (`bleLayout()`): a presence characteristic the central reads to tell whether this phone is one
/// of its devices, RX for frames from the central, TX notifications for frames to it.
///
/// Runs while the app is open, like the rest of the engine.
final class BleLink: NSObject, CBPeripheralManagerDelegate, LinkSink, @unchecked Sendable {
    private let hush: Hush
    private let layout = bleLayout()
    private let q = DispatchQueue(label: "app.hush.ble")
    private var pm: CBPeripheralManager?
    private var tx: CBMutableCharacteristic?
    private var linkOf: [UUID: UInt32] = [:]
    private var centralOf: [UInt32: CBCentral] = [:]
    /// Notifications that did not fit the radio's queue yet, in order.
    private var pending: [(link: UInt32, data: Data)] = []
    private var nextLink: UInt32 = 0x8000_0000

    init(hush: Hush) {
        self.hush = hush
        super.init()
    }

    /// Attach to the engine and start advertising (iOS asks for Bluetooth permission the first time).
    func start() {
        q.async {
            guard self.pm == nil else { return }
            try? self.hush.setLinkSink(sink: self)
            self.pm = CBPeripheralManager(delegate: self, queue: self.q, options: [CBPeripheralManagerOptionShowPowerAlertKey: false])
        }
    }

    func stop() {
        q.sync {
            pm?.stopAdvertising()
            pm?.removeAllServices()
            for link in centralOf.keys { hush.linkDown(link: link) }
            linkOf.removeAll(); centralOf.removeAll(); pending.removeAll()
            pm = nil
        }
    }

    // MARK: LinkSink (engine thread)

    func send(link: UInt32, frame: Data) {
        q.async {
            // Bounded: if the radio stalls, frames are dropped rather than queued without end; QUIC resends.
            if self.pending.count < 4096 { self.pending.append((link, frame)) }
            self.flush()
        }
    }

    private func flush() {
        guard let pm, let tx else { return }
        while let first = pending.first {
            guard let c = centralOf[first.link] else { pending.removeFirst(); continue }
            if !pm.updateValue(first.data, for: tx, onSubscribedCentrals: [c]) { return } // queue full: wait for ready
            pending.removeFirst()
        }
    }

    // MARK: CBPeripheralManagerDelegate

    func peripheralManagerDidUpdateState(_ p: CBPeripheralManager) {
        guard p.state == .poweredOn, tx == nil else { return }
        let svc = CBMutableService(type: CBUUID(string: layout.service), primary: true)
        let presence = CBMutableCharacteristic(type: CBUUID(string: layout.presence), properties: [.read], value: nil, permissions: [.readable])
        let rx = CBMutableCharacteristic(type: CBUUID(string: layout.rx), properties: [.writeWithoutResponse, .write], value: nil, permissions: [.writeable])
        let tx = CBMutableCharacteristic(type: CBUUID(string: layout.tx), properties: [.notify], value: nil, permissions: [.readable])
        svc.characteristics = [presence, rx, tx]
        self.tx = tx
        p.add(svc)
    }

    func peripheralManager(_ p: CBPeripheralManager, didAdd service: CBService, error: Error?) {
        guard error == nil else { return }
        p.startAdvertising([CBAdvertisementDataServiceUUIDsKey: [CBUUID(string: layout.service)]])
    }

    func peripheralManager(_ p: CBPeripheralManager, didReceiveRead request: CBATTRequest) {
        guard request.characteristic.uuid == CBUUID(string: layout.presence), let token = hush.presenceToken() else {
            p.respond(to: request, withResult: .readNotPermitted)
            return
        }
        var value = token
        let max = UInt16(min(request.central.maximumUpdateValueLength, Int(layout.maxFrame)))
        value.append(contentsOf: [UInt8(max >> 8), UInt8(max & 0xff)])
        guard request.offset <= value.count else { p.respond(to: request, withResult: .invalidOffset); return }
        request.value = value.subdata(in: request.offset..<value.count)
        p.respond(to: request, withResult: .success)
    }

    func peripheralManager(_ p: CBPeripheralManager, central: CBCentral, didSubscribeTo characteristic: CBCharacteristic) {
        guard characteristic.uuid == CBUUID(string: layout.tx), linkOf[central.identifier] == nil else { return }
        let link = nextLink
        nextLink &+= 1
        linkOf[central.identifier] = link
        centralOf[link] = central
        p.setDesiredConnectionLatency(.low, for: central)
        hush.linkUp(link: link, maxFrame: UInt32(min(central.maximumUpdateValueLength, Int(layout.maxFrame))), dial: false)
    }

    func peripheralManager(_ p: CBPeripheralManager, central: CBCentral, didUnsubscribeFrom characteristic: CBCharacteristic) {
        guard let link = linkOf.removeValue(forKey: central.identifier) else { return }
        centralOf.removeValue(forKey: link)
        pending.removeAll { $0.link == link }
        hush.linkDown(link: link)
    }

    func peripheralManager(_ p: CBPeripheralManager, didReceiveWrite requests: [CBATTRequest]) {
        for r in requests where r.characteristic.uuid == CBUUID(string: layout.rx) {
            if let link = linkOf[r.central.identifier], let v = r.value { hush.linkFrame(link: link, frame: v) }
        }
        // Writes with response need one answer for the batch; writes without response need none.
        if let first = requests.first { p.respond(to: first, withResult: .success) }
    }

    func peripheralManagerIsReady(toUpdateSubscribers p: CBPeripheralManager) {
        flush()
    }
}
