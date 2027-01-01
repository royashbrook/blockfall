// ============================================================================
// Blockfall - PeopleStudy (#362)
// Headless pictures of people and animals, standing in the real game, in every look.
//   Blockfall --people <folder>      BF_LOOK_LIST=classic,picture-book   only these looks
//                                    BF_PEOPLE_SCENE=near,far            only these scenes
// ============================================================================
import AppKit
import CBlockcore
import simd

private struct Actor {
    var kind: UInt32 = 20, right: Float, ahead: Float, turn: Float = 0, scale: Float = 1
    var colour = SIMD3<Float>(0.48, 0.66, 0.42), grey = false, up: Float = 0
    var part = Cast.Part()
}
private struct Scene { let name: String, view: String, time: Float, eyes: Float, pitch: Float, actors: [Actor] }

private let scenes: [Scene] = {
    let day: Float = 0.36, night: Float = 0.68
    typealias P = Cast.Part
    // The colours the engine gives people in a few towns.
    let towns: [SIMD3<Float>] = [SIMD3(0.48, 0.70, 0.42), SIMD3(0.70, 0.66, 0.36), SIMD3(0.36, 0.62, 0.55), SIMD3(0.82, 0.62, 0.38), SIMD3(0.56, 0.66, 0.82),
                                 SIMD3(0.42, 0.55, 0.36), SIMD3(0.75, 0.52, 0.36), SIMD3(0.58, 0.76, 0.60), SIMD3(0.62, 0.52, 0.72), SIMD3(0.80, 0.72, 0.48)]
    func villager(_ i: Int, _ role: UInt32, _ action: UInt32 = 0, right: Float, ahead: Float, turn: Float = 0, scale: Float? = nil, progress: Float = 0) -> Actor {
        // A little of their own in every colour, as the engine does it.
        let c = towns[i % towns.count] * (0.86 + 0.028 * Float(i % 9)) + SIMD3(0.01, 0.02, 0.013) * Float(i % 5)
        return Actor(right: right, ahead: ahead, turn: turn, scale: scale ?? [1.0, 0.94, 1.08, 0.84, 1.02, 1.12, 0.98][i % 7], colour: c,
                     part: P(role: role, action: action, progress: progress, walks: action == 2))
    }
    func line(_ people: [(Int, UInt32, UInt32)], ahead: Float, gap: Float, turn: Float = 0) -> [Actor] {
        people.enumerated().map { n, p in villager(p.0, p.1, p.2, right: (Float(n) - Float(people.count - 1) / 2) * gap, ahead: ahead, turn: turn) }
    }
    let one = [villager(4, 4, right: -0.62, ahead: 1.9, turn: 0.15), villager(4, 4, 7, right: 0.45, ahead: 1.9, turn: -0.10)]
    func greyed(_ a: [Actor]) -> [Actor] { a.map { var g = $0; g.grey = true; g.part.action = 0; g.part.walks = false; return g } }

    // Every trade, twice: someone in front and someone else behind.
    let trades: [UInt32] = [1, 2, 3, 4, 5, 6, 7]
    let front = line(trades.enumerated().map { ($0.offset + 20, $0.element, 0) }, ahead: 3.9, gap: 0.98)
    let back = line(trades.enumerated().map { ($0.offset + 40, $0.element, 0) }, ahead: 3.9, gap: 0.98)
    let folk = line((0..<7).map { ($0 + 60, 0, 0) }, ahead: 3.9, gap: 0.98), others = line((0..<7).map { ($0 + 73, 0, 0) }, ahead: 3.9, gap: 0.98)
    let work = [villager(21, 2, 3, right: -3.0, ahead: 4.2, turn: 1.0, progress: 0.08), villager(22, 3, 3, right: -2.0, ahead: 4.2, turn: 0.4, progress: 0.08), villager(23, 4, 3, right: -0.8, ahead: 4.2, turn: 0.8, progress: 0.165),
                villager(24, 5, 3, right: 0.35, ahead: 4.2, turn: 0.7, progress: 0.10), villager(25, 6, 3, right: 1.4, ahead: 4.2, turn: 0.7, progress: 0.01), villager(26, 7, 11, right: 2.4, ahead: 4.2, turn: 0.6, progress: 0.5), villager(61, 0, 10, right: 3.3, ahead: 4.2, turn: 0.3, progress: 0.08)]
    let life = [villager(62, 0, 2, right: -3.0, ahead: 4.2, turn: 1.1), villager(63, 0, 7, right: -2.0, ahead: 4.2), villager(64, 0, 8, right: -1.0, ahead: 4.2, turn: 1.0, progress: 0.2), villager(65, 0, 8, right: -0.2, ahead: 4.2, turn: -1.0, progress: 0.6),
                villager(66, 0, 6, right: 0.8, ahead: 4.2, turn: 0.4, progress: 0.2), villager(67, 0, 9, right: 1.8, ahead: 4.2, turn: 0.9), villager(20, 1, 12, right: 3.0, ahead: 4.2, turn: 1.57)]

    func ten(_ set: @escaping (inout bf_player_appearance, UInt8) -> Void) -> [Actor] { (0..<5).map { n in player({ set(&$0, UInt8(n)) }, n) } }
    func more(_ set: @escaping (inout bf_player_appearance, UInt8) -> Void) -> [Actor] { (0..<5).map { n in player({ set(&$0, UInt8(n + 5)) }, n) } }
    let options: [(String, (inout bf_player_appearance, UInt8) -> Void)] = [
        ("hair", { $0.hair_style = $1; $0.hair_color = $1 }), ("nose", { $0.nose = $1; $0.skin = $1 }), ("mouth", { $0.mouth = $1; $0.shirt = $1 }), ("eyes", { $0.eye_style = $1; $0.eye_color = $1 }),
        ("heads", { $0.head_shape = $1 }), ("bodies", { $0.body_shape = $1 }), ("armour", { $0._reserved = ($1 % 5 == 0 ? 7 : 1 << ($1 % 5 - 1) & 7, $1 < 5 ? 0 : 42); $0.hair_style = $1 })]

    // The animals that live near most starts (BF_PEOPLE_CENSUS), and the chick, from the side and from the front.
    func five(_ turn: Float, _ row: Float, walks: Bool) -> [Actor] {
        [(UInt32(1), Float(0.8)), (10, 0.8), (3, 0.8), (12, 0.8), (0, 0.8), (8, 0.8)].enumerated().map { i, k in
            Actor(kind: k.0, right: (Float(i) - 2.5) * 1.42, ahead: row, turn: turn + (Float(i) - 2) * 0.06, scale: k.1, part: P(walks: walks, moment: 2.13 + Float(i) * 0.9)) }
    }
    // The player: ten of everything the editor offers.
    func player(_ set: (inout bf_player_appearance) -> Void, _ n: Int, _ ahead: Float = 2.9) -> Actor {
        var a = CharacterAppearance().engineValue; a.hair_style = 2; set(&a)
        return Actor(kind: 100, right: (Float(n % 5) - 2) * 0.86, ahead: ahead + (n < 5 ? 0 : 1.5), up: n < 5 ? 0 : 0.0, part: P(looks: a))
    }
    // Everybody who comes at night, and the animals that are still built from blocks.
    func row(_ kinds: [UInt32], scale: Float) -> [Actor] { kinds.enumerated().map { i, k in Actor(kind: k, right: (Float(i) - Float(kinds.count - 1) / 2) * 1.5, ahead: 5.2, turn: 0.35, scale: scale, part: P(moment: 2.13 + Float(i))) } }
    let monsters = row([5, 11, 15, 16, 17, 23], scale: 0.9), monsters2 = row([24, 25, 26, 28, 29, 30], scale: 0.9), rest = row([2, 7, 9, 13, 14, 21], scale: 0.8)
    // Two who talk, and a friend with a name.
    let talk = [villager(20, 3, 1, right: -0.9, ahead: 3.4, turn: 0.5), villager(21, 4, 1, right: 0.5, ahead: 3.4, turn: -0.5), player({ $0.hair_style = 5 }, 4, 3.6)]
    let animals = five(0.55, 4.6, walks: false), animals2 = five(1.45, 4.6, walks: true)
    let herd = [Actor(kind: 1, right: -1.7, ahead: 4.6, turn: 0.9, scale: 0.8), Actor(kind: 1, right: 0.2, ahead: 5.0, turn: 1.5, scale: 0.8, part: P(action: 2, walks: true)), Actor(kind: 1, right: 2.0, ahead: 4.6, turn: 0.1, scale: 0.8)]
    let afar = [villager(23, 4, 7, right: -2.4, ahead: 13, turn: 0.2), villager(24, 5, 2, right: -0.8, ahead: 13, turn: 1.2), villager(25, 6, 3, right: 0.8, ahead: 13, turn: 0.8), Actor(kind: 1, right: 3.4, ahead: 13, turn: 1.4, scale: 0.8, part: P(action: 2, walks: true))]
    // Twenty people and ten animals on the village green, the nearest right in front.
    var crowd: [Actor] = []
    for i in 0..<20 { crowd.append(villager(i + 20, UInt32(i % 8), [0, 2, 7, 8, 3, 2][i % 6], right: Float(i % 5) * 1.3 - 2.6 + Float(i / 5) * 0.3, ahead: 2.6 + Float(i / 5) * 2.4, turn: Float(i % 7) * 0.4 - 1.2)) }
    for i in 0..<10 { crowd.append(Actor(kind: 1, right: Float(i % 5) * 2.2 - 4.4, ahead: 6 + Float(i / 5) * 5, turn: Float(i % 4) * 0.7, scale: 0.8, part: P(action: i % 3 == 0 ? 2 : 0, walks: i % 3 == 0))) }

    // One villager, one animal, and the grass block they stand on: what tells the packs apart.
    let three = [villager(23, 4, 2, right: -1.35, ahead: 2.6, turn: 0.75), villager(23, 4, 7, right: -0.15, ahead: 2.3, turn: 0.05), Actor(kind: 1, right: 1.55, ahead: 3.6, turn: 0.95, scale: 0.8, part: P(action: 2, walks: true))]
    // The same walk, a moment later every time, to see how each pack moves.
    let film = (0..<7).map { i -> Actor in var a = villager(23, 4, 2, right: (Float(i) - 3) * 0.92, ahead: 4.0, turn: 1.25); a.part.moment = 40 + Float(i) * 0.105; return a }
    var all = [Scene(name: "walk", view: "village", time: day, eyes: 1.0, pitch: -0.07, actors: film), Scene(name: "three", view: "village", time: day, eyes: 1.35, pitch: -0.20, actors: three), Scene(name: "crowd", view: "village", time: day, eyes: 1.6, pitch: -0.10, actors: crowd),
               Scene(name: "one-day", view: "village", time: day, eyes: 1.0, pitch: -0.10, actors: one), Scene(name: "one-night", view: "village", time: night, eyes: 1.0, pitch: -0.10, actors: one),
               Scene(name: "one-grey", view: "village", time: day, eyes: 1.0, pitch: -0.10, actors: greyed(one)),
               Scene(name: "trades", view: "village", time: day, eyes: 1.0, pitch: -0.05, actors: front), Scene(name: "trades-2", view: "village", time: day, eyes: 1.0, pitch: -0.05, actors: back),
               Scene(name: "folk", view: "village", time: day, eyes: 1.0, pitch: -0.05, actors: folk), Scene(name: "folk-2", view: "village", time: day, eyes: 1.0, pitch: -0.05, actors: others),
               Scene(name: "trades-night", view: "village", time: night, eyes: 1.0, pitch: -0.05, actors: front), Scene(name: "trades-grey", view: "village", time: day, eyes: 1.0, pitch: -0.05, actors: greyed(front)),
               Scene(name: "work", view: "village", time: day, eyes: 1.1, pitch: -0.08, actors: work), Scene(name: "life", view: "village", time: day, eyes: 1.1, pitch: -0.08, actors: life),
               Scene(name: "animals", view: "village", time: day, eyes: 1.2, pitch: -0.06, actors: animals), Scene(name: "animals-2", view: "village", time: day, eyes: 1.2, pitch: -0.06, actors: animals2),
               Scene(name: "animals-night", view: "village", time: night, eyes: 1.2, pitch: -0.06, actors: animals), Scene(name: "animals-grey", view: "village", time: day, eyes: 1.2, pitch: -0.06, actors: greyed(animals2)),
               Scene(name: "time-forest", view: "forest", time: day, eyes: 0, pitch: -0.06, actors: []), Scene(name: "time-high", view: "horizon", time: day, eyes: 0, pitch: -0.10, actors: []),
               Scene(name: "monsters", view: "village", time: day, eyes: 1.2, pitch: -0.04, actors: monsters), Scene(name: "monsters-2", view: "village", time: day, eyes: 1.2, pitch: -0.04, actors: monsters2),
               Scene(name: "monsters-night", view: "village", time: night, eyes: 1.2, pitch: -0.04, actors: monsters), Scene(name: "monsters-2-night", view: "village", time: night, eyes: 1.2, pitch: -0.04, actors: monsters2),
               Scene(name: "rest", view: "village", time: day, eyes: 1.2, pitch: -0.06, actors: rest), Scene(name: "talk", view: "village", time: day, eyes: 1.35, pitch: -0.06, actors: talk),
               Scene(name: "herd-day", view: "village", time: day, eyes: 1.2, pitch: 0.04, actors: herd), Scene(name: "herd-night", view: "village", time: night, eyes: 1.2, pitch: 0.04, actors: herd),
               Scene(name: "herd-grey", view: "village", time: day, eyes: 1.2, pitch: 0.04, actors: greyed(herd)), Scene(name: "afar", view: "village", time: day, eyes: 1.6, pitch: -0.04, actors: afar)]
    for (name, set) in options {
        all.append(Scene(name: "player-\(name)", view: "village", time: day, eyes: 1.05, pitch: -0.06, actors: ten(set)))
        all.append(Scene(name: "player-\(name)-2", view: "village", time: day, eyes: 1.05, pitch: -0.06, actors: more(set)))
    }
    return all
}()

func runPeopleStudy(folder: String) -> Bool {
    let env = ProcessInfo.processInfo.environment
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    // BF_PEOPLE_CENSUS=<worlds>: who lives around the place where a new game starts.
    if let worlds = env["BF_PEOPLE_CENSUS"].flatMap({ Int($0) }) {
        var all: [UInt32: Int] = [:]
        for seed in 1...max(1, worlds) {
            var mine: [UInt32: Int] = [:]
            let stage = Stage(device, LookView(name: "census", title: "", seed: UInt64(seed) * 7919, pose: .zero, pitch: 0, time: 0.3))
            stage.actors = { f in mine = [:]; for i in 0..<Int(f.entity_count) { mine[f.entities[i].kind, default: 0] += 1 } }
            let end = CFAbsoluteTimeGetCurrent() + 9
            while CFAbsoluteTimeGetCurrent() < end { autoreleasepool { stage.renderer.draw(in: stage.game); RunLoop.main.run(until: Date()) } }
            stage.close()
            print("world \(seed): " + mine.sorted { $0.key < $1.key }.map { "\($0.key)x\($0.value)" }.joined(separator: " "))
            for (k, n) in mine { all[k, default: 0] += n }
        }
        print("CENSUS " + all.sorted { $0.value > $1.value }.map { "kind \($0.key): \($0.value)" }.joined(separator: ", "))
        return true
    }
    let ids = env["BF_LOOK_LIST"]?.split(separator: ",").map(String.init), wanted = env["BF_PEOPLE_SCENE"]?.split(separator: ",").map(String.init)
    let looks = Look.choices.filter { ids?.contains($0.id) ?? true }, shows = scenes.filter { wanted?.contains($0.name) ?? true }
    guard let first = shows.first.flatMap({ s in lookViews.first { $0.name == s.view } }), !looks.isEmpty else { print("FAIL: no such scene or look"); return false }
    try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
    let stage = Stage(device, first)
    defer { stage.close() }
    var cast: [bf_entity_draw] = [], empty = false
    stage.actors = { f in
        if empty { f.entity_count = 0 }
        guard !cast.isEmpty, !empty else { return }
        cast.withUnsafeMutableBufferPointer { f.entities = UnsafePointer($0.baseAddress!); f.entity_count = UInt32($0.count) }
    }
    guard stage.settle(Double(env["BF_LOOK_SETTLE"] ?? "") ?? 12) else { print("FAIL: never finished loading"); return false }
    for s in shows {
        stage.view = lookViews.first { $0.name == s.view }!
        stage.view.time = s.time; stage.view.pitch = s.pitch
        var p = stage.view.pose
        let ahead = SIMD3<Float>(sin(p.w), 0, cos(p.w)), right = SIMD3<Float>(-cos(p.w), 0, sin(p.w))
        // Stand where the ground is level from the eye to the actors and a bit past them.
        let far = (s.actors.map(\.ahead).max() ?? 2) + 0.5, wide = (s.actors.map { abs($0.right) }.max() ?? 1) + 0.4
        var best = (uneven: Float.infinity, at: SIMD3<Float>(p.x, p.y, p.z))
        for i in 0..<(s.actors.isEmpty ? 0 : 220) {
            let spot = SIMD3<Float>(p.x, p.y, p.z) + ahead * (Float(i / 11) - 4) + right * (Float(i % 11) - 5)
            guard let here = stage.ground(spot) else { continue }
            var uneven = simd_distance(spot, SIMD3(p.x, p.y, p.z)) * 0.02
            for a in [Float(0), 0.33, 0.66, 1] { for b in [Float(-1), -0.5, 0, 0.5, 1] {
                uneven += abs((stage.ground(spot + ahead * a * far + right * b * wide * max(a, 0.25)) ?? here + 4) - here)
            } }
            if uneven < best.uneven { best = (uneven, SIMD3(spot.x, here + s.eyes, spot.z)) }
        }
        p.x = best.at.x; p.y = best.at.y; p.z = best.at.z
        stage.view.pose = p
        stage.renderer.entityRenderer!.cast.parts = Dictionary(uniqueKeysWithValues: s.actors.enumerated().map { (UInt32($0.offset + 1), $0.element.part) })
        cast = s.actors.enumerated().map { n, a in
            var at = SIMD3(p.x, p.y, p.z) + ahead * a.ahead + right * a.right
            at.y = stage.ground(at) ?? p.y - 2
            var e = bf_entity_draw()
            e.position = bf_vec3(x: at.x < 0 ? at.x + 32768 : at.x, y: at.y, z: at.z < 0 ? at.z + 32768 : at.z)
            e.yaw = p.w + .pi + a.turn; e.kind = a.kind; e._pad = UInt32(n + 1); e.scale = a.scale; e.sat = a.grey ? 0 : 1
            e.color = bf_vec3(x: a.colour.x, y: a.colour.y, z: a.colour.z)
            return e
        }
        // BF_PEOPLE_HUD=1: with names, speech bubbles and everything else that lies over the picture.
        let hud = env["BF_PEOPLE_HUD"] == nil ? nil : HUDView(frame: stage.game.bounds)
        stage.renderer.hud = hud
        for look in looks {
            stage.renderer.look = look.look
            for _ in 0..<3 { stage.frame() }
            let plain = stage.picture()
            guard let image = hud == nil ? plain : plain.flatMap({ over($0, hud!) }), writeCGImagePNG(image, to: "\(folder)/\(s.name)-\(look.id).png") else { print("FAIL: no picture"); return false }
        }
        print("\(s.name): \(looks.count) looks")
        // BF_PEOPLE_BENCH=<rounds>: the same crowd as it was, as it is now, and in each version alone.
        guard let rounds = env["BF_PEOPLE_BENCH"].flatMap({ Int($0) }) else { continue }
        for look in looks where look.look != nil {
            stage.renderer.look = look.look
            print("CROWD \(look.name): \(cast.count) figures")
            func turn(_ people: Bool, _ pictures: Bool, trees: Bool? = nil, round: Bool = true, nobody: Bool = false) -> () -> Void {
                { empty = nobody; Cast.asBefore = !people; Packs.withoutPictures = !pictures; PlantKit.asBefore = !(trees ?? pictures); PlantKit.roundNear = round }
            }
            let who = [(name: "as at c159ea3", use: turn(false, false)), (name: "nobody", use: turn(true, false, nobody: true)), (name: "new pictures only", use: turn(false, true, trees: false)),
                       (name: "new trees only", use: turn(false, false, trees: true)), (name: "trees, no round ones", use: turn(false, false, trees: true, round: false)),
                       (name: "new people only", use: turn(true, false)), (name: "both", use: turn(true, true))]
            for w in who {
                w.use(); stage.frame()
                let r = stage.renderer.entityRenderer!
                print("CROWD   \(w.name): \(r.lastEntityCount) figures, \(r.lastBodyPartDraws) draw calls, \(r.lastBodyTriangles) triangles")
            }
            guard time(stage, who, rounds) else { return false }
            turn(true, true)()
        }
    }
    return true
}

extension Stage {
    /// The top of the ground at a place, found by where the sky's light stops.
    func ground(_ p: SIMD3<Float>) -> Float? {
        var bytes = [UInt8](repeating: 0, count: Int(BF_LIGHT_BOX_BYTES))
        let from = bf_ivec3(x: Int32(p.x.rounded(.down)) - 32, y: Int32(p.y) - 24, z: Int32(p.z.rounded(.down)) - 32)
        guard bf_light_box(renderer.engine, from, &bytes, UInt32(bytes.count)) == BF_OK else { return nil }
        for y in stride(from: 30, to: 0, by: -1) where bytes[((32 * Int(BF_LIGHT_BOX_Y) + y) * Int(BF_LIGHT_BOX_XZ) + 32) * 2] < 250 {
            return Float(Int(from.y) + y + 1)
        }
        return nil
    }
}

/// The picture with the HUD on top, as on the screen.
private func over(_ picture: CGImage, _ hud: HUDView) -> CGImage? {
    guard let rep = hud.bitmapImageRepForCachingDisplay(in: hud.bounds) else { return nil }
    hud.cacheDisplay(in: hud.bounds, to: rep)
    let all = CGRect(x: 0, y: 0, width: picture.width, height: picture.height)
    guard let top = rep.cgImage, let c = CGContext(data: nil, width: picture.width, height: picture.height, bitsPerComponent: 8, bytesPerRow: 0,
                                                   space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
    c.draw(picture, in: all); c.draw(top, in: all)
    return c.makeImage()
}
