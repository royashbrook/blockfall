import Foundation
import simd

/// A pack is a folder of pictures and small text files that say how the whole game looks and moves
/// (#369). This file reads the text. Everything a text file can say is in a table of `PackField`s.
/// The same table reads a file, writes one, and explains every line in READ ME.txt, so the three
/// can never disagree. A pack is only pictures and numbers. Nothing in it is ever run.

/// Something in a pack that did not work, in words for the person who made it.
struct PackProblem: Equatable {
    let file: String
    var line: Int?
    let what: String
    /// Somebody may still be saving the file.
    var unfinished = false
    var text: String { (line.map { "\(file), line \($0): " } ?? "\(file): ") + what }
}

enum PackValue: Equatable {
    case colour(SIMD3<Float>)       // as on the screen, 0 to 1
    case number(Float)              // a percent is a share, 60% is 0.6
    case choice(Int)
    case text(String)
}

/// What may stand behind the colon.
enum PackKind {
    case colour
    case maybeColour                        // a colour, or "as always": choice 0
    case percent(Float, Float)              // the smallest and the largest share
    case number(Float, Float, String)       // the same, and what is counted
    case choice([String])
    case text(Int)                          // at most so many letters

    /// The value, or in plain words what was expected instead. A number outside its range is held at the edge.
    func read(_ raw: String) -> (value: PackValue?, trouble: String?) {
        let s = raw.trimmingCharacters(in: .whitespaces)
        switch self {
        case .colour:
            if let c = PackColour.read(s) { return (.colour(c), nil) }
            return (nil, "\"\(s.prefix(30))\" is not a colour I know. Write a name like light blue, or a number like #4FA8F5.")
        case .maybeColour:
            if s.isEmpty || PackText.plain(Substring(s)) == "as always" { return (.choice(0), nil) }
            if let c = PackColour.read(s) { return (.colour(c), nil) }
            return (nil, "\"\(s.prefix(30))\" is not a colour I know. Write a name like light blue, a number like #4FA8F5, or as always.")
        case .percent(let low, let high):
            guard let n = PackKind.number(s, unit: "%") else { return (nil, "\"\(s.prefix(30))\" is not a number. Write something like 60%.") }
            return held(n / 100, low, high) { "\(PackKind.short($0 * 100))%" }
        case .number(let low, let high, let unit):
            guard let n = PackKind.number(s, unit: unit) else { return (nil, "\"\(s.prefix(30))\" is not a number. Write something like \(PackKind.short(high)).") }
            return held(n, low, high) { PackKind.short($0) }
        case .choice(let words):
            if let i = words.firstIndex(of: s.lowercased()) { return (.choice(i), nil) }
            return (nil, "\"\(s.prefix(30))\" does not go here. Write \(words.joined(separator: " or ")).")
        case .text(let most):
            let clean = String(s.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }.map(Character.init).prefix(most))
            return clean.isEmpty ? (nil, "there is nothing behind the colon.") : (.text(clean), nil)
        }
    }

    private func held(_ n: Float, _ low: Float, _ high: Float, _ say: (Float) -> String) -> (PackValue?, String?) {
        if n < low { return (.number(low), "\(say(n)) is too little, the least is \(say(low)).") }
        if n > high { return (.number(high), "\(say(n)) is too much, the most is \(say(high)).") }
        return (.number(n), nil)
    }

    /// A plain number, with a comma or a point, and its unit if somebody wrote it.
    private static func number(_ s: String, unit: String) -> Float? {
        var t = s.lowercased()
        if !unit.isEmpty, t.hasSuffix(unit.lowercased()) { t = String(t.dropLast(unit.count)) }
        t = t.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".")
        guard !t.isEmpty, t.count < 12, t.allSatisfy({ $0.isASCII && ($0.isNumber || ".-+".contains($0)) }), let n = Float(t), n.isFinite else { return nil }
        return n
    }
    static func short(_ n: Float) -> String {
        n == n.rounded() ? String(Int(n)) : String(format: "%.2f", n).replacingOccurrences(of: "\\.?0+$", with: "", options: .regularExpression)
    }

    func write(_ v: PackValue) -> String {
        switch (self, v) {
        case (.colour, .colour(let c)), (.maybeColour, .colour(let c)): return PackColour.write(c)
        case (.maybeColour, _): return "as always"
        case (.percent, .number(let n)): return "\(PackKind.short(n * 100))%"
        case (.number(_, _, let unit), .number(let n)): return PackKind.short(n) + (unit.isEmpty ? "" : " \(unit)")
        case (.choice(let words), .choice(let i)): return words[i]
        case (_, .text(let s)): return s
        default: return ""
        }
    }
    /// For READ ME.txt.
    var explained: String {
        switch self {
        case .colour: return "a colour"
        case .maybeColour: return "a colour, or as always"
        case .percent(let a, let b): return "\(PackKind.short(a * 100))% to \(PackKind.short(b * 100))%"
        case .number(let a, let b, let unit): return "\(PackKind.short(a)) to \(PackKind.short(b))\(unit.isEmpty ? "" : " \(unit)")"
        case .choice(let words): return words.joined(separator: " or ")
        case .text: return "any words"
        }
    }
}

/// Colours by name, as a child says them, or as #RRGGBB.
enum PackColour {
    static let names: [(String, UInt32)] = [
        ("red", 0xD9352C), ("orange", 0xF08A24), ("yellow", 0xF5CF3A), ("green", 0x4CA64C), ("blue", 0x3478D4), ("purple", 0x8450B8), ("pink", 0xEE8FB4),
        ("brown", 0x7A5234), ("black", 0x1C1A1E), ("white", 0xF7F5F0), ("grey", 0x8C8C90), ("gold", 0xDDA836), ("silver", 0xB9C0C8), ("cream", 0xF3E6C8),
        ("sand", 0xE6CE98), ("mint", 0x9ADBB8), ("turquoise", 0x35B8B4), ("sky", 0x6BB7F0), ("navy", 0x1F2F5C), ("lilac", 0xBFA3E0), ("coral", 0xF27C66),
        ("peach", 0xF8C09A), ("moss", 0x62793A), ("rust", 0xA9502A), ("wine", 0x7C2A3C), ("sun", 0xFFE9A8),
    ]
    static func read(_ s: String) -> SIMD3<Float>? {
        if s.hasPrefix("#") {
            let h = s.dropFirst()
            guard h.count == 6, h.allSatisfy(\.isHexDigit), let n = UInt32(h, radix: 16) else { return nil }
            return colour(n)
        }
        var words = s.lowercased().replacingOccurrences(of: "gray", with: "grey").split(separator: " ").map(String.init)
        guard let last = words.popLast(), let n = names.first(where: { $0.0 == last })?.1 else { return nil }
        var c = colour(n)
        for w in words.reversed() {
            switch w {
            case "light": c = simd_mix(c, .one, .init(repeating: 0.42))
            case "pale": c = simd_mix(c, .one, .init(repeating: 0.66))
            case "dark": c *= 0.58
            case "bright": let grey = simd_reduce_add(c) / 3; c = simd_clamp((c - grey) * 1.35 + grey + 0.05, .zero, .one)
            case "dull": let grey = simd_reduce_add(c) / 3; c = simd_mix(c, .init(repeating: grey), .init(repeating: 0.5))
            case "very": continue
            default: return nil
            }
        }
        return c
    }
    private static func colour(_ n: UInt32) -> SIMD3<Float> { SIMD3(Float(n >> 16 & 255), Float(n >> 8 & 255), Float(n & 255)) / 255 }
    static func write(_ c: SIMD3<Float>) -> String {
        let b = (simd_clamp(c, .zero, .one) * 255).rounded(.toNearestOrAwayFromZero)
        return String(format: "#%02X%02X%02X", Int(b.x), Int(b.y), Int(b.z))
    }
}

/// One thing a text file can say, and where it goes.
struct PackField<Whole> {
    var section = ""
    let name: String
    let help: String
    let kind: PackKind
    let get: (Whole) -> PackValue
    let set: (inout Whole, PackValue) -> Void
}

/// The lines of a text file: `name: value   # what it does`, and `[somebody]` begins a part of its own.
enum PackText {
    static let mostBytes = 64 * 1024, mostProblems = 40
    struct Line: Equatable { let section: String, name: String, value: String, number: Int, begin: Int }     // begin: where its part begins

    /// Capital letters and extra spaces make no difference.
    static func plain(_ s: Substring) -> String { s.lowercased().split(whereSeparator: \.isWhitespace).joined(separator: " ") }

    static func lines(_ data: Data, file: String, _ problems: inout [PackProblem]) -> [Line] {
        guard data.count <= mostBytes else {
            problems.append(PackProblem(file: file, what: "the file is too big, at most \(mostBytes / 1024) KB.")); return []
        }
        guard !data.contains(0), let all = String(data: data, encoding: .utf8) else {
            problems.append(PackProblem(file: file, what: "this is not plain text. Save it as plain text (UTF-8).")); return []
        }
        var section = "", begin = 1, out: [Line] = []
        for (i, raw) in all.replacingOccurrences(of: "\u{FEFF}", with: "").split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).enumerated() {
            let line = withoutComment(raw).trimmingCharacters(in: .whitespaces)
            if line.isEmpty { continue }
            if line.hasPrefix("[") {
                guard line.hasSuffix("]"), line.count > 2 else {
                    add(PackProblem(file: file, line: i + 1, what: "a part begins with a name in brackets, like [woodcutter]."), &problems); continue
                }
                section = plain(line.dropFirst().dropLast()); begin = i + 1; continue
            }
            guard let colon = line.firstIndex(of: ":") else {
                add(PackProblem(file: file, line: i + 1, what: "I expected a name, a colon and a value, like bounce: 60%."), &problems); continue
            }
            out.append(Line(section: section, name: plain(line[..<colon]), value: String(line[line.index(after: colon)...]), number: i + 1, begin: begin))
        }
        return out
    }

    /// A # begins a comment, unless a colour like #4FA8F5 starts there.
    private static func withoutComment(_ s: Substring) -> Substring {
        var from = s.startIndex
        while let hash = s[from...].firstIndex(of: "#") {
            let six = s[s.index(after: hash)...].prefix(6), end = s.index(hash, offsetBy: 7, limitedBy: s.endIndex) ?? s.endIndex
            let isColour = six.count == 6 && six.allSatisfy(\.isHexDigit) && (end == s.endIndex || s[end].isWhitespace)
                && s[..<hash].contains(":") && s[..<hash].last(where: { !$0.isWhitespace }) == ":"
            if !isColour { return s[..<hash] }
            from = end
        }
        return s
    }

    static func add(_ p: PackProblem, _ problems: inout [PackProblem]) { if problems.count < mostProblems { problems.append(p) } }

    /// Puts every line in its place. What nobody knows is skipped with a hint, so that a pack from a
    /// later version of the game still works here.
    static func read<Whole>(_ lines: [Line], _ fields: [PackField<Whole>], into whole: inout Whole, file: String, _ problems: inout [PackProblem]) {
        let table = Dictionary(fields.map { ("\($0.section)\n\($0.name)", $0) }, uniquingKeysWith: { a, _ in a })
        let sections = Set(fields.map(\.section))
        var strangers = Set<String>()
        for l in lines {
            guard sections.contains(l.section) else {
                if l.section.isEmpty {
                    if strangers.insert("").inserted { add(PackProblem(file: file, line: l.number, what: "\"\(l.name.prefix(30))\" stands above the first part, so I skip it. Put it under the part it belongs to, like [\(fields.first?.section ?? "")]."), &problems) }
                } else if strangers.insert(l.section).inserted, problems.count < mostProblems {
                    add(PackProblem(file: file, line: l.begin, what: "I don't know the part [\(l.section.prefix(30))], so I skip it." + meant(l.section, sections.sorted())), &problems)
                }
                continue
            }
            guard let f = table["\(l.section)\n\(l.name)"] else {
                guard problems.count < mostProblems else { continue }           // looking for what was meant takes time
                add(PackProblem(file: file, line: l.number, what: "I don't know \"\(l.name.prefix(30))\", so I skip it." + meant(l.name, fields.filter { $0.section == l.section }.map(\.name))), &problems)
                continue
            }
            let (value, trouble) = f.kind.read(l.value)
            if let trouble { add(PackProblem(file: file, line: l.number, what: "\(l.name): \(trouble)"), &problems) }
            if let value { f.set(&whole, value) }
        }
    }

    /// " Did you mean ...?" for something close enough.
    private static func meant(_ word: String, _ known: [String]) -> String {
        guard word.count < 40, let best = known.filter({ !$0.isEmpty }).map({ ($0, apart(Array(word), Array($0))) }).min(by: { $0.1 < $1.1 }), best.1 <= max(2, word.count / 4) else { return "" }
        return " Did you mean \(best.0)?"
    }
    private static func apart(_ a: [Character], _ b: [Character]) -> Int {
        var row = Array(0...b.count)
        for i in 0..<a.count {
            var corner = row[0]; row[0] = i + 1
            for j in 0..<b.count { let above = row[j + 1]; row[j + 1] = min(above + 1, row[j] + 1, corner + (a[i] == b[j] ? 0 : 1)); corner = above }
        }
        return row[b.count]
    }

    /// The whole file, with every line explained.
    static func write<Whole>(_ whole: Whole, _ fields: [PackField<Whole>], title: String) -> String {
        var out = "# \(title)\n# Change what stands behind a colon and save. The game shows it right away.\n", section = ""
        for f in fields {
            if f.section != section { section = f.section; out += "\n[\(section)]\n" }
            let line = "\(f.name): \(f.kind.write(f.get(whole)))"
            out += line + String(repeating: " ", count: max(2, 40 - line.count)) + "# \(f.help)\n"
        }
        return out
    }
    /// The part of READ ME.txt about one file.
    static func explain<Whole>(_ fields: [PackField<Whole>], file: String) -> String {
        var out = "\(file)\n", section = ""
        for f in fields {
            if f.section != section { section = f.section; out += "\n  [\(section)]\n" }
            out += "  \(f.name) (\(f.kind.explained)): \(f.help)\n"
        }
        return out + "\n"
    }
}
