import Foundation
import Metal
import simd

/// How everybody moves in a pack (#369), as a few plain numbers. The bones and the actions are the same
/// everywhere, so work, waving and what an arrow hits never change.
struct Movement: Equatable {
    var bounce: Float = 1, stride: Float = 1, arms: Float = 1, bend: Float = 1, lean: Float = 1
    var tilt: Float = 0, squash: Float = 0, softness: Float = 0, idle: Float = 1, pictures: Float = 0

    static let fields: [PackField<Movement>] = {
        func share(_ name: String, _ help: String, _ most: Float, _ at: WritableKeyPath<Movement, Float>) -> PackField<Movement> {
            PackField(name: name, help: help, kind: .percent(0, most), get: { .number($0[keyPath: at]) }, set: { if case .number(let n) = $1 { $0[keyPath: at] = n } })
        }
        return [
            share("bounce", "how high they go up and down when they walk", 4, \.bounce),
            share("step length", "how far the legs reach", 1.5, \.stride),
            share("arm swing", "how far the arms swing", 2, \.arms),
            share("bending", "how much knees and elbows bend, 0% is stiff as a board", 1.3, \.bend),
            share("lean", "how far they lean into a walk", 3, \.lean),
            share("tilt", "how much they rock from side to side with every step", 1, \.tilt),
            share("squash", "how much they squash and stretch, like a ball", 1, \.squash),
            share("softness", "how far arms, head and tail come after the body", 1, \.softness),
            share("breathing", "how much they move while they stand", 3, \.idle),
            // Never between 0 and 6: something that jumps three times a second is hard on the eyes.
            PackField(name: "pictures a second", help: "0 is smooth, 8 looks like a flip book", kind: .number(0, 24, ""), get: { .number($0.pictures) },
                      set: { if case .number(let n) = $1 { $0.pictures = n > 0 ? max(6, n) : 0 } }),
        ]
    }()
}

/// What people and animals are made of in a pack.
struct Stuff: Equatable {
    enum Kind: Int { case clay, felt, paper }
    enum Eyes: Int { case painted, beads, ink }
    var kind = Kind.clay, eyes = Eyes.painted, grain: Float = 0, thread = SIMD3<Float>(242, 230, 199) / 255, width: Float = 1, depth: Float = 1, head: Float = 1
    var outline: Float = 0, edge: Float = 0, colour: Float = 1, pattern: Float = 1, shine: Float = 0
    /// Clothes and fur somebody chose, by who it is and the place in Figure.colour. Empty: everybody as always.
    var chosen: [Int: SIMD3<Float>] = [:]
    static let trades = ["villager", "elder", "builder", "herbalist", "woodcutter", "mason", "blacksmith", "guard"]
    /// By the kind of bf_entity_draw.
    static let animals: [(kind: Int, name: String)] = [(0, "hopper"), (1, "long neck"), (3, "ram"), (8, "chick"), (10, "stag"), (12, "bear")]

    /// Puts the chosen colours over the usual ones.
    func dress(_ f: inout Figure, trade: Int) { if !chosen.isEmpty { for slot in [1, 2, 5, 6] { if let c = chosen[trade * 16 + slot] { f.paint([slot: c]) } } } }
    func dress(_ f: inout Figure, animal: UInt32) { if !chosen.isEmpty { for slot in [0, 1, 4, 5, 10] { if let c = chosen[(Int(animal) + 100) * 16 + slot] { f.paint([slot: c]) } } } }

    private static func choose(_ section: String, _ name: String, _ help: String, _ key: Int) -> PackField<Stuff> {
        PackField(section: section, name: name, help: help, kind: .maybeColour, get: { $0.chosen[key].map { .colour($0) } ?? .choice(0) },
                  set: { if case .colour(let c) = $1 { $0.chosen[key] = c } else { $0.chosen[key] = nil } })
    }
    /// animals.txt
    static let animalFields: [PackField<Stuff>] = animals.flatMap { a -> [PackField<Stuff>] in
        let id = (a.kind + 100) * 16
        var all = [choose(a.name, a.name == "chick" ? "feathers" : "fur", "the main colour", id + (a.kind == 3 ? 4 : 0)), choose(a.name, "light parts", "belly, muzzle or inside of the ears", id + 1)]
        if a.kind == 3 { all.append(choose(a.name, "face and legs", "where there is no wool", id)) }
        if a.kind == 1 || a.kind == 10 { all.append(choose(a.name, "spots", "the pattern on its coat", id + 10)) }
        if a.kind == 3 || a.kind == 10 { all.append(choose(a.name, "horns", "what it carries on its head", id + 5)) }
        if a.kind == 10 { all.append(choose(a.name, "buds", "at the ends of its antlers", id + 4)) }
        return all
    }

    static let fields: [PackField<Stuff>] = [
        PackField(name: "made of", help: "what everybody is made of", kind: .choice(["clay", "felt", "paper"]), get: { .choice($0.kind.rawValue) }, set: { if case .choice(let i) = $1 { $0.kind = Kind(rawValue: i) ?? .clay } }),
        PackField(name: "eyes", help: "painted eyes, shiny beads, or drops of ink", kind: .choice(["painted", "beads", "ink"]), get: { .choice($0.eyes.rawValue) }, set: { if case .choice(let i) = $1 { $0.eyes = Eyes(rawValue: i) ?? .painted } }),
        PackField(name: "grain", help: "how much you see of it: fibres of felt, or the grain of paper", kind: .percent(0, 1), get: { .number($0.grain) }, set: { if case .number(let n) = $1 { $0.grain = n } }),
        PackField(name: "thread", help: "the colour of stitches in felt, and of the cut edge of paper", kind: .colour, get: { .colour($0.thread) }, set: { if case .colour(let c) = $1 { $0.thread = c } }),
        PackField(name: "ink outline", help: "a line of ink around everybody, thicker and thinner by hand", kind: .percent(0, 1), get: { .number($0.outline) }, set: { if case .number(let n) = $1 { $0.outline = n } }),
        PackField(name: "cut edge", help: "a white edge of torn paper around everybody", kind: .percent(0, 1), get: { .number($0.edge) }, set: { if case .number(let n) = $1 { $0.edge = n } }),
        PackField(name: "colour strength", help: "how strong the colours of clothes and fur are", kind: .percent(0, 1.6), get: { .number($0.colour) }, set: { if case .number(let n) = $1 { $0.colour = n } }),
        PackField(name: "pattern size", help: "how big stripes, dots and checks are", kind: .percent(0.5, 2.5), get: { .number($0.pattern) }, set: { if case .number(let n) = $1 { $0.pattern = n } }),
        PackField(name: "shine", help: "a clean light on hair and shoes", kind: .percent(0, 1), get: { .number($0.shine) }, set: { if case .number(let n) = $1 { $0.shine = n } }),
        PackField(name: "body width", help: "narrow or wide", kind: .percent(0.8, 1.25), get: { .number($0.width) }, set: { if case .number(let n) = $1 { $0.width = n } }),
        PackField(name: "body depth", help: "from the front to the back, small is flat", kind: .percent(0.55, 1.2), get: { .number($0.depth) }, set: { if case .number(let n) = $1 { $0.depth = n } }),
        PackField(name: "head size", help: "the head, against the body", kind: .percent(0.85, 1.2), get: { .number($0.head) }, set: { if case .number(let n) = $1 { $0.head = n } }),
    ] + trades.enumerated().flatMap { i, t in
        [choose(t, "shirt", "shirt or robe", i * 16 + 1), choose(t, "trousers", "trousers", i * 16 + 2), choose(t, "apron or vest", "what is worn over the shirt", i * 16 + 5), choose(t, "hat or sign", "the hat, the flower in the hair or the sign on the chest", i * 16 + 6)]
    }
}

/// pack.txt
struct PackInfo: Equatable {
    static let format: Float = 1
    var name = "My pack", by = "", from = 0, sharp = true, version = PackInfo.format
    static let bases = ["fresh morning", "honey light", "picture book", "classic"]      // in the order of Packs.builtIn

    static let fields: [PackField<PackInfo>] = [
        PackField(name: "format", help: "the version of these files, leave it as it is", kind: .number(1, 1000, ""), get: { .number($0.version) }, set: { if case .number(let n) = $1 { $0.version = n } }),
        PackField(name: "name", help: "what the pack is called in the settings", kind: .text(40), get: { .text($0.name) }, set: { if case .text(let t) = $1 { $0.name = t } }),
        PackField(name: "made by", help: "you", kind: .text(40), get: { .text($0.by.isEmpty ? "somebody" : $0.by) }, set: { if case .text(let t) = $1 { $0.by = t } }),
        PackField(name: "starts from", help: "whatever is not in this pack comes from that one", kind: .choice(PackInfo.bases), get: { .choice($0.from) }, set: { if case .choice(let i) = $1 { $0.from = i } }),
        PackField(name: "pixels", help: "small pictures get bigger with clean, sharp points, or soft ones", kind: .choice(["sharp", "soft"]), get: { .choice($0.sharp ? 0 : 1) }, set: { if case .choice(let i) = $1 { $0.sharp = i == 0 } }),
    ]
}

/// One pack as the game uses it.
struct Pack {
    let id: String, folder: PackFolder
    /// Where to look for what is not in the folder: the pack this one started from.
    let below: [(folder: PackFolder, sharp: Bool)]
    var info = PackInfo(), look: Look?, movement = Movement(), stuff = Stuff(), problems: [PackProblem] = []
    /// The look's numbers as the shaders read them.
    let table: [SIMD4<Float>]
    var isOwn: Bool { id.hasPrefix(Packs.ownMark) }
    /// How the files were when they were read, see `Packs.mark`. Only for somebody's own pack.
    let mark: UInt64

    static let texts = ["pack.txt", "light.txt", "people.txt", "animals.txt", "movement.txt"]

    /// Reads the text files. The pictures come later, see `Packs.read`. For the list in the menu the name is enough, the
    /// rest is read when somebody chooses the pack.
    init(id: String, folder: URL, builtIn: [Pack] = [], onlyName: Bool = false) {
        let place = PackFolder(url: folder)
        var trouble: [PackProblem] = []
        func read<W>(_ file: String, _ fields: [PackField<W>], _ start: W) -> W {
            var whole = start
            guard !onlyName || file == "pack.txt", let data = place.bytes(file, most: PackText.mostBytes, &trouble) else { return whole }
            let lines = PackText.lines(data, file: file, &trouble)
            PackText.read(lines, fields, into: &whole, file: file, &trouble)
            return whole
        }
        self.id = id; self.folder = place
        mark = id.hasPrefix(Packs.ownMark) && !onlyName ? Packs.mark(place) : 0          // before reading: whatever changes meanwhile is read once more
        info = read("pack.txt", PackInfo.fields, PackInfo(name: String(folder.lastPathComponent.prefix(40))))
        if info.version > PackInfo.format { trouble.append(PackProblem(file: "pack.txt", what: "this pack was made for a newer Blockfall. Some of it may be missing here.")) }
        let base = builtIn.indices.contains(info.from) ? builtIn[info.from] : nil
        below = base.map { [($0.folder, $0.info.sharp)] + $0.below } ?? []
        // Classic, as it comes with the game, has light and surfaces of its own that no file can say. A copy of it comes close.
        if id == "classic" { look = nil } else {
            var l = read("light.txt", Look.fields, base == nil ? Look.plain : base!.look ?? Look.likeClassic)
            l.id = id; l.name = info.name
            look = l
        }
        movement = read("movement.txt", Movement.fields, base?.movement ?? Movement())
        stuff = read("animals.txt", Stuff.animalFields, read("people.txt", Stuff.fields, base?.stuff ?? Stuff()))
        table = look?.table() ?? []
        problems = trouble
    }
}

/// What went wrong, in words for a player.
struct PackTrouble: LocalizedError { let errorDescription: String? }

enum Packs {
    static let ownMark = "own/"
    /// The four that come with the game, in folders just like anybody's own.
    static let builtIn = ["fresh-morning", "honey-light", "picture-book", "classic"]
    static let home: URL = ProcessInfo.processInfo.environment["BF_PACKS"].map { URL(fileURLWithPath: $0) }
        ?? (Bundle.main.resourceURL ?? URL(fileURLWithPath: "/")).appendingPathComponent("packs")
    /// Where a player's own packs are. It only appears with the first of them.
    static let ownHome: URL = {
        if let test = ProcessInfo.processInfo.environment["BF_OWN_PACKS"] { return URL(fileURLWithPath: test) }
        #if os(macOS)
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Blockfall Packs")
        #else
        return FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("Packs")
        #endif
    }()
    static let mostOwn = 40

    /// The four that come with the game never change while it runs.
    static let four = builtIn.map { Pack(id: $0, folder: home.appendingPathComponent($0)) }
    /// All there are now, the game's own first. Only touched on the main thread.
    private(set) static var all: [Pack] = four + listed()

    /// The folders a player has, in the order of the alphabet. On any thread.
    private static func folders() -> [URL] {
        let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey]
        let found = (try? FileManager.default.contentsOfDirectory(at: ownHome, includingPropertiesForKeys: Array(keys), options: [.skipsHiddenFiles])) ?? []
        return found.filter { url in let v = try? url.resourceValues(forKeys: keys); return v?.isDirectory == true && v?.isSymbolicLink != true }
            .sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }
    }
    private static func listed() -> [Pack] { folders().prefix(mostOwn).map { Pack(id: ownMark + $0.lastPathComponent, folder: $0, builtIn: four, onlyName: true) } }

    static func with(_ id: String) -> Pack? { asked &+= 1; return all.first { $0.id == id } }
    /// How often somebody looked a pack up. That is not free, so a picture does it a few times and never once per plant.
    private(set) static var asked = 0
    static func of(_ look: Look?) -> Pack { with(Look.id(of: look)) ?? all[0] }

    /// Somebody may have added or taken away a folder. What is known stands there at once, and if it is different after
    /// looking, `onListChanged` is called.
    static func refresh() {
        guard !listing else { return }
        listing = true
        let turn = self.turn
        DispatchQueue.global(qos: .userInitiated).async {
            let found = listed()
            DispatchQueue.main.async {
                listing = false
                // Meanwhile somebody made a pack, so the list is already old.
                if turn == self.turn { take(found) } else { refresh() }
            }
        }
    }
    static var onListChanged: (() -> Void)?
    private static var listing = false, turn = 0
    /// The same at once, for whoever can wait for it.
    static func lookAgain() { turn += 1; take(listed()) }

    private static func take(_ found: [Pack]) {
        let before = all
        // A pack whose pictures are loaded stays as it is, or its words would be newer than its pictures: the renderer
        // notices a change by itself. And what is on the screen stays until the renderer has something else to show.
        var now = found.map { new in pictures[new.id] == nil ? new : before.first { $0.id == new.id } ?? new }
        for p in before where p.isOwn && shown.contains(p.id) && !now.contains(where: { $0.id == p.id }) { now.append(p); missing.insert(p.id) }
        missing.formIntersection(now.map(\.id).filter { id in !found.contains { $0.id == id } })
        all = four + now
        tidy()
        if before.map(\.id) != all.map(\.id) || before.map(\.info.name) != all.map(\.info.name) { onListChanged?() }
    }
    private static var missing: Set<String> = []

    // ---- what stays in memory -----------------------------------------------

    /// The packs on the screen: the one that is painted now, and the one that comes next. Their pictures always stay.
    static var shown: [String] = [] { didSet { if shown != oldValue { tidy() } } }
    /// Packs in the order they were read, the newest first.
    private static var recent: [String] = []
    /// The system is short of memory: only what is on the screen stays, and nothing is read ahead.
    private(set) static var tight = false
    /// What the pictures of all packs take at worst, the one being read right now included. The engine's own limit leaves room for it.
    static let mostBytes = 3 * PackPictures.mostBytes

    /// Lets go of what nobody needs: packs that are gone, and the ones not used for longest when there are too many.
    /// `new` was just read and is not on the screen yet.
    private static func tidy(new: String? = nil) {
        let gone = missing.subtracting(shown)
        if !gone.isEmpty { all.removeAll { gone.contains($0.id) }; missing.subtract(gone); onListChanged?() }
        let there = Set(all.map(\.id)).union(shown)
        for id in Set(pictures.keys).union(problems.keys) where !there.contains(id) { forget(id) }
        let kept = Set(shown + (new.map { [$0] } ?? []))
        var sum = kept.reduce(0) { $0 + (pictures[$1]?.bytes ?? 0) }
        for id in recent where !kept.contains(id) {
            guard let p = pictures[id] else { continue }
            sum += p.bytes
            if tight || sum > mostBytes - PackPictures.mostBytes { pictures[id] = nil; sum -= p.bytes }
        }
        recent.removeAll { pictures[$0] == nil }
    }
    private static func forget(_ id: String) { pictures[id] = nil; problems[id] = nil; recent.removeAll { $0 == id } }

    static func lighten(keeping id: String) {
        tight = true
        if !shown.contains(id) { shown.append(id) }
        tidy()
    }
    /// The next of the game's own packs to read while somebody is in the menu. Each one only once, or two that don't fit
    /// together would take turns for ever.
    static func nextToRead() -> Pack? {
        guard !tight, let p = four.first(where: { pictures[$0.id] == nil && !ahead.contains($0.id) }) else { return nil }
        ahead.insert(p.id)
        return p
    }
    private static var ahead: Set<String> = []

    /// What was wrong with a pack when it was last read.
    private(set) static var problems: [String: [PackProblem]] = [:]
    /// A pack whose folder vanished while it was on, and the one that is on instead.
    static var gone: (id: String, name: String, base: String)?
    /// What the settings say under the packs, for the one that is on.
    static func told(_ id: String) -> [String] {
        var all = (problems[id] ?? []).map(\.text)
        if let gone, gone.base == id {
            all.insert("The folder of \(gone.name) is gone, so you see \(with(id)?.info.name ?? "another pack"), which it started from. Put the folder back and it comes back too.", at: 0)
        }
        return all.count > 4 ? all.prefix(4) + ["And \(all.count - 4) more."] : all
    }

    /// Puts in what was read, text and pictures together.
    static func put(_ pack: Pack, _ read: (pictures: PackPictures, problems: [PackProblem])) {
        if let i = all.firstIndex(where: { $0.id == pack.id }) { all[i] = pack }
        pictures[pack.id] = read.pictures
        recent = [pack.id] + recent.filter { $0 != pack.id }
        problems[pack.id] = pack.problems + read.problems
        tidy(new: pack.id)
    }
    /// Changes when somebody saves a file of the pack, adds one or takes one away. On any thread.
    static func mark(_ folder: PackFolder) -> UInt64 { folder.mark(Pack.texts + PackPictures.files) }

    /// The pictures of each pack, once somebody needed them. Only touched on the main thread.
    static var pictures: [String: PackPictures] = [:]
    /// For measuring: the land as it was drawn before there were pictures.
    static var withoutPictures = false
    /// Reads and unpacks them, on any thread.
    static func read(_ device: MTLDevice, _ pack: Pack) -> (pictures: PackPictures, problems: [PackProblem]) {
        if pack.look == nil { return (.none(device), []) }          // Classic paints with formulas, its pictures are only for copies
        var problems: [PackProblem] = []
        let made = PackPictures(device, [(pack.folder, pack.info.sharp)] + pack.below, &problems)
        for p in pack.problems + problems { NSLog("Blockfall: pack %@, %@", pack.id, p.text) }
        return (made ?? .none(device), problems)
    }

    // ---- a pack of one's own ----------------------------------------------

    /// Copies a pack under a new name, with every file and an explanation, ready to be changed.
    static func copy(_ pack: Pack, named wanted: String) throws -> Pack {
        let fm = FileManager.default
        var name = String(wanted.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) && !"/:\\".unicodeScalars.contains($0) }.map(Character.init))
            .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        while name.hasPrefix(".") { name.removeFirst() }
        name = String(name.prefix(40)); if name.isEmpty { name = "My Pack" }
        try fm.createDirectory(at: ownHome, withIntermediateDirectories: true)
        guard folders().count < mostOwn else { throw PackTrouble(errorDescription: "You have \(mostOwn) packs, and more don't fit in the list. Take one out of the folder first, then it works.") }
        var folder = ownHome.appendingPathComponent(name), n = 2
        while fm.fileExists(atPath: folder.path) { folder = ownHome.appendingPathComponent("\(name) \(n)"); n += 1 }
        // Everything is put together beside it and then moved, so there is never half a pack.
        let draft = ownHome.appendingPathComponent(".making-\(UUID().uuidString)")
        do {
            try write(pack, named: folder.lastPathComponent, to: draft)
            try halfway?()
            try fm.moveItem(at: draft, to: folder)
        } catch { try? fm.removeItem(at: draft); throw error }
        let id = ownMark + folder.lastPathComponent
        forget(id)              // there may have been one with this name before
        lookAgain()
        guard let i = all.firstIndex(where: { $0.id == id }) else { throw CocoaError(.fileReadUnknown) }
        all[i] = Pack(id: id, folder: folder, builtIn: four)
        return all[i]
    }
    /// For the tests: called when everything is written and nothing is in its place yet.
    static var halfway: (() throws -> Void)?

    /// The whole folder of a pack, as it is now. Of somebody's own pack every file, also what the game does not know, and
    /// nothing that they took away.
    static func write(_ pack: Pack, named name: String, to folder: URL) throws {
        let blocks = folder.appendingPathComponent("blocks")
        try FileManager.default.createDirectory(at: blocks, withIntermediateDirectories: true)
        var info = pack.info
        info.name = name; info.by = pack.id == name ? pack.info.by : "me"; info.version = PackInfo.format
        if !pack.isOwn { info.from = builtIn.firstIndex(of: pack.id) ?? 0 }
        func put(_ file: String, _ text: String) throws { try Data(text.utf8).write(to: folder.appendingPathComponent(file)) }
        var problems: [PackProblem] = []
        if pack.isOwn {
            for part in ["", "blocks/"] {
                let names = (try? FileManager.default.contentsOfDirectory(atPath: pack.folder.url.appendingPathComponent(part).path)) ?? []
                for file in names.filter({ !$0.hasPrefix(".") }).sorted().prefix(600) {
                    if let data = pack.folder.bytes(part + file, most: PackFolder.mostPictureBytes, &problems) { try data.write(to: folder.appendingPathComponent(part + file)) }
                }
            }
            try put("pack.txt", PackText.write(info, PackInfo.fields, title: name))
            try put("READ ME.txt", readMe)
            return
        }
        try put("pack.txt", PackText.write(info, PackInfo.fields, title: name))
        try put("light.txt", PackText.write(pack.look ?? Look.likeClassic, Look.fields, title: "\(name): light, sky, water and trees"))
        try put("people.txt", PackText.write(pack.stuff, Stuff.fields, title: "\(name): what people and animals are made of"))
        try put("animals.txt", PackText.write(pack.stuff, Stuff.animalFields, title: "\(name): the colours of the animals"))
        try put("movement.txt", PackText.write(pack.movement, Movement.fields, title: "\(name): how everybody moves"))
        try put("READ ME.txt", readMe)
        for file in PackPictures.files {
            if let data = pack.folder.bytes(file, most: PackFolder.mostPictureBytes, &problems) { try data.write(to: folder.appendingPathComponent(file)) }
        }
    }

    /// Written from the tables that read the files, so it is never out of date.
    static var readMe: String {
        """
        YOUR OWN BLOCKFALL PACK

        A pack is a folder of pictures and small text files. It changes how the whole game looks and
        moves. Change something, save it, and the game shows it right away.

        TRY THIS FIRST
          1. Open blocks/grass-top.png in any program that can paint.
          2. Paint on it and save it.
          3. Look at the grass in the game.

        If you make a mistake, nothing breaks. The game takes that one thing from the pack you started
        from and tells you what is wrong, in the settings.

        PICTURES
          Square PNG pictures, from 16 by 16 points up to \(PackFolder.mostPoints) by \(PackFolder.mostPoints). One picture is one side of one block.
          grass-top-2.png, grass-top-3.png and so on are more pictures of the same thing. The game mixes
          them, up to \(PackPictures.mostVariants). Delete them if you want all blocks to be the same.
          Please no fine stripes or checks in black and white: over a whole meadow they hurt the eyes, and
          they can make some people really ill.

        \(PackPictures.blocks.map { "  blocks/\($0.file).png" }.joined(separator: "\n"))

        TEXT FILES
          One thing on every line: a name, a colon and a value. Everything behind a # is only a note.
          Colours are names like light blue, dark green or pale pink, or numbers like #4FA8F5.
          The names are: \(PackColour.names.map(\.0).joined(separator: ", ")).

        """ + PackText.explain(PackInfo.fields, file: "pack.txt") + PackText.explain(Movement.fields, file: "movement.txt")
            + PackText.explain(Stuff.fields, file: "people.txt") + PackText.explain(Stuff.animalFields, file: "animals.txt") + PackText.explain(Look.fields, file: "light.txt")
    }
}
