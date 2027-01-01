// ============================================================================
// Blockfall - PackTest (#369)
// Packs are made by children, and come from anybody. Whatever is in the folder, the game must say what
// is wrong in plain words, fall back, and go on.
//
//   Blockfall --packtest
// ============================================================================
import AppKit
import Foundation
import simd

func runPackTest() -> Bool {
    setvbuf(stdout, nil, _IOLBF, 0)
    var ok = true, count = 0
    func check(_ fine: Bool, _ what: @autoclosure () -> String) { count += 1; if !fine { ok = false; print("FAIL \(what())") } }

    // ---- the text ----
    struct Toy { var bounce: Float = 0.5, sky = SIMD3<Float>(0, 0, 1), pace: Float = 0, name = "x", axe: Float = 0 }
    let fields: [PackField<Toy>] = [
        PackField(name: "bounce", help: "how much they hop", kind: .percent(0, 1), get: { .number($0.bounce) }, set: { if case .number(let n) = $1 { $0.bounce = n } }),
        PackField(name: "sky at noon", help: "the colour above", kind: .colour, get: { .colour($0.sky) }, set: { if case .colour(let c) = $1 { $0.sky = c } }),
        PackField(name: "pictures a second", help: "0 is smooth", kind: .number(0, 24, ""), get: { .number($0.pace) }, set: { if case .number(let n) = $1 { $0.pace = n } }),
        PackField(name: "name", help: "what it is called", kind: .text(20), get: { .text($0.name) }, set: { if case .text(let t) = $1 { $0.name = t } }),
        PackField(section: "woodcutter", name: "bounce", help: "his own", kind: .percent(0, 1), get: { .number($0.axe) }, set: { if case .number(let n) = $1 { $0.axe = n } }),
    ]
    func read(_ text: String) -> (Toy, [PackProblem]) {
        var toy = Toy(), problems: [PackProblem] = []
        let lines = PackText.lines(Data(text.utf8), file: "movement.txt", &problems)
        PackText.read(lines, fields, into: &toy, file: "movement.txt", &problems)
        return (toy, problems)
    }
    func expect(_ text: String, _ what: String, _ fine: (Toy) -> Bool, problem: String? = nil, line: Int? = nil) {
        let (toy, problems) = read(text)
        check(fine(toy), "\(what): the value is wrong, \(toy)")
        if let problem { check(problems.count == 1 && problems[0].what.contains(problem) && problems[0].line == line, "\(what): it said \(problems.map(\.text))") }
        else { check(problems.isEmpty, "\(what): it complained, \(problems.map(\.text))") }
    }
    expect("bounce: 60%   # high", "a plain line", { $0.bounce == 0.6 })
    expect("  BOUNCE :60 %\r\n", "capitals, spaces and a Windows line", { $0.bounce == 0.6 })
    expect("\u{FEFF}bounce: 62,5%", "a comma, and a mark some programs put in front", { abs($0.bounce - 0.625) < 1e-5 })
    expect("sky at noon: light blue  # mine", "a colour by name", { $0.sky.z > $0.sky.x && $0.sky.x > 0.4 })
    expect("sky at noon: #4FA8F5   # the colour straight above you", "a colour by number, then a comment", { PackColour.write($0.sky) == "#4FA8F5" })
    expect("sky at noon: #4FA8F5", "a colour by number", { PackColour.write($0.sky) == "#4FA8F5" })
    expect("bounce: 10%\n[Woodcutter]\nbounce: 90%", "a part of its own", { $0.bounce == 0.1 && $0.axe == 0.9 })
    expect("# only a comment\n\n   \n", "nothing at all", { $0.bounce == 0.5 })
    expect("sky at noon: bluuue", "a colour that does not exist", { $0.sky == SIMD3(0, 0, 1) }, problem: "light blue", line: 1)
    expect("\nbounce: very much", "words for a number", { $0.bounce == 0.5 }, problem: "60%", line: 2)
    expect("bounce: 5000%", "far too much", { $0.bounce == 1 }, problem: "the most is 100%", line: 1)
    expect("bounce: -3%", "less than nothing", { $0.bounce == 0 }, problem: "the least is 0%", line: 1)
    for bad in ["nan", "inf", "-inf", "1e30", "0x10", "", "٣", "1.2.3", String(repeating: "9", count: 400)] {
        let (toy, problems) = read("bounce: \(bad)")
        check(toy.bounce >= 0 && toy.bounce <= 1 && problems.count == 1, "\"\(bad.prefix(12))\" must not get through: \(toy.bounce), \(problems.map(\.text))")
    }
    expect("bounse: 60%", "a typing mistake", { $0.bounce == 0.5 }, problem: "Did you mean bounce?", line: 1)
    expect("[wodcutter]\nbounce: 1%\nbounce: 2%", "a stranger, only once", { $0.axe == 0 }, problem: "[wodcutter]", line: 1)
    var loose = Look.plain, said: [PackProblem] = []
    PackText.read(PackText.lines(Data("sunlight: red\n".utf8), file: "light.txt", &said), Look.fields, into: &loose, file: "light.txt", &said)
    check(said.count == 1 && said[0].text.contains("\"sunlight\" stands above the first part") && said[0].text.contains("[day]"), "a line above every part, it said \(said.map(\.text))")
    expect("bounce 60%", "no colon", { $0.bounce == 0.5 }, problem: "a name, a colon and a value", line: 1)
    expect("name: \u{1B}[31mred\u{7}", "letters that are commands for a terminal", { $0.name == "[31mred" })
    check(read(String(repeating: "nonsense\n", count: 5000)).1.count <= PackText.mostProblems, "thousands of mistakes must not fill the settings")
    check(read(String(repeating: "a", count: 70_000)).1.first?.what.contains("too big") == true, "a text file that is too big")
    var problems: [PackProblem] = []
    check(PackText.lines(Data([0xFF, 0xFE, 0x41, 0x00]), file: "x", &problems).isEmpty && problems.count == 1, "not a text")
    let start = Date()
    _ = read((0..<900).map { "\(String(repeating: "xy", count: 19))\($0): 1" }.joined(separator: "\n"))
    check(Date().timeIntervalSince(start) < 2, "a file full of near misses must not take long")

    // ---- what the game writes, it can read ----
    for look in Look.all {
        let text = PackText.write(look, Look.fields, title: look.name)
        var again = Look.plain, trouble: [PackProblem] = []
        PackText.read(PackText.lines(Data(text.utf8), file: "light.txt", &trouble), Look.fields, into: &again, file: "light.txt", &trouble)
        check(trouble.isEmpty, "\(look.name): \(trouble.map(\.text))")
        for f in Look.fields {
            let a = f.kind.write(f.get(look)), b = f.kind.write(f.get(again))
            check(a == b, "\(look.name), [\(f.section)] \(f.name): wrote \(a), read \(b)")
            if case .colour(let x) = f.get(look), case .colour(let y) = f.get(again) { check(simd_reduce_max(simd_abs(x - y)) <= 0.5 / 255 + 1e-5, "\(look.name), \(f.name): \(x) became \(y)") }
        }
    }
    check(Set(Look.fields.map { "\($0.section)|\($0.name)" }).count == Look.fields.count, "two values must not have the same name")
    for f in Look.fields { check(f.name == PackText.plain(Substring(f.name)) && f.section == PackText.plain(Substring(f.section)) && !f.help.isEmpty, "\(f.name) can never be found, or says nothing") }

    // ---- the folder ----
    let fm = FileManager.default, root = fm.temporaryDirectory.appendingPathComponent("pack-test-\(UUID().uuidString)")
    defer { try? fm.removeItem(at: root) }
    let pack = root.appendingPathComponent("Pack"), blocks = pack.appendingPathComponent("blocks")
    try? fm.createDirectory(at: blocks, withIntermediateDirectories: true)
    let folder = PackFolder(url: pack)
    func png(_ w: Int, _ h: Int, _ paint: (CGContext) -> Void = { $0.setFillColor(CGColor(red: 1, green: 0, blue: 0, alpha: 1)); $0.fill(CGRect(x: 0, y: 0, width: 4096, height: 4096)) }) -> Data {
        let c = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        paint(c)
        return NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
    }
    func put(_ name: String, _ data: Data) { try? data.write(to: blocks.appendingPathComponent(name)) }
    func picture(_ name: String, sharp: Bool = true) -> ([UInt8]?, [PackProblem]) {
        var p: [PackProblem] = []; let out = folder.picture("blocks/\(name)", side: 128, sharp: sharp, &p); return (out, p)
    }
    func refused(_ name: String, _ words: String) {
        let (out, p) = picture(name)
        check(out == nil && p.count == 1 && p[0].what.contains(words), "\(name): \(out == nil ? "refused" : "taken"), it said \(p.map(\.text))")
    }
    // Black and white by turns, 16 by 16: every point becomes 8 by 8 clean ones.
    put("small.png", png(16, 16) { c in for y in 0..<16 { for x in 0..<16 { c.setFillColor(CGColor(gray: (x + y) % 2 == 0 ? 1 : 0, alpha: 1)); c.fill(CGRect(x: x, y: y, width: 1, height: 1)) } } })
    let (small, trouble) = picture("small.png"), (soft, _) = picture("small.png", sharp: false)
    check(trouble.isEmpty && small.map { Set(stride(from: 0, to: $0.count, by: 4).map { i in small![i] }) == [0, 255] } == true, "16 by 16 must stay sharp")
    check(soft.map { Set(stride(from: 0, to: $0.count, by: 4).map { i in soft![i] }).count > 8 } == true, "and soft if the pack says so")
    put("big.png", png(512, 512)); check(picture("big.png").0?.count == 128 * 128 * 4, "a bigger picture is brought to 128")
    check(picture("nothing-there.png").0 == nil && picture("nothing-there.png").1.isEmpty, "a missing picture is not a mistake")
    put("wide.png", png(64, 32)); refused("wide.png", "square")
    put("huge.png", png(1100, 1100)); refused("huge.png", "at most 1024")
    // A little file that says it is 60000 by 60000: nothing may be unpacked.
    var liar = png(8, 8); for (i, b) in [0, 0, 0xEA, 0x60, 0, 0, 0xEA, 0x60].enumerated() { liar[16 + i] = UInt8(b) }
    put("bomb.png", liar); refused("bomb.png", "too big")
    var wrong = png(8, 8); wrong[19] = 16; wrong[23] = 16; put("wrong-size.png", wrong); refused("wrong-size.png", "damaged")
    put("text.png", Data("hello".utf8)); refused("text.png", "not a PNG")
    put("half.png", png(64, 64).prefix(40)); refused("half.png", "damaged")
    // A picture is saved from the front to the back, and somebody may look in the middle of it.
    let busy = png(64, 64) { c in for y in 0..<64 { for x in 0..<64 { c.setFillColor(CGColor(red: CGFloat((x * 37 + y * 91) % 101) / 100, green: CGFloat((x * 13 + y * 57) % 89) / 88, blue: 0.4, alpha: 1)); c.fill(CGRect(x: x, y: y, width: 1, height: 1)) } } }
    for part in [0.05, 0.3, 0.6, 0.95, 0.999] { put("cut.png", busy.prefix(Int(Double(busy.count) * part))); refused("cut.png", "damaged") }
    put("busy.png", busy); let whole = picture("busy.png").0
    check(whole != nil, "a whole picture must be taken")
    var dice: UInt32 = 5, wrongly = 0
    for _ in 0..<200 {
        dice = dice &* 1664525 &+ 1013904223
        var hit = busy; hit[33 + Int(dice >> 8) % (busy.count - 33)] ^= UInt8(1 << (dice & 7))
        put("hit.png", hit); let (out, _) = picture("hit.png"); if let out, out != whole { wrongly += 1 }
    }
    check(wrongly == 0, "\(wrongly) of 200 pictures with one wrong bit were taken, and look different")
    // See-through: what is behind shows, and not black.
    put("glass.png", png(32, 32) { $0.clear(CGRect(x: 0, y: 0, width: 32, height: 32)) })
    var q: [PackProblem] = []
    check(folder.picture("blocks/glass.png", side: 8, sharp: true, behind: { SIMD3(10, 200, 30) }, &q).map { Array($0.prefix(4)) } == [10, 200, 30, 255], "a see-through picture must show what is behind it")
    put("other.png", NSBitmapImageRep(data: png(16, 16))!.representation(using: .jpeg, properties: [:])!); refused("other.png", "not a PNG")
    put("zero.png", Data()); refused("zero.png", "not a PNG")
    put("fat.png", Data(count: PackFolder.mostPictureBytes + 1)); refused("fat.png", "too big")
    // Nothing leads out of the folder.
    try? Data("secret".utf8).write(to: root.appendingPathComponent("secret.txt"))
    try? fm.createSymbolicLink(at: blocks.appendingPathComponent("link.png"), withDestinationURL: root.appendingPathComponent("secret.txt")); refused("link.png", "link")
    try? fm.createSymbolicLink(at: pack.appendingPathComponent("items"), withDestinationURL: root)
    var p: [PackProblem] = []
    check(folder.bytes("items/secret.txt", most: 100, &p) == nil && p.first?.what.contains("link") == true, "a folder that is a link must not be followed, it said \(p.map(\.text))")
    for name in ["../secret.txt", "blocks/../../secret.txt", "/etc/hosts", "blocks//small.png", "", ".", "a/b/c/d"] { p = []; check(folder.bytes(name, most: 1000, &p) == nil, "\"\(name)\" must not be opened") }
    // Nor is the pack itself a link that somebody put in its place.
    try? fm.createSymbolicLink(at: root.appendingPathComponent("Lured"), withDestinationURL: pack); p = []
    check(PackFolder(url: root.appendingPathComponent("Lured")).bytes("blocks/small.png", most: 9999, &p) == nil && folder.bytes("blocks/small.png", most: 9999, &p) != nil, "a pack that is a link must not be followed")
    // Two pictures change places, and one comes with the time of the old one.
    let marked = folder.mark(["blocks/small.png", "blocks/big.png"])
    try? fm.moveItem(at: blocks.appendingPathComponent("small.png"), to: blocks.appendingPathComponent("x")); try? fm.moveItem(at: blocks.appendingPathComponent("big.png"), to: blocks.appendingPathComponent("small.png")); try? fm.moveItem(at: blocks.appendingPathComponent("x"), to: blocks.appendingPathComponent("big.png"))
    check(folder.mark(["blocks/small.png", "blocks/big.png"]) != marked, "two pictures that change places must be noticed")
    let old = folder.mark(["blocks/big.png"]), h = open(blocks.appendingPathComponent("big.png").path, O_WRONLY | O_APPEND)
    var was = stat(); fstat(h, &was)
    _ = write(h, "x", 1); futimens(h, [was.st_atimespec, was.st_mtimespec])          // to the last bit the same time
    var now = stat(); fstat(h, &now); close(h)
    check(now.st_mtimespec.tv_nsec == was.st_mtimespec.tv_nsec && now.st_size == was.st_size + 1, "the time of a file could not be put back")
    check(folder.mark(["blocks/big.png"]) != old, "another size must be noticed, whatever time the file says")
    try? fm.createDirectory(at: blocks.appendingPathComponent("folder.png"), withIntermediateDirectories: true); refused("folder.png", "not a file")
    // A pipe with nobody at the other end: reading it would wait for ever.
    mkfifo(blocks.appendingPathComponent("pipe.png").path, 0o600)
    let before = Date(); refused("pipe.png", "not a file"); check(Date().timeIntervalSince(before) < 1, "a pipe must not stop the game")
    var trees = Look.plain; trees.leaves = 2; trees.bunches = 0.25
    check(trees.table()[Look.treesAt].x == 2 && trees.table()[Look.treesAt].y == 0.25, "the trees are somewhere else in the table")
    var black = Look.plain
    for i in 0..<3 { black.sky[i].strength = 0; black.sun[i].strength = 0; black.bounce[i].strength = 0 }
    for row in black.table()[3...5] { check(simd_dot(SIMD3(row.x, row.y, row.z), SIMD3(0.2126, 0.7152, 0.0722)) >= Look.darkest * 0.99, "a pack must not make the night black") }
    for look in Packs.all.compactMap(\.look) { for i in 3...5 { let l = look.sky[i - 3].light; check(simd_dot(SIMD3(l.x, l.y, l.z), SIMD3(0.2126, 0.7152, 0.0722)) > Look.darkest, "\(look.id) is darker than the limit by itself") } }
    check(Set(Packs.all.prefix(3).map { "\($0.look!.leaves) \($0.look!.otherTreesShare)" }).count == 3, "each pack has trees of its own")

    // ---- the game's own four, and a copy of each ----
    check(Packs.all.prefix(4).map(\.id) == Packs.builtIn, "the four packs are missing, there are \(Packs.all.map(\.id))")
    for pack in Packs.all.prefix(4) {
        check(pack.problems.isEmpty, "\(pack.id): \(pack.problems.map(\.text))")
        check(pack.info.name.count > 3 && pack.info.by == "Blockfall", "\(pack.id) must have a name, it has \(pack.info.name)")
        var p: [PackProblem] = []
        for file in PackPictures.files { _ = pack.folder.picture(file, side: 16, sharp: false, &p) }
        check(p.isEmpty, "\(pack.id): \(p.map(\.text))")
    }
    let looks = Packs.all.prefix(3).compactMap(\.look)
    check(looks.count == 3 && Set(looks.map { $0.haze.x }).count == 3, "each of the three has light of its own")
    guard ProcessInfo.processInfo.environment["BF_OWN_PACKS"] != nil else { print("FAIL: a test needs BF_OWN_PACKS, so that it never touches anybody's packs"); return false }
    for pack in Packs.all.prefix(4) {
        do {
            let mine = try Packs.copy(pack, named: " ../My / \u{7}\(pack.info.name) ")
            check(mine.folder.url.deletingLastPathComponent().resolvingSymlinksInPath().path == Packs.ownHome.resolvingSymlinksInPath().path && !mine.folder.url.lastPathComponent.contains("  "), "a name must not lead out of the folder, it went to \(mine.folder.url.path)")
            check(mine.problems.isEmpty, "a fresh copy must read without a word: \(mine.problems.map(\.text))")
            check(mine.info.from == Packs.builtIn.firstIndex(of: pack.id) && mine.movement == pack.movement && mine.stuff == pack.stuff, "the copy must be like \(pack.info.name)")
            let read = (try? String(contentsOf: mine.folder.url.appendingPathComponent("READ ME.txt"), encoding: .utf8)) ?? ""
            for word in ["grass-top.png", "bounce", "sunlight", "starts from", "light blue"] { check(read.contains(word), "READ ME.txt must explain \(word)") }
            // A colour for one trade and one animal, and the others stay as always.
            try Data("[guard]\nshirt: light blue\nhat or sign: as always\n[mason]\nshirt: plaid\n".utf8).write(to: mine.folder.url.appendingPathComponent("people.txt"))
            try Data("[stag]\nfur: #102030\n".utf8).write(to: mine.folder.url.appendingPathComponent("animals.txt"))
            let painted = Pack(id: mine.id, folder: mine.folder.url, builtIn: Array(Packs.all.prefix(4)))
            check(painted.stuff.chosen.count == 2 && painted.stuff.chosen[7 * 16 + 1] != nil && painted.stuff.chosen[110 * 16] != nil && painted.problems.count == 1, "two colours were chosen and one line is wrong: \(painted.stuff.chosen), \(painted.problems.map(\.text))")
            try fm.removeItem(at: mine.folder.url.appendingPathComponent("people.txt")); try fm.removeItem(at: mine.folder.url.appendingPathComponent("animals.txt"))
            // One mistake: only that line falls back, and it says so.
            let file = mine.folder.url.appendingPathComponent("movement.txt")
            try Data("bounce: boing\nlean: 200%\n".utf8).write(to: file)
            let again = Pack(id: mine.id, folder: mine.folder.url, builtIn: Array(Packs.all.prefix(4)))
            check(again.movement.bounce == pack.movement.bounce && again.movement.lean == 2 && again.problems.count == 1 && again.problems[0].line == 1, "a mistake falls back to \(pack.info.name): \(again.movement), \(again.problems.map(\.text))")
            let was = Packs.mark(mine.folder); try Data("bounce: 50%".utf8).write(to: file); check(Packs.mark(mine.folder) != was, "the game must notice that a file was saved")
            try fm.removeItem(at: file)
            check(Pack(id: mine.id, folder: mine.folder.url, builtIn: Array(Packs.all.prefix(4))).movement == pack.movement, "without its file it moves like \(pack.info.name)")
            try Data("pictures a second: 2".utf8).write(to: file)
            check(Pack(id: mine.id, folder: mine.folder.url, builtIn: Array(Packs.all.prefix(4))).movement.pictures == 6, "fewer than six pictures a second would be like a flicker")
            // A copy of a copy is the same folder once more: what somebody took away stays away, and what they added comes along.
            for n in 2...PackPictures.mostVariants { try? fm.removeItem(at: mine.folder.url.appendingPathComponent("blocks/grass-top-\(n).png")) }
            try png(8, 8).write(to: mine.folder.url.appendingPathComponent("blocks/grass-top.png"))
            try Data("# my notes\nlean: 20%\n".utf8).write(to: file); try Data("hello".utf8).write(to: mine.folder.url.appendingPathComponent("notes by alex.txt"))
            let again2 = try Packs.copy(mine, named: "Copy of it")
            func names(_ p: Pack) -> [String] { ["", "blocks"].flatMap { (try? fm.contentsOfDirectory(atPath: p.folder.url.appendingPathComponent($0).path)) ?? [] }.sorted() }
            check(names(again2) == names(mine), "a copy must have the same files: more \(Set(names(again2)).subtracting(names(mine)).sorted().prefix(4)), fewer \(Set(names(mine)).subtracting(names(again2)).sorted().prefix(4))")
            check((try? Data(contentsOf: again2.folder.url.appendingPathComponent("movement.txt"))) == (try? Data(contentsOf: file)) && again2.info.name == "Copy of it" && again2.movement == Pack(id: mine.id, folder: mine.folder.url, builtIn: Array(Packs.all.prefix(4))).movement, "and the same words, under its own name")
            try fm.removeItem(at: again2.folder.url)
            let twin = try Packs.copy(pack, named: mine.folder.url.lastPathComponent)
            check(twin.id != mine.id, "a second copy must not replace the first")
            for done in [mine, twin] { try fm.removeItem(at: done.folder.url) }
        } catch { check(false, "copying \(pack.info.name): \(error)") }
    }
    // ---- the list, and what stays in memory ----
    func visible() -> [String] { ((try? fm.contentsOfDirectory(atPath: Packs.ownHome.path)) ?? []).filter { !$0.hasPrefix(".") } }
    do {
        // While a copy is made nobody sees half of it, and if it can't be finished nothing stays.
        struct Full: Error {}
        var seen: [String]?
        Packs.halfway = { seen = visible(); throw Full() }
        do { _ = try Packs.copy(Packs.all[0], named: "Half"); check(false, "a copy that fails must say so") } catch { check(error is Full, "a copy failed for another reason: \(error)") }
        Packs.halfway = nil
        check(seen == [] && visible().isEmpty, "half a pack was there to see: \(seen ?? ["the copy never came so far"]), and \(visible()) stayed")
        // The forty-first.
        for i in 0..<Packs.mostOwn { try fm.createDirectory(at: Packs.ownHome.appendingPathComponent("P\(i)"), withIntermediateDirectories: true) }
        do { _ = try Packs.copy(Packs.all[0], named: "One more"); check(false, "a pack too many must be refused") }
        catch { check(error.localizedDescription.contains("\(Packs.mostOwn) packs") && visible().count == Packs.mostOwn, "it said \(error.localizedDescription), and there are \(visible().count)") }
        // Opening the menu reads nothing while somebody waits.
        let before = Packs.all.map(\.id)
        for i in 0..<Packs.mostOwn { try Data("name: Pack number \(i)\n".utf8).write(to: Packs.ownHome.appendingPathComponent("P\(i)/pack.txt")) }
        var told = 0
        Packs.onListChanged = { told += 1 }
        Packs.lookAgain(); Packs.onListChanged?(); told = 0
        for i in 0..<20 { try fm.removeItem(at: Packs.ownHome.appendingPathComponent("P\(i)")) }
        let full = Packs.all.map(\.id)
        Packs.refresh()
        check(full.count == Packs.mostOwn + 4 && Packs.all.map(\.id) == full, "the list was read at once, while the menu waits (there were \(before.count) and \(full.count))")
        let end = Date(timeIntervalSinceNow: 30)
        while told == 0, Date() < end { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
        check(told == 1 && Packs.all.count == 24 && Packs.all.last?.info.name == "Pack number 39", "a moment later the new list is there: \(Packs.all.count), \(Packs.all.last?.info.name ?? "")")
        Packs.onListChanged = nil
        for n in visible() { try fm.removeItem(at: Packs.ownHome.appendingPathComponent(n)) }
        Packs.lookAgain()
        check(Packs.all.count == 4, "every pack was thrown away")
    } catch { check(false, "the list: \(error)") }
    if let device = MTLCreateSystemDefaultDevice() {
        do {
            func load(_ p: Pack) -> PackPictures { let whole = Pack(id: p.id, folder: p.folder.url, builtIn: Array(Packs.all.prefix(4))); let read = Packs.read(device, whole); Packs.put(whole, read); return read.pictures }
            // Only the name and where it starts from: everything comes from there.
            let honey = Packs.all[1]
            let bare = try Packs.copy(honey, named: "Bare")
            for part in try fm.contentsOfDirectory(atPath: bare.folder.url.path) where part != "pack.txt" { try fm.removeItem(at: bare.folder.url.appendingPathComponent(part)) }
            Packs.put(honey, Packs.read(device, honey))
            let a = load(bare), b = Packs.pictures[honey.id]!
            check(a.count == b.count && a.colour(of: 2, .top) == b.colour(of: 2, .top) && a.colour(of: 2, .top) != nil, "what is not in a pack comes from \(honey.info.name): \(a.count) pictures against \(b.count)")
            // See-through earth shows the earth of the pack below.
            try fm.createDirectory(at: bare.folder.url.appendingPathComponent("blocks"), withIntermediateDirectories: true)
            try png(32, 32) { $0.clear(CGRect(x: 0, y: 0, width: 32, height: 32)) }.write(to: bare.folder.url.appendingPathComponent("blocks/dirt.png"))
            let clear = load(bare).colour(of: 2, .top) ?? .zero
            check(simd_distance(clear, b.colour(of: 2, .top)!) < 0.06, "see-through earth became \(clear), and below it is \(b.colour(of: 2, .top)!)")
            // Thrown away, and made once more under the same name.
            try fm.removeItem(at: bare.folder.url); Packs.lookAgain()
            check(Packs.pictures[bare.id] == nil && Packs.problems[bare.id] == nil, "the pictures of a pack that is gone are still there")
            let first = try Packs.copy(honey, named: "Same"); _ = load(first)
            try fm.removeItem(at: first.folder.url)
            let second = try Packs.copy(honey, named: "Same")
            check(second.id == first.id && Packs.pictures[second.id] == nil, "a new pack shows the pictures of the one that had its name before")
            try fm.removeItem(at: second.folder.url); Packs.lookAgain()
            // The fattest packs there can be, one after the other.
            var fat: [Pack] = [], most = 0, one = 0
            for i in 0..<5 {
                let p = try Packs.copy(honey, named: "Fat \(i)")
                let dot = png(4, 4)
                for f in PackPictures.files { try dot.write(to: p.folder.url.appendingPathComponent(f)) }
                fat.append(p)
            }
            for p in fat { one = max(one, load(p).bytes); most = max(most, Packs.pictures.values.reduce(0) { $0 + $1.bytes }) }
            print("PACKTEST the fattest pack takes \(one >> 20) MB, all that are kept \(most >> 20) MB, the limit is \(Packs.mostBytes >> 20) MB")
            check(one > 20 << 20 && one <= PackPictures.mostBytes, "one pack takes \(one >> 20) MB")
            check(most + one <= Packs.mostBytes, "with the next one being read there are \((most + one) >> 20) MB, the limit is \(Packs.mostBytes >> 20)")
            check(Packs.pictures[fat[4].id] != nil && Packs.pictures[fat[0].id] == nil, "the newest stays and the oldest goes")
            // The one that is painted is most often also the one that is chosen, and the next one has to stay as well.
            Packs.shown = [fat[4].id, fat[4].id]; _ = load(fat[3])
            check(Packs.pictures[fat[3].id] != nil && Packs.pictures[fat[4].id] != nil, "a pack was dropped right after reading it")
            Packs.shown = [fat[3].id, fat[2].id]; _ = load(fat[2]); let three = Packs.pictures.values.reduce(0) { $0 + $1.bytes }
            check(Packs.pictures[fat[3].id] != nil && Packs.pictures[fat[2].id] != nil && three + one <= Packs.mostBytes, "the painted pack and the chosen one stay, and there is room for the next: \(three >> 20) MB")
            Packs.shown = []; _ = load(fat[4])
            // Words and pictures of a loaded pack stay together when the list is read again.
            let loaded = Packs.with(fat[4].id)!
            try Data("lean: 300%".utf8).write(to: loaded.folder.url.appendingPathComponent("movement.txt")); Packs.lookAgain()
            check(Packs.with(loaded.id)?.mark == loaded.mark && Packs.with(loaded.id)?.movement == loaded.movement, "the list must not give a loaded pack new words without new pictures")
            // The system is short of memory.
            Packs.lighten(keeping: fat[4].id)
            check(Packs.pictures.keys.sorted() == [fat[4].id] && Packs.nextToRead() == nil, "after a warning only the pack on the screen stays, there are \(Packs.pictures.keys.sorted())")
            // Short of memory or not, what was just read stays, or it would be read again for every picture.
            _ = load(fat[1]); check(Packs.pictures[fat[1].id] != nil, "short of memory, a pack was dropped right after reading it")
            for p in fat { try fm.removeItem(at: p.folder.url) }
            Packs.shown = []; Packs.lookAgain()
        } catch { check(false, "what stays in memory: \(error)") }
    }
    check(((try? fm.contentsOfDirectory(atPath: Packs.ownHome.path)) ?? []).allSatisfy { !$0.hasPrefix(".making") }, "nothing half made may stay behind")
    print(ok ? "PACKTEST OK, \(count) checks" : "PACKTEST FAIL")
    return ok
}

/// Plays "Make My Own" through as a child would: copy, paint, look, break it, read what the game says, repair it.
///   BF_OWN_PACKS=<folder> Blockfall --packplay [folder for pictures]
func runPackPlay(folder: String?) -> Bool {
    guard ProcessInfo.processInfo.environment["BF_OWN_PACKS"] != nil else { print("FAIL: this needs BF_OWN_PACKS, so that it never touches anybody's packs"); return false }
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var ok = true
    func check(_ yes: Bool, _ what: @autoclosure () -> String) { if !yes { print("FAIL \(what())"); ok = false } }
    func paint(_ url: URL, _ c: (UInt8, UInt8, UInt8)) throws {
        var b = [UInt8](repeating: 255, count: 64 * 64 * 4)
        for i in 0..<64 * 64 { let spot = (i % 64 / 16 + i / 64 / 16) % 2 == 0; (b[i * 4], b[i * 4 + 1], b[i * 4 + 2]) = spot ? c : (c.0 / 2, c.1 / 2, c.2 / 2) }
        let image = CGImage(width: 64, height: 64, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: 256, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: CGDataProvider(data: Data(b) as CFData)!, decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
        guard writeCGImagePNG(image, to: url.path) else { throw CocoaError(.fileWriteUnknown) }
    }
    var view = lookViews[0]; view.pitch = -0.75
    let stage = Stage(device, view)
    defer { stage.close() }
    for start in Packs.all.filter({ !$0.isOwn }) {
        do {
            stage.renderer.look = start.look
            guard stage.settle(5) else { print("FAIL: never finished loading"); return false }
            stage.renderer.stoppedAt = 20
            func picture(_ name: String) -> SIMD3<Float> {           // the mean colour of what is on the screen
                for _ in 0..<3 { stage.frame() }
                guard let t = stage.frame(picture: true)?.picture, let image = cgImageFromTexture(t) else { return .zero }
                if let folder { try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true); _ = writeCGImagePNG(image, to: "\(folder)/\(start.id)-\(name).png") }
                var raw = [UInt8](repeating: 0, count: t.width * t.height * 4), sum = SIMD3<Float>.zero, many: Float = 0
                t.getBytes(&raw, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
                for i in stride(from: 0, to: raw.count, by: 4 * 37) { sum += SIMD3(Float(raw[i + 2]), Float(raw[i + 1]), Float(raw[i])) / 255; many += 1 }
                return sum / many
            }
            /// Goes on playing until the game noticed the change by itself.
            func wait(_ what: String) {
                let id = Look.id(of: stage.renderer.look), before = Packs.pictures[id]
                let end = CACurrentMediaTime() + 90
                var noticed: Bool { Packs.pictures[id] !== before }
                while !noticed, CACurrentMediaTime() < end { stage.frame(); usleep(20_000) }
                check(noticed, "\(start.info.name): the game never noticed that \(what)")
            }
            func told() -> [String] { (Packs.problems[Look.id(of: stage.renderer.look)] ?? []).map(\.text) }

            let mine = try Packs.copy(start, named: "Alex's \(start.info.name)"), grass = mine.folder.url.appendingPathComponent("blocks/grass-top.png")
            stage.renderer.look = mine.look
            let copied = picture("1-copied")
            let asked = Packs.asked; stage.frame()
            check(Packs.asked - asked < 40, "\(start.info.name): one picture looked up its pack \(Packs.asked - asked) times")
            check(Look.id(of: stage.renderer.look) == mine.id, "the copy must be on"); check(told().isEmpty, "a fresh copy has nothing wrong: \(told())")
            check(FileManager.default.fileExists(atPath: grass.path), "\(start.info.name): the copy has no grass to paint on")
            let good = try Data(contentsOf: grass)
            for n in 2...PackPictures.mostVariants { try? FileManager.default.removeItem(at: mine.folder.url.appendingPathComponent("blocks/grass-top-\(n).png")) }
            try paint(grass, (255, 70, 200)); wait("the grass was painted")
            let painted = picture("2-painted")
            check(painted.x > copied.x + 0.05 && painted.y < copied.y - 0.05, "\(start.info.name): painting the grass pink must show, \(copied) became \(painted)")
            try Data("this is not a picture".utf8).write(to: grass); wait("the picture was broken")
            let broken = picture("3-broken")
            check(told().count == 1 && told()[0].contains("grass-top.png"), "the settings must name the broken picture, they say \(told())")
            check(simd_distance(broken, painted) > 0.05 && broken.y > painted.y, "\(start.info.name): a broken picture must fall back to the grass from before, not to \(broken)")
            print("PACKPLAY \(start.info.name), a broken picture: \(told().joined(separator: " / "))")
            try good.write(to: grass); wait("the picture was repaired")
            check(told().isEmpty, "once repaired nothing is wrong any more: \(told())")
            let light = mine.folder.url.appendingPathComponent("light.txt"), words = try String(contentsOf: light, encoding: .utf8)
            try Data(words.replacingOccurrences(of: "oak leaves: #", with: "oak leaves: banana #").utf8).write(to: light); wait("a word was wrong")
            check(told().count == 1 && told()[0].contains("line ") && told()[0].contains("banana"), "the settings must give the line, they say \(told())")
            print("PACKPLAY \(start.info.name), a wrong word: \(told().joined(separator: " / "))")
            try Data(words.utf8).write(to: light); wait("the word was put right")
            let repaired = picture("4-repaired")
            check(told().isEmpty && simd_distance(repaired, copied) < 0.05, "\(start.info.name): repaired it must look like the copy again, \(copied) became \(repaired), \(told())")
            if start.id == "picture-book" {
                func play(_ seconds: Double) { let end = CACurrentMediaTime() + seconds; while CACurrentMediaTime() < end { stage.frame(); usleep(20_000) } }
                // Somebody is saving: the front half of a picture is there already.
                let id = mine.id, before = Packs.pictures[id]
                try good.prefix(good.count * 6 / 10).write(to: grass); play(2.2)
                check(Packs.pictures[id] === before && told().isEmpty, "half a picture was shown or complained about while it is being saved: \(told())")
                try good.write(to: grass); wait("the picture was saved to its end"); check(told().isEmpty, "a saved picture is fine: \(told())")
                try good.prefix(good.count * 6 / 10).write(to: grass); wait("a picture stays half")
                check(told().count == 1 && told()[0].contains("not saved to its end"), "a picture that stays half must be told, it says \(told())")
                try good.write(to: grass); wait("it was repaired")
                // Another kind of trees while the pack is on: crowns, flowers and bushes together, as after switching away and back.
                try Data(words.replacingOccurrences(of: "trees are made of: paper", with: "trees are made of: wool").utf8).write(to: light); wait("the trees are of wool")
                func raw() -> [UInt8] {
                    for _ in 0..<3 { stage.frame() }
                    let t = stage.frame(picture: true)!.picture
                    var b = [UInt8](repeating: 0, count: t.width * t.height * 4)
                    t.getBytes(&b, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
                    return b
                }
                let live = raw()
                stage.renderer.look = start.look; stage.frame(); stage.renderer.look = Packs.with(id)!.look
                let after = raw(), other = stride(from: 0, to: live.count, by: 4).filter { i in (0..<3).contains { abs(Int(live[i + $0]) - Int(after[i + $0])) > 12 } }.count
                check(Double(other) / Double(live.count / 4) < 0.001, "the plants change only after switching: \(other) points are different")
                // The folder is gone while the pack is on, and comes back.
                let away = Packs.ownHome.appendingPathComponent(".away")
                try FileManager.default.moveItem(at: mine.folder.url, to: away)
                var end = CACurrentMediaTime() + 60
                while Look.id(of: stage.renderer.look) == id, CACurrentMediaTime() < end { stage.frame(); usleep(20_000) }
                check(Look.id(of: stage.renderer.look) == start.id, "without its folder the pack it started from must be on, it is \(Look.id(of: stage.renderer.look))")
                let words2 = Packs.told(Look.id(of: stage.renderer.look))
                check(words2.first?.contains("The folder of Alex's Picture Book is gone") == true, "the settings must say where the pack is, they say \(words2)")
                print("PACKPLAY \(start.info.name), the folder is gone: \(words2.joined(separator: " / "))")
                play(1.5)
                try FileManager.default.moveItem(at: away, to: mine.folder.url)
                end = CACurrentMediaTime() + 60
                while Look.id(of: stage.renderer.look) != id, CACurrentMediaTime() < end { stage.frame(); usleep(20_000) }
                check(Look.id(of: stage.renderer.look) == id && Packs.told(id).isEmpty, "when the folder is back the pack is back too, now it is \(Look.id(of: stage.renderer.look)), \(Packs.told(id))")
            }
            stage.renderer.look = start.look; for _ in 0..<3 { stage.frame() }
            try FileManager.default.removeItem(at: mine.folder.url)
            Packs.lookAgain()
            check(Packs.with(mine.id) == nil, "a pack that was thrown away must be gone")
            print("PACKPLAY \(start.info.name): copied, painted, broken, repaired")
        } catch { check(false, "\(start.info.name): \(error)") }
    }
    print(ok ? "PACKPLAY OK" : "PACKPLAY FAIL")
    return ok
}
