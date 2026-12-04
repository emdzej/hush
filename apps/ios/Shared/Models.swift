// Conformances for the generated engine types, shared by the app and both extensions.

extension DeviceInfo: Identifiable { public var id: String { key } }
extension PendingInfo: Identifiable { public var id: String { code } }
extension DiscoveredInfo: Identifiable { public var id: String { key } }
extension ClipInfo: Identifiable {}
extension EntrySummary: Identifiable {}
