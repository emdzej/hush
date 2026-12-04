import SwiftUI

/// Brand accent only. Backgrounds, cards and text use the system styles, so the app looks like iOS.
enum Brand {
    static let navy = Color(hex: 0x070b1f)
    static let navySoft = Color(hex: 0x0d1330)
    static let indigo = Color(hex: 0x4a52b0)
    static let deepIndigo = Color(hex: 0x2b2f6b)
    static let cream = Color(hex: 0xf1ece3)
    static let amber = Color(hex: 0xf6a935)

    /// Links, buttons and highlights: indigo on light, amber on dark.
    static let accent = Color.dynamic(light: 0x3a3fa0, dark: 0xf6a935)
    static let background = Color(.systemGroupedBackground)
    static let card = Color(.secondarySystemGroupedBackground)
    static let secondaryText = Color.secondary
}

extension Color {
    init(hex: UInt32) {
        self.init(red: Double((hex >> 16) & 0xff) / 255, green: Double((hex >> 8) & 0xff) / 255, blue: Double(hex & 0xff) / 255)
    }

    static func dynamic(light: UInt32, dark: UInt32) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .dark ? UIColor(Color(hex: dark)) : UIColor(Color(hex: light)) })
    }
}

struct Card<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        content
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Brand.card, in: RoundedRectangle(cornerRadius: 14))
    }
}

struct Badge: View {
    let text: String
    var tint: Color = Brand.accent
    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(tint.opacity(0.15), in: Capsule())
            .foregroundStyle(tint)
    }
}
