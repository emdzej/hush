import UIKit

/// A keyboard that offers your recent clips from every device as tappable chips.
///
/// Deliberately minimal and read-only: no networking (keyboards have a ~48 MB limit and must stay light),
/// no Full Access needed. It shows clips whose content is already on this iPhone; the Hush app fetches
/// content when you tap a clip there.
final class KeyboardViewController: UIInputViewController {
    private var reader: HushReader?
    private let chips = UIStackView()
    private let scroll = UIScrollView()
    private let hint = UILabel()
    private var heightConstraint: NSLayoutConstraint?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor { $0.userInterfaceStyle == .dark ? UIColor(red: 0.03, green: 0.05, blue: 0.13, alpha: 1) : UIColor(red: 0.98, green: 0.97, blue: 0.95, alpha: 1) }

        chips.axis = .horizontal
        chips.spacing = 8
        chips.alignment = .fill
        chips.translatesAutoresizingMaskIntoConstraints = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.showsHorizontalScrollIndicator = false
        scroll.addSubview(chips)

        hint.font = .preferredFont(forTextStyle: .footnote)
        hint.textColor = .secondaryLabel
        hint.textAlignment = .center
        hint.numberOfLines = 0
        hint.translatesAutoresizingMaskIntoConstraints = false

        let globe = key(systemImage: "globe") { [weak self] in self?.advanceToNextInputMode() }
        globe.addTarget(self, action: #selector(handleInputModeList(from:with:)), for: .allTouchEvents)
        let space = key(title: String(localized: "space")) { [weak self] in self?.textDocumentProxy.insertText(" ") }
        let del = key(systemImage: "delete.left") { [weak self] in self?.textDocumentProxy.deleteBackward() }
        let ret = key(systemImage: "return") { [weak self] in self?.textDocumentProxy.insertText("\n") }
        let bottom = UIStackView(arrangedSubviews: [globe, space, del, ret])
        bottom.axis = .horizontal
        bottom.spacing = 8
        bottom.distribution = .fill
        bottom.translatesAutoresizingMaskIntoConstraints = false
        space.setContentHuggingPriority(.defaultLow, for: .horizontal)
        for b in [globe, del, ret] { b.widthAnchor.constraint(equalToConstant: 52).isActive = true }

        view.addSubview(scroll)
        view.addSubview(hint)
        view.addSubview(bottom)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor, constant: 8),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 8),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -8),
            scroll.heightAnchor.constraint(equalToConstant: 96),
            chips.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            chips.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            chips.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            chips.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            chips.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
            hint.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            hint.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            hint.centerYAnchor.constraint(equalTo: scroll.centerYAnchor),
            bottom.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 8),
            bottom.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -8),
            bottom.topAnchor.constraint(equalTo: scroll.bottomAnchor, constant: 10),
            bottom.heightAnchor.constraint(equalToConstant: 44),
            bottom.bottomAnchor.constraint(lessThanOrEqualTo: view.bottomAnchor, constant: -8),
        ])
        let h = view.heightAnchor.constraint(equalToConstant: 170)
        h.priority = .defaultHigh
        h.isActive = true
        heightConstraint = h
        globe.isHidden = !needsInputModeSwitchKey
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        reload()
    }

    private func reload() {
        chips.arrangedSubviews.forEach { $0.removeFromSuperview() }
        do {
            if reader == nil {
                // Its own Keychain group holds the database key alone (L33).
                reader = try HushReader.open(dataDir: HushShared.dataDir.path, keychainGroup: HushShared.clipsGroup, useFileKeystore: false)
            }
            try reader?.refresh()
            let clips = try reader?.clipList(limit: 12) ?? []
            hint.isHidden = !clips.isEmpty
            if clips.isEmpty { hint.text = String(localized: "No clips in the last 24 hours.") }
            for c in clips { chips.addArrangedSubview(chip(for: c)) }
        } catch {
            reader = nil
            hint.isHidden = false
            hint.text = String(localized: "Open Hush once to set it up.")
        }
    }

    private func chip(for c: ClipInfo) -> UIView {
        let text = c.mime.hasPrefix("text/") ? (try? reader?.clipText(id: c.id)) ?? nil : nil
        var cfg = UIButton.Configuration.filled()
        cfg.cornerStyle = .large
        cfg.baseBackgroundColor = .secondarySystemBackground
        cfg.baseForegroundColor = .label
        cfg.titleLineBreakMode = .byTruncatingTail
        cfg.titleAlignment = .leading
        let title: String
        if c.secret { title = String(localized: "Secret") } // labelled, never shown (L28)
        else if let text { title = String(text.prefix(60)).replacingOccurrences(of: "\n", with: " ") }
        else if c.mime.hasPrefix("text/") { title = c.snippet ?? String(localized: "Open Hush to fetch") }
        else { title = c.name ?? c.mime }
        cfg.title = title
        cfg.subtitle = c.originName
        let b = UIButton(configuration: cfg)
        b.titleLabel?.numberOfLines = 3
        b.widthAnchor.constraint(equalToConstant: 150).isActive = true
        b.isEnabled = text != nil
        b.addAction(UIAction { [weak self] _ in if let text { self?.textDocumentProxy.insertText(text) } }, for: .touchUpInside)
        return b
    }

    private func key(title: String? = nil, systemImage: String? = nil, action: @escaping () -> Void) -> UIButton {
        var cfg = UIButton.Configuration.filled()
        cfg.baseBackgroundColor = .tertiarySystemBackground
        cfg.baseForegroundColor = .label
        cfg.cornerStyle = .medium
        cfg.title = title
        if let systemImage { cfg.image = UIImage(systemName: systemImage) }
        let b = UIButton(configuration: cfg)
        b.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return b
    }
}
