import SwiftUI

/// Palette from the icon and site: navy, indigo, cream and one amber accent. Light and dark.
enum Brand {
    static let navy = Color(hex: 0x070b1f)
    static let navySoft = Color(hex: 0x0d1330)
    static let indigo = Color(hex: 0x4a52b0)
    static let deepIndigo = Color(hex: 0x2b2f6b)
    static let cream = Color(hex: 0xf1ece3)
    static let amber = Color(hex: 0xf6a935)

    /// Links, buttons and highlights: indigo on light, amber on dark.
    static let accent = Color.dynamic(light: 0x3a3fa0, dark: 0xf6a935)
    static let background = Color.dynamic(light: 0xfaf7f2, dark: 0x070b1f)
    static let card = Color.dynamic(light: 0xffffff, dark: 0x0d1330)
    static let secondaryText = Color.dynamic(light: 0x4a4f8a, dark: 0xb8bde6)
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
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(Brand.deepIndigo.opacity(0.25)))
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
