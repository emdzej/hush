import Carbon.HIToolbox
import Foundation

/// Global hotkeys through Carbon's RegisterEventHotKey: no Accessibility or Input Monitoring permission needed.
enum HotkeyConstants {
    static let keyV: UInt32 = 9    // kVK_ANSI_V
    static let keyP: UInt32 = 35   // kVK_ANSI_P
    static let pasteNewest = (key: keyV, mods: UInt32(cmdKey | optionKey))                 // ⌥⌘V
    static let clipsPicker = (key: keyV, mods: UInt32(cmdKey | optionKey | shiftKey))      // ⌥⇧⌘V
    static let passwordsPicker = (key: keyP, mods: UInt32(cmdKey | optionKey))             // ⌥⌘P
}

final class Hotkeys {
    static let shared = Hotkeys()
    private var handlers: [UInt32: () -> Void] = [:]
    private var refs: [EventHotKeyRef?] = []
    private var installed = false
    private var nextId: UInt32 = 1

    /// Returns false if the system refused (typically another app owns the combination).
    @discardableResult
    func register(key: UInt32, mods: UInt32, handler: @escaping () -> Void) -> Bool {
        install()
        let id = nextId; nextId += 1
        var ref: EventHotKeyRef?
        let hk = EventHotKeyID(signature: OSType(0x48555348), id: id) // 'HUSH'
        let status = RegisterEventHotKey(key, mods, hk, GetApplicationEventTarget(), 0, &ref)
        guard status == noErr else { return false }
        refs.append(ref)
        handlers[id] = handler
        return true
    }

    private func install() {
        guard !installed else { return }
        installed = true
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ -> OSStatus in
            var hk = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
                              MemoryLayout<EventHotKeyID>.size, nil, &hk)
            let id = hk.id
            DispatchQueue.main.async { Hotkeys.shared.handlers[id]?() }
            return noErr
        }, 1, &spec, nil, nil)
    }

    /// Test hook: run the handler as if the combination had been pressed.
    func fire(_ id: UInt32) { handlers[id]?() }
    var registeredCount: Int { handlers.count }
}
