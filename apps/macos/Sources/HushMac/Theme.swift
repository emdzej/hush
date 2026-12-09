import SwiftUI
import AppKit
import HushKit

/// The app uses the standard macOS look: system backgrounds, materials, controls and text styles, in light and dark.
/// The brand is only the accent colour (indigo on light, amber on dark) and the app icon.
enum Brand {
    static let accent = Color(nsColor: .dynamic(light: 0x3a3fa0, dark: 0xf6a935))
}

extension NSColor {
    convenience init(hex: UInt32) {
        self.init(srgbRed: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255, blue: CGFloat(hex & 0xff) / 255, alpha: 1)
    }

    static func dynamic(light: UInt32, dark: UInt32) -> NSColor {
        NSColor(name: nil) { appearance in
            appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? NSColor(hex: dark) : NSColor(hex: light)
        }
    }
}

/// A grouped block on a plain page: the system's own group box.
struct Card<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        GroupBox {
            content
                .padding(6)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct Badge: View {
    let text: String
    var tint: Color?
    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background((tint.map { AnyShapeStyle($0.opacity(0.15)) } ?? AnyShapeStyle(.tint.opacity(0.15))), in: Capsule())
            .foregroundStyle(tint.map { AnyShapeStyle($0) } ?? AnyShapeStyle(.tint))
    }
}

extension View {
    /// Stable handle for UI automation and accessibility tooling.
    func testID(_ id: String) -> some View { accessibilityIdentifier(id) }
}

/// A two-column form: labels right-aligned on the left, controls on the right, every row the same distance apart.
/// Used instead of `Form` with `.columns`, whose row spacing changes with what a row holds (a field with buttons
/// next to it sits closer to its neighbours than a plain field).
struct FormGrid<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 12) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .textFieldStyle(.roundedBorder)
            .controlSize(.large)
    }
}

/// One row of a `FormGrid`. The label is the row's text; the controls carry it as their accessibility label.
struct FormRow<Content: View>: View {
    let label: LocalizedStringKey
    /// For a tall control (notes): the label lines up with its first line instead of its text baseline.
    var top = false
    @ViewBuilder var content: Content
    var body: some View {
        GridRow(alignment: top ? .top : .firstTextBaseline) {
            Text(label).gridColumnAlignment(.trailing).foregroundStyle(.primary).padding(.top, top ? 8 : 0)
            HStack(spacing: 8) { content }.frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// A multi-line text box that matches the rounded fields of a `FormGrid` (a rounded-border TextField does not grow).
struct NotesEditor: View {
    @Binding var text: String
    var label: LocalizedStringKey = "Notes"
    var body: some View {
        TextEditor(text: $text)
            .font(.body)
            .scrollContentBackground(.hidden)
            .padding(.horizontal, 5).padding(.vertical, 7)
            .frame(height: 76)
            .background(Color(nsColor: .dynamic(light: 0xffffff, dark: 0x464646)), in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.primary.opacity(0.15)))
            .accessibilityLabel(Text(label))
    }
}

/// The extra fields of an entry inside a `FormGrid`: each row is its label (editable, in the label column), its
/// value, whether it is secret, and a remove button; "Add field" adds a row.
struct FieldRows: View {
    @Binding var fields: [EntryField]
    @State private var revealed: Set<UUID> = []

    var body: some View {
        ForEach($fields) { $f in
            GridRow(alignment: .firstTextBaseline) {
                // Borderless, so it reads like the other labels; click it to rename the field.
                TextField(text: $f.label, prompt: Text("Label")) { Text("Field label") }
                    .textFieldStyle(.plain).multilineTextAlignment(.trailing).frame(minWidth: 90, idealWidth: 140, maxWidth: 160)
                    .gridColumnAlignment(.trailing).help("The field's label; click to change it").testID("form-field-label")
                HStack(spacing: 8) {
                    if f.secret && !revealed.contains(f.id) {
                        SecureField(text: $f.value, prompt: Text("")) { Text(f.label.isEmpty ? "Value" : f.label) }.testID("form-field-value")
                    } else {
                        TextField(text: $f.value, prompt: Text("")) { Text(f.label.isEmpty ? "Value" : f.label) }.testID("form-field-value")
                    }
                    // Always laid out, so every value box ends at the same place; only usable on a secret field.
                    Button { revealed.formSymmetricDifference([f.id]) } label: {
                        Image(systemName: revealed.contains(f.id) ? "eye.slash" : "eye").frame(width: 18)
                    }
                    .buttonStyle(.borderless).opacity(f.secret ? 1 : 0).disabled(!f.secret).accessibilityHidden(!f.secret)
                    .accessibilityLabel(revealed.contains(f.id) ? String(localized: "Hide value") : String(localized: "Show value"))
                    Toggle(isOn: $f.secret) { Image(systemName: f.secret ? "lock.fill" : "lock.open").frame(width: 18) }
                        .toggleStyle(.button).buttonStyle(.borderless)
                        .help(f.secret ? "Secret: masked and copied like a password. Click to show it openly." : "Not secret: shown openly. Click to mask it like a password.")
                        .accessibilityLabel("Secret").testID("form-field-secret")
                    Button { fields.removeAll { $0.id == f.id } } label: { Image(systemName: "minus.circle").frame(width: 18) }
                        .buttonStyle(.borderless).accessibilityLabel("Remove field").testID("form-field-remove")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        GridRow {
            Text(verbatim: "")
            Button { fields.append(EntryField(secret: true)) } label: { Label("Add field", systemImage: "plus") }
                .testID("form-field-add")
        }
    }
}
