// ============================================================================
// Blockfall - TerminalView (#368)
// The terminal on the Mac: the key left of 1 opens it over the running game, Esc or the same
// key closes it. It covers the top of the window only, so that whatever a command does can be
// seen at once. While it is open the keyboard is its own, and the player stands still.
// ============================================================================
import AppKit
import Carbon.HIToolbox

/// The lines. Keys that turn pages work here too after a click, and each page is another picture.
private final class LinesView: NSTextView {
    var mayMove: () -> Bool = { true }

    override func doCommand(by what: Selector) {
        let name = NSStringFromSelector(what)
        if ["page", "scroll", "move"].contains(where: name.hasPrefix), !mayMove() { return }
        super.doCommand(by: what)
    }
}

final class TerminalView: NSView, NSTextFieldDelegate {
    var onClose: (() -> Void)?
    let input = NSTextField()
    let text: NSTextView = LinesView()
    private let panel = NSView(), scroll = NSScrollView(), prompt = NSTextField(labelWithString: ">")
    private let terminal: Terminal
    private let font: NSFont

    /// The key left of 1. On most European keyboards that is another one than on American ones,
    /// and the American one is beside the left shift key.
    static func opens(_ keyCode: UInt16) -> Bool {
        keyCode == UInt16(kVK_ANSI_Grave) || keyCode == UInt16(kVK_ISO_Section)
    }

    init(frame: NSRect, terminal: Terminal, textScale: CGFloat) {
        self.terminal = terminal
        font = .monospacedSystemFont(ofSize: (13 * textScale).rounded(), weight: .medium)
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
        appearance = NSAppearance(named: .darkAqua)

        panel.wantsLayer = true
        panel.layer?.backgroundColor = Self.paper.cgColor
        panel.layer?.cornerRadius = 12
        panel.layer?.borderWidth = 2
        panel.layer?.borderColor = Self.said.withAlphaComponent(0.45).cgColor

        text.isEditable = false
        text.isSelectable = true          // so it can be copied
        text.drawsBackground = false
        text.textContainerInset = NSSize(width: 4, height: 4)
        text.isVerticallyResizable = true
        text.autoresizingMask = [.width]
        text.textContainer?.widthTracksTextView = true
        text.setAccessibilityLabel("Terminal")
        (text as? LinesView)?.mayMove = { [weak self] in self?.mayTurnPage() ?? true }
        scroll.documentView = text
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true

        input.font = font
        input.textColor = Self.typed
        input.drawsBackground = false
        input.isBordered = false
        input.focusRingType = .none
        input.delegate = self
        input.placeholderAttributedString = NSAttributedString(
            string: "type help, and press Return", attributes: [.font: font, .foregroundColor: Self.said.withAlphaComponent(0.5)])
        input.lineBreakMode = .byClipping
        input.cell?.isScrollable = true
        input.setAccessibilityLabel("Command")
        prompt.font = font
        prompt.textColor = Self.typed

        addSubview(panel)
        for v in [scroll, prompt, input] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            panel.addSubview(v)
        }
        panel.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            panel.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            panel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            panel.topAnchor.constraint(equalTo: topAnchor, constant: 12),
            // The middle of the window, where the player looks, stays free.
            panel.heightAnchor.constraint(equalTo: heightAnchor, multiplier: 0.42),
            scroll.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 8),
            scroll.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -8),
            scroll.topAnchor.constraint(equalTo: panel.topAnchor, constant: 8),
            scroll.bottomAnchor.constraint(equalTo: input.topAnchor, constant: -4),
            prompt.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 14),
            prompt.firstBaselineAnchor.constraint(equalTo: input.firstBaselineAnchor),
            input.leadingAnchor.constraint(equalTo: prompt.trailingAnchor, constant: 4),
            input.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -14),
            input.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -10),
        ])
        terminal.onLines = { [weak self] in self?.show() }
        show()
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    static let paper = NSColor(calibratedRed: 0.03, green: 0.06, blue: 0.05, alpha: 0.86)
    static let said = NSColor(calibratedRed: 0.80, green: 0.95, blue: 0.84, alpha: 1)
    static let typed = NSColor(calibratedRed: 1.00, green: 0.86, blue: 0.45, alpha: 1)
    static let wrong = NSColor(calibratedRed: 1.00, green: 0.66, blue: 0.58, alpha: 1)
    static let note = NSColor(calibratedRed: 0.66, green: 0.84, blue: 1.00, alpha: 1)

    /// The keyboard is ours from now on.
    func takeKeyboard() {
        window?.makeFirstResponder(input)
        // The cursor blinks by itself, about once a second.
        (input.currentEditor() as? NSTextView)?.insertionPointColor = Self.typed
    }

    private func show() {
        // Whoever has scrolled up to read something stays there.
        let atEnd = scroll.contentView.bounds.maxY >= text.frame.maxY - 30
        let all = NSMutableAttributedString()
        for line in terminal.lines {
            let colour: NSColor
            switch line.kind {
            case .typed: colour = Self.typed
            case .wrong: colour = Self.wrong
            case .note: colour = Self.note
            case .said, .cleared: colour = Self.said
            }
            all.append(NSAttributedString(string: line.shown + "\n", attributes: [.font: font, .foregroundColor: colour]))
        }
        text.textStorage?.setAttributedString(all)
        if atEnd { text.scrollToEndOfDocument(nil) }
    }

    // ---- keys ------------------------------------------------------------------

    func control(_ control: NSControl, textView: NSTextView, doCommandBy what: Selector) -> Bool {
        switch what {
        case #selector(insertNewline(_:)):
            let line = input.stringValue
            input.stringValue = ""
            terminal.type(line)
            text.scrollToEndOfDocument(nil)
        case #selector(moveUp(_:)):
            put(terminal.goBack(from: input.stringValue))
        case #selector(moveDown(_:)):
            put(terminal.goForward())
        case #selector(insertTab(_:)):
            // What is after the cursor stays.
            let all = input.stringValue as NSString
            let at = min(textView.selectedRange().location, all.length)
            let begun = terminal.complete(all.substring(to: at))
            input.stringValue = begun + all.substring(from: at)
            input.currentEditor()?.selectedRange = NSRange(location: (begun as NSString).length, length: 0)
        case #selector(cancelOperation(_:)):
            onClose?()
        case #selector(scrollPageUp(_:)), #selector(pageUp(_:)):
            if mayTurnPage() { text.pageUp(nil) }
        case #selector(scrollPageDown(_:)), #selector(pageDown(_:)):
            if mayTurnPage() { text.pageDown(nil) }
        default:
            return false
        }
        return true
    }

    /// A page is another picture. Held down, the key turns three in a second.
    private var turnedAt = 0.0
    private func mayTurnPage() -> Bool {
        guard CACurrentMediaTime() - turnedAt >= 0.33 else { return false }
        turnedAt = CACurrentMediaTime()
        return true
    }

    private func put(_ line: String?) {
        guard let line else { return }
        input.stringValue = line
        input.currentEditor()?.selectedRange = NSRange(location: (line as NSString).length, length: 0)
    }

    /// The key that opened it closes it again: its sign is of no use in a command.
    func controlTextDidChange(_ obj: Notification) {
        let signs = CharacterSet(charactersIn: "`§±~^²°")
        guard let last = input.stringValue.unicodeScalars.last, signs.contains(last), last != "~" || input.stringValue == "~" else { return }
        input.stringValue.unicodeScalars.removeLast()
        onClose?()
    }

    /// The menu bar has no Edit menu, so these four are done here.
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        guard e.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
              let who = window?.firstResponder as? NSTextView, who === text || who === input.currentEditor() else { return false }
        switch e.charactersIgnoringModifiers {
        case "c": (who.selectedRange().length == 0 ? text : who).copy(nil)
        case "v": takeKeyboardKeepingText(); (input.currentEditor() as? NSTextView)?.pasteAsPlainText(nil)
        case "x": who.cut(nil)
        case "a": who.selectAll(nil)
        default: return false
        }
        return true
    }

    private func takeKeyboardKeepingText() {
        guard input.currentEditor() == nil else { return }
        takeKeyboard()
        put(input.stringValue)
    }

    override func keyDown(with e: NSEvent) {
        // The lines have the keyboard, to be copied. Esc closes, anything else is typing.
        if e.keyCode == UInt16(kVK_Escape) || Self.opens(e.keyCode) { onClose?(); return }
        takeKeyboardKeepingText()
        input.currentEditor()?.keyDown(with: e)
    }

    // A click on the game goes back to it. One on the terminal is for the terminal.
    override func mouseDown(with e: NSEvent) {
        if panel.frame.contains(convert(e.locationInWindow, from: nil)) { takeKeyboardKeepingText() } else { onClose?() }
    }
    override func rightMouseDown(with event: NSEvent) {}
}
