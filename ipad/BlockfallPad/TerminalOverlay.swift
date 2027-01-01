import UIKit

/// The terminal on the iPad (#368), opened from the pause screen. It covers the top of the
/// running game only, above the keyboard, so that whatever a command does can be seen at once.
/// The touch controls are put away meanwhile: typing never moves the player.
final class TerminalOverlay: UIView, UITextFieldDelegate {
    var onClose: (() -> Void)?
    var terminal: Terminal? {
        didSet {
            terminal?.onLines = { [weak self] in self?.show() }
            show()
        }
    }
    let input = CommandField()
    let text = UITextView()
    private let panel = UIView()
    private let font = UIFont.monospacedSystemFont(ofSize: 15, weight: .medium)
    private var top = NSLayoutConstraint(), height = NSLayoutConstraint()
    private let below = UIStackView()      // the line to type in, and the keys
    private var rarer: [UIView] = []       // keys that a tiny window has no room for
    /// The crosshair: what `fill` and `boom` are about.
    let aim = UILabel()

    func covers(_ v: UIView) -> Bool { panel.frame.intersects(v.frame) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        panel.backgroundColor = Self.paper
        panel.layer.cornerRadius = 14
        panel.layer.borderWidth = 2
        panel.layer.borderColor = Self.said.withAlphaComponent(0.45).cgColor
        panel.translatesAutoresizingMaskIntoConstraints = false
        addSubview(panel)

        text.isEditable = false
        text.isSelectable = true          // so it can be copied
        text.backgroundColor = .clear
        text.indicatorStyle = .white
        text.textContainerInset = UIEdgeInsets(top: 4, left: 2, bottom: 4, right: 2)
        text.accessibilityLabel = "Terminal"
        text.allowsKeyboardScrolling = false   // a page key that is held down would make it flash

        let prompt = UILabel()
        prompt.text = ">"
        prompt.font = font
        prompt.textColor = Self.typed
        prompt.setContentHuggingPriority(.required, for: .horizontal)
        prompt.setContentCompressionResistancePriority(.required, for: .horizontal)

        input.font = font
        input.textColor = Self.typed
        input.tintColor = Self.typed      // the cursor, which blinks by itself
        input.attributedPlaceholder = NSAttributedString(
            string: "type help", attributes: [.font: font, .foregroundColor: Self.said.withAlphaComponent(0.5)])
        // Commands are typed as they are.
        input.autocapitalizationType = .none
        input.autocorrectionType = .no
        input.spellCheckingType = .no
        input.smartQuotesType = .no
        input.smartDashesType = .no
        input.smartInsertDeleteType = .no
        input.returnKeyType = .go
        input.enablesReturnKeyAutomatically = false
        input.keyboardAppearance = .dark
        input.delegate = self
        input.accessibilityLabel = "Command"
        input.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)   // it scrolls
        input.onKey = { [weak self] in self?.press($0) }

        // The keys that the keyboard on the screen does not have.
        let keys = UIStackView(arrangedSubviews: CommandField.Key.allCases.map { key in
            var look = UIButton.Configuration.filled()
            look.title = key.title
            look.baseBackgroundColor = key == .close ? UIColor(red: 0.32, green: 0.35, blue: 0.43, alpha: 1) : UIColor(red: 0.10, green: 0.30, blue: 0.22, alpha: 1)
            look.baseForegroundColor = .white
            look.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 2, bottom: 4, trailing: 2)
            look.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { [font] in
                var out = $0; out.font = font; return out
            }
            let b = UIButton(configuration: look, primaryAction: UIAction { [weak self] _ in self?.press(key) })
            b.accessibilityLabel = key.spoken
            b.heightAnchor.constraint(equalToConstant: 44).isActive = true
            b.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            return b
        })
        keys.spacing = 6
        keys.distribution = .fillEqually
        keys.setContentHuggingPriority(.required, for: .horizontal)
        rarer = zip(CommandField.Key.allCases, keys.arrangedSubviews).filter { $0.0 == .newer || $0.0 == .next }.map { $0.1 }

        let line = UIStackView(arrangedSubviews: [prompt, input])
        line.spacing = 6
        below.addArrangedSubview(line)
        below.addArrangedSubview(keys)
        below.axis = .vertical
        below.spacing = 4
        let all = UIStackView(arrangedSubviews: [text, below])
        all.axis = .vertical
        all.spacing = 4
        all.translatesAutoresizingMaskIntoConstraints = false
        panel.addSubview(all)
        input.heightAnchor.constraint(equalToConstant: 44).isActive = true

        // `fill` and `boom` happen where the player looks: the middle of the screen.
        aim.text = "+"
        aim.font = .systemFont(ofSize: 28, weight: .bold)
        aim.textColor = UIColor.white.withAlphaComponent(0.85)
        aim.isAccessibilityElement = false
        aim.translatesAutoresizingMaskIntoConstraints = false
        insertSubview(aim, belowSubview: panel)
        aim.centerXAnchor.constraint(equalTo: centerXAnchor).isActive = true
        aim.centerYAnchor.constraint(equalTo: centerYAnchor).isActive = true

        let safe = safeAreaLayoutGuide
        top = panel.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8)
        height = panel.heightAnchor.constraint(equalToConstant: 300)
        let wide = panel.widthAnchor.constraint(equalToConstant: 900)
        wide.priority = .init(700)
        NSLayoutConstraint.activate([
            top, height, wide,
            panel.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            panel.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -16),
            all.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 10),
            all.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -10),
            all.topAnchor.constraint(equalTo: panel.topAnchor, constant: 6),
            all.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -8),
        ])
        let watch = NotificationCenter.default
        watch.addObserver(self, selector: #selector(keyboardMoves), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        watch.addObserver(self, selector: #selector(keyboardMoves), name: UIResponder.keyboardWillHideNotification, object: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    static let paper = UIColor(red: 0.03, green: 0.06, blue: 0.05, alpha: 0.86)
    static let said = UIColor(red: 0.80, green: 0.95, blue: 0.84, alpha: 1)
    static let typed = UIColor(red: 1.00, green: 0.86, blue: 0.45, alpha: 1)
    static let wrong = UIColor(red: 1.00, green: 0.66, blue: 0.58, alpha: 1)
    static let note = UIColor(red: 0.66, green: 0.84, blue: 1.00, alpha: 1)

    // ---- where it is -----------------------------------------------------------

    private var keyboard: CGFloat = 0      // how much of this view it covers

    @objc private func keyboardMoves(_ n: Notification) {
        guard let window, let end = (n.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue else { return }
        let here = convert(window.convert(end, from: window.screen.coordinateSpace), from: window)
        keyboard = n.name == UIResponder.keyboardWillHideNotification ? 0 : max(0, bounds.maxY - here.minY)
        setNeedsLayout()
    }

    override func layoutSubviews() {
        top.constant = max(8, windowButtons.height + 4)
        // Half of what the keyboard leaves free, and enough for a few lines and the keys.
        // The middle of the screen, where the crosshair is, stays free.
        let panelTop = safeAreaInsets.top + top.constant
        let free = min(bounds.height - keyboard - 8, bounds.midY - 24) - panelTop
        height.constant = max(135, min(free, max(230, (bounds.height - keyboard) * 0.5)))
        // In a low window the keys go beside the line, so that more lines fit above it.
        let wide = bounds.width >= 700, tiny = !wide && height.constant < 170
        below.axis = tiny || (wide && height.constant < 240) ? .horizontal : .vertical
        below.distribution = below.axis == .horizontal && wide ? .fillEqually : .fill
        for key in rarer where key.isHidden != tiny { key.isHidden = tiny }
        super.layoutSubviews()
    }

    // ---- open and closed ----------------------------------------------------------

    func open() {
        isHidden = false
        input.becomeFirstResponder()
        toEnd()
    }

    func close() {
        input.resignFirstResponder()
        isHidden = true
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        // A tap on the game goes back to it.
        guard let t = touches.first, !panel.frame.contains(t.location(in: self)) else { return }
        onClose?()
    }

    // ---- lines and keys -------------------------------------------------------------

    private func show() {
        guard let terminal else { return }
        // Whoever has scrolled up to read something stays there.
        let atEnd = text.contentOffset.y >= text.contentSize.height - text.bounds.height - 40
        let all = NSMutableAttributedString()
        for line in terminal.lines {
            let colour: UIColor
            switch line.kind {
            case .typed: colour = Self.typed
            case .wrong: colour = Self.wrong
            case .note: colour = Self.note
            case .said, .cleared: colour = Self.said
            }
            all.append(NSAttributedString(string: line.shown + "\n", attributes: [.font: font, .foregroundColor: colour]))
        }
        text.attributedText = all
        if atEnd { toEnd() }
    }

    private func toEnd() {
        text.layoutIfNeeded()
        text.scrollRangeToVisible(NSRange(location: max(0, text.textStorage.length - 1), length: 1))
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
        let line = input.text ?? ""
        input.text = ""
        terminal?.type(line)
        toEnd()
        return false
    }

    func press(_ key: CommandField.Key) {
        let now = input.text ?? ""
        switch key {
        case .tab:
            // What is after the cursor stays.
            let at = input.selectedTextRange.map { input.offset(from: input.beginningOfDocument, to: $0.start) } ?? now.utf16.count
            let all = now as NSString
            guard let begun = terminal?.complete(all.substring(to: at)) else { return }
            input.text = begun + all.substring(from: at)
            if let p = input.position(from: input.beginningOfDocument, offset: begun.utf16.count) {
                input.selectedTextRange = input.textRange(from: p, to: p)
            }
        case .older: if let line = terminal?.goBack(from: now) { input.text = line }
        case .newer: if let line = terminal?.goForward() { input.text = line }
        case .next: input.insertText("; ")
        case .close: onClose?()
        }
    }
}

/// Tab, the arrow keys and Esc of a real keyboard mean something else here than in a letter.
final class CommandField: UITextField {
    enum Key: CaseIterable {
        case tab, older, newer, next, close
        var title: String {
            switch self {
            case .tab: return "Tab"
            case .older: return "↑"
            case .newer: return "↓"
            case .next: return ";"
            case .close: return "Close"
            }
        }
        var spoken: String {
            switch self {
            case .tab: return "Finish the word"
            case .older: return "The line before"
            case .newer: return "The line after"
            case .next: return "Another command"
            case .close: return "Close the terminal"
            }
        }
    }
    var onKey: ((Key) -> Void)?

    override var keyCommands: [UIKeyCommand]? {
        [("\t", #selector(tab)), (UIKeyCommand.inputUpArrow, #selector(up)),
         (UIKeyCommand.inputDownArrow, #selector(down)), (UIKeyCommand.inputEscape, #selector(esc))].map {
            let c = UIKeyCommand(input: $0.0, modifierFlags: [], action: $0.1)
            c.wantsPriorityOverSystemBehavior = true
            return c
        }
    }
    @objc private func tab() { onKey?(.tab) }
    @objc private func up() { onKey?(.older) }
    @objc private func down() { onKey?(.newer) }
    @objc private func esc() { onKey?(.close) }
}
