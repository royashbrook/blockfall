// ============================================================================
// Blockfall — the Play Together card (#359)
// Big plain words that say how it stands, and the one or two things to do now.
// What they are comes from PlayTogether, which the iPad shares.
// ============================================================================
import AppKit

final class TogetherView: NSView {
    private let together: PlayTogether
    private let textScale: CGFloat
    private let onClose: () -> Void
    private let title = NSTextField(labelWithString: "Play Together")
    let words = NSTextField(wrappingLabelWithString: "")
    private let buttons = NSStackView()
    /// Dark enough for white words on it.
    static let green = NSColor(srgbRed: 0.10, green: 0.42, blue: 0.23, alpha: 1)
    private var acts: [() -> Void] = []
    private var shown = ""

    init(frame: NSRect, together: PlayTogether, textScale: CGFloat, onClose: @escaping () -> Void) {
        self.together = together
        self.textScale = textScale
        self.onClose = onClose
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
        wantsLayer = true
        layer?.backgroundColor = NSColor(calibratedWhite: 0, alpha: 0.82).cgColor
        appearance = NSAppearance(named: .darkAqua)

        title.textColor = NSColor(calibratedRed: 1, green: 0.84, blue: 0.30, alpha: 1)
        words.textColor = .white
        words.alignment = .center
        words.isSelectable = false
        buttons.orientation = .vertical
        buttons.spacing = 10
        let stack = NSStackView(views: [title, words, buttons])
        stack.orientation = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        let card = NSView()
        card.wantsLayer = true
        card.layer?.backgroundColor = NSColor(calibratedWhite: 0.10, alpha: 0.96).cgColor
        card.layer?.cornerRadius = 18
        card.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(stack)
        addSubview(card)
        // Below the window's own size (500), so the card never holds a window open.
        let wanted = card.widthAnchor.constraint(equalToConstant: 620)
        wanted.priority = .init(490)
        NSLayoutConstraint.activate([
            wanted,
            card.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -32),
            card.centerXAnchor.constraint(equalTo: centerXAnchor),
            card.centerYAnchor.constraint(equalTo: centerYAnchor),
            stack.topAnchor.constraint(equalTo: card.topAnchor, constant: 18),
            stack.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -18),
            stack.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 24),
            stack.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -24),
            words.widthAnchor.constraint(equalTo: stack.widthAnchor),
            buttons.widthAnchor.constraint(equalTo: stack.widthAnchor),
        ])
        refresh()
    }
    required init?(coder: NSCoder) { fatalError("not used") }

    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        shown = ""
        refresh()
    }

    func refresh() {
        let choices = together.choices
        let now = together.words + choices.map(\.title).joined()
        guard now != shown else { return }
        shown = now
        // Bigger text when it was asked for, as far as the window has room.
        let scale = min(textScale, max(1, bounds.height / 520))
        title.font = .boldSystemFont(ofSize: (28 * scale).rounded())
        words.font = .systemFont(ofSize: (19 * scale).rounded(), weight: .medium)
        words.stringValue = together.words
        words.preferredMaxLayoutWidth = min(620, bounds.width - 32) - 48
        buttons.arrangedSubviews.forEach { $0.removeFromSuperview() }
        acts = choices.map(\.act) + [onClose]
        for (i, title) in (choices.map(\.title) + ["Back"]).enumerated() {
            let last = i == choices.count
            let b = NSButton(title: title, target: self, action: #selector(pressed(_:)))
            b.tag = i
            b.isBordered = false
            b.wantsLayer = true
            b.layer?.cornerRadius = 12
            b.layer?.backgroundColor = (last ? NSColor(srgbRed: 0.27, green: 0.27, blue: 0.30, alpha: 1)
                : TogetherView.green).cgColor
            b.attributedTitle = NSAttributedString(string: title, attributes: [
                .font: NSFont.boldSystemFont(ofSize: ((last ? 17 : 22) * scale).rounded()), .foregroundColor: NSColor.white])
            b.translatesAutoresizingMaskIntoConstraints = false
            buttons.addArrangedSubview(b)
            b.widthAnchor.constraint(equalTo: buttons.widthAnchor).isActive = true
            b.heightAnchor.constraint(equalToConstant: ((last ? 44 : 60) * scale).rounded()).isActive = true
        }
    }

    @objc private func pressed(_ b: NSButton) { acts[b.tag]() }
    // Clicks beside the card must not reach the game or the menu under it.
    override func mouseDown(with event: NSEvent) {}
}
