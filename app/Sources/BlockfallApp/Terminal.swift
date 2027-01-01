// ============================================================================
// Blockfall - Terminal (#368)
// What the Mac and the iPad share of the terminal: the lines, what was typed before, and Tab.
// Everything a command does is the engine's (engine-rs/bfcore/src/world/terminal.rs), so both
// apps know the same words.
// ============================================================================
import CBlockcore
import Foundation
import QuartzCore

final class Terminal {
    struct Line {
        enum Kind: Int { case said, typed, wrong, note, cleared }
        var kind: Kind
        var text: String
        /// Not by colour alone: everyone can see what is what.
        var shown: String {
            switch kind {
            case .typed: return "> " + text
            case .wrong: return "! " + text
            case .note: return "* " + text
            case .said, .cleared: return text
            }
        }
    }

    private let engine: bf_engine
    private var read: UInt64 = 0
    private(set) var lines: [Line] = []
    private(set) var status = bf_terminal_status()
    /// New lines are there, or the old ones are gone.
    var onLines: (() -> Void)?
    /// How many numbers are changed is different now.
    var onNumbers: (() -> Void)?
    /// `time night` has let go of a sun that was pinned with a key.
    var onTimeMode: ((Int32) -> Void)?

    init(engine: bf_engine) { self.engine = engine }

    // ---- typing ------------------------------------------------------------

    /// What was typed, also in the worlds before this one. The last one is the newest.
    private static var typed: [String] = []
    private var older = 0          // how far back the arrow keys are
    private var draft = ""         // what was being written before they were used

    func type(_ text: String) {
        older = 0; draft = ""
        // Several lines out of the clipboard are several commands.
        for line in text.split(whereSeparator: \.isNewline).map({ $0.trimmingCharacters(in: .whitespaces) }) where !line.isEmpty {
            if Terminal.typed.last != line { Terminal.typed.append(line) }
            if Terminal.typed.count > 200 { Terminal.typed.removeFirst() }
            line.withCString { bf_terminal_type(engine, $0) }
        }
        tick()
    }

    /// The line before this one, or after it. Nil: there is none.
    func goBack(from now: String) -> String? {
        guard older < Terminal.typed.count else { return nil }
        if older == 0 { draft = now }
        older += 1
        return Terminal.typed[Terminal.typed.count - older]
    }
    func goForward() -> String? {
        guard older > 0 else { return nil }
        older -= 1
        return older == 0 ? draft : Terminal.typed[Terminal.typed.count - older]
    }

    /// Finish the last word of what is before the cursor. If it could be several, they are
    /// shown, like in a real one.
    func complete(_ text: String) -> String {
        var out = [CChar](repeating: 0, count: 8192)
        let count = text.withCString { bf_terminal_complete(engine, $0, &out, UInt32(out.count)) }
        var words = String(cString: out).components(separatedBy: "\n")
        guard count > 0, !words.isEmpty else { return text }
        let line = words.removeFirst()
        if count > 1, line == text {
            waiting.append(Line(kind: .said, text: words.prefix(40).joined(separator: "  ") + (count > 40 ? "  ..." : "")))
            tick()
        }
        return line
    }

    // ---- once a frame --------------------------------------------------------

    private var waiting: [Line] = []
    private var waitingSince = 0.0
    private var shownAt = 0.0
    /// The lines on the screen change so often at most, whoever makes them change and however.
    /// A list of commands that fills this part of the screen and wipes it again would flash, and
    /// so would a key that is held down.
    private static let calm = 0.4
    /// What was typed waits this long for its answer, so that both are there at once.
    private static let together = 0.15

    func tick() {
        let before = status
        bf_terminal_status_get(engine, &status)
        if (before.changed, before.offered) != (status.changed, status.offered) { onNumbers?() }
        if before.time_mode != status.time_mode { onTimeMode?(Int32(status.time_mode)) }
        var out = [CChar](repeating: 0, count: 32 * 1024)
        let now = CACurrentMediaTime()
        if waiting.isEmpty { waitingSince = now }
        while true {
            let last = bf_terminal_read(engine, read, &out, UInt32(out.count))
            guard last > read else { break }
            read = last
            for line in String(cString: out).split(separator: "\n") {
                guard let kind = line.first?.wholeNumberValue.flatMap(Line.Kind.init(rawValue:)) else { continue }
                waiting.append(Line(kind: kind, text: String(line.dropFirst())))
            }
        }
        guard let last = waiting.last, now - shownAt >= Self.calm else { return }
        if last.kind == .typed, status.busy == 1, now - waitingSince < Self.together { return }
        shownAt = now
        let new = waiting
        waiting = []
        add(new)
    }

    private func add(_ new: [Line]) {
        for line in new {
            if line.kind == .cleared { lines = [] } else { lines.append(line) }
        }
        if lines.count > 1000 { lines.removeFirst(lines.count - 1000) }
        onLines?()
    }

    // ---- the pause menu ---------------------------------------------------------

    /// A button does what a line would do, but nobody typed it.
    private func press(_ line: String) { bf_terminal_type(engine, line) }

    /// "3 numbers changed", and what the button beside it says and does. Nil: all is normal.
    var note: (text: String, button: String, act: () -> Void)? {
        guard status.guest == 0 else { return nil }
        func numbers(_ n: UInt32) -> String { n == 1 ? "1 number" : "\(n) numbers" }
        if status.changed > 0 {
            return (numbers(status.changed) + " changed", "Reset", { [weak self] in self?.press("reset all") })
        }
        if status.offered > 0 {
            let are = status.offered == 1 ? "is" : "are"
            return ("The game stopped by accident, so \(numbers(status.offered)) \(are) off", "Put Back", { [weak self] in self?.press("putback") })
        }
        return nil
    }
}
