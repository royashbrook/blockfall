import CBlockcore
import Foundation
import simd

private typealias V = SIMD3<Float>

/// Who somebody is: what stays the same about them, whatever they do (#362).
struct Person {
    var skin = SIMD3<Float>(0.89, 0.63, 0.47), hair = SIMD3<Float>(0.40, 0.23, 0.13), iris = SIMD3<Float>(0.30, 0.21, 0.13)
    var shirt = SIMD3<Float>(0.82, 0.71, 0.52), over = SIMD3<Float>(0.32, 0.43, 0.23), trousers = SIMD3<Float>(0.42, 0.31, 0.22)
    var shoes = SIMD3<Float>(0.27, 0.19, 0.14), extra = SIMD3<Float>(0.62, 0.72, 0.30)        // extra: a hat, a flower, the sign on the chest
    var ink = SIMD3<Float>(0.50, 0.35, 0.21), metal = SIMD3<Float>(0.62, 0.66, 0.70)
    var weave = SIMD4<Float>(0, 10, 0.5, 0)     // see Figure.coat
    var wear = SIMD4<Float>(0, 1, 0, 0.84)      // see Figure.wear
    var more = SIMD4<Float>(0, 0, 0, 0)         // see Figure.more
    var eyes = SIMD4<Float>(0.104, 0.122, 0.35, 0.05), lid: Float = 1
    var brow = SIMD4<Float>(0.105, 0, 0.032, 0.125), mouth = SIMD4<Float>(0.21, 0.12, 0, -0.40)
    var nose = SIMD3<Float>(1, 1, 1), head = SIMD2<Float>(1, 1), body = SIMD2<Float>(1, 1), stoop: Float = 0
    var wears: [People.Piece] = [.body]
    var tool: People.Piece?
    private(set) var isPlayer = false           // their colours are their own choice, no pack changes them

    /// A villager. Their home, name, trade and clothes never change, so neither does this.
    init(villager e: bf_entity_draw, role: Int) {
        var h: UInt32 = 2166136261
        for c in [e.color.x, e.color.y, e.color.z] { h = (h ^ c.bitPattern) &* 16777619 }
        h ^= h >> 15; h = h &* 2654435761; h ^= h >> 13
        func pick(_ n: Int, _ shift: UInt32) -> Int { Int((h >> shift) % UInt32(n)) }
        let skins = [V(0.91, 0.68, 0.53), V(0.86, 0.60, 0.44), V(0.76, 0.51, 0.35), V(0.60, 0.39, 0.27), V(0.45, 0.29, 0.20), V(0.35, 0.22, 0.16)]
        let hairs = [V(0.30, 0.18, 0.10), V(0.12, 0.10, 0.10), V(0.82, 0.64, 0.34), V(0.52, 0.25, 0.12), V(0.62, 0.44, 0.24), V(0.20, 0.13, 0.09)]
        let young = e.scale < 0.90, old = role == 1 || (!young && pick(5, 3) == 0), softer = pick(2, 6) == 0
        skin = skins[Int(h % 6)]
        hair = old ? [V(0.80, 0.79, 0.78), V(0.62, 0.61, 0.61), V(0.90, 0.88, 0.83)][pick(3, 11)] : Int(h % 6) > 2 ? [V(0.12, 0.10, 0.10), V(0.20, 0.13, 0.09), V(0.26, 0.15, 0.09)][pick(3, 9)] : hairs[Int((h >> 9) % 6)]
        iris = [V(0.30, 0.21, 0.13), V(0.24, 0.38, 0.50), V(0.27, 0.40, 0.25), V(0.20, 0.14, 0.11)][Int(h % 6) > 2 ? 3 : pick(4, 12)]
        // Every town has its own family of colours, which the engine gives them.
        let town = V(e.color.x, e.color.y, e.color.z), cloth = simd_mix(town, V(0.80, 0.70, 0.52), V(repeating: 0.18))
        shirt = cloth * 0.96; over = town * 0.52; ink = town * 0.50
        trousers = [V(0.42, 0.31, 0.22), V(0.33, 0.34, 0.38), V(0.46, 0.40, 0.30), V(0.30, 0.25, 0.24)][pick(4, 14)]
        body = [SIMD2(1, 1), SIMD2(0.90, 1.05), SIMD2(1.12, 0.98), SIMD2(0.95, 0.94), SIMD2(1.18, 1.03)][pick(5, 16)]
        head = [SIMD2(1, 1), SIMD2(0.95, 1.04), SIMD2(1.05, 0.97), SIMD2(0.98, 1.0)][pick(4, 18)]
        nose = [V(1, 1, 1), V(0.85, 0.9, 0.8), V(1.15, 0.95, 1.0), V(0.9, 1.1, 1.15)][pick(4, 20)]
        eyes.x *= [1, 0.94, 1.06][pick(3, 21)]; eyes.z += [0, 0.02, -0.015][pick(3, 22)]
        if young { head *= 1.06; body.y *= 0.93; eyes.x *= 1.08; eyes.y *= 1.08; nose *= 0.8; brow.z *= 0.8 }
        if old { stoop = 0.10; brow.z *= 1.15 }
        if pick(4, 24) == 0 { more.w += 2 }                                      // freckles
        if softer { brow.z *= 0.8 }

        var hairs2: [People.Piece?] = softer ? [.long, .ponytail, .bun, .braids, .curly, .parted] : [.short, .parted, .buzz, .curly, .spiky, .short]
        if old { hairs2 = softer ? [.bun, .parted, .bun, .long, .curly, .bun] : [.parted, nil, .buzz, .short, nil, .curly] }
        var top = hairs2[pick(6, 25)]
        let bearded = !softer && !young && (old || pick(5, 28) < 2)
        if bearded { wears.append(old && role != 7 && pick(2, 27) == 0 ? .longBeard : pick(3, 26) == 0 ? .moustache : .beard) }

        func hat(_ p: People.Piece, _ colour: V) {      // under a hat the hair lies flat, but what hangs down still hangs
            if top == .curly || top == .spiky || top == .parted { top = .short }
            if top == .bun { top = .ponytail }
            wears.append(p); extra = colour
        }
        switch role {
        case 1:                                         // the elder: a long robe and a woollen shawl
            wears.append(.skirt); shirt = simd_mix(town * 0.55, V(0.38, 0.27, 0.36), V(repeating: 0.6)); trousers = shirt * 0.8
            over = V(0.80, 0.72, 0.58); wear.x = 5; weave = SIMD4(3, 9, 0.35, 0); ink = shirt * 0.7
            if pick(2, 19) == 0 { more.w += 1 }         // spectacles
        case 2:                                         // builder: a striped shirt, a canvas vest, a soft cap
            weave = SIMD4(3, 11, 0.55, 0); wear.x = 2; over = V(0.74, 0.62, 0.42); hat(.cap, V(0.36, 0.42, 0.50)); tool = .saw
        case 3:                                         // herbalist: dots, a pale apron with a flower on it, one in the hair
            weave = SIMD4(4, 13, 0.7, 0); wear.x = 1; wear.z = 2; over = V(0.90, 0.85, 0.74); extra = V(0.80, 0.42, 0.52); wears.append(.flower); tool = .pestle
            if softer { wears.append(.skirt) }
        case 4:                                         // woodcutter: bark on the shirt, a leaf on the apron
            shirt = simd_mix(cloth, V(0.82, 0.69, 0.48), V(repeating: 0.75)); ink = V(0.50, 0.35, 0.21); weave = SIMD4(5, 22, 0.75, 0)
            wear.x = 1; wear.z = 1; over = V(0.32, 0.43, 0.23); extra = V(0.62, 0.72, 0.30); wears.append(.leaf); tool = .axe
        case 5:                                         // stone mason: rolled sleeves, a dusty vest, a headscarf
            weave = SIMD4(2, 9, 0.45, 0); wear = SIMD4(1, 0.24, 5, 0.84); over = V(0.52, 0.52, 0.53); hat(.headscarf, V(0.70, 0.36, 0.25)); tool = .mallet
        case 6:                                         // blacksmith: bare arms, a dark leather apron with a spark
            shirt = cloth * 0.72; wear = SIMD4(1, 0.13, 3, 0.84); over = V(0.25, 0.19, 0.17); extra = V(0.93, 0.62, 0.24); tool = .hammer
            if top == .long || top == .braids { top = .ponytail }
        case 7:                                         // the watch: a blue tabard with a lantern, a padded cap
            shirt = V(0.72, 0.68, 0.60); ink = V(0.50, 0.46, 0.40); weave = SIMD4(6, 13, 0.6, 0); wear.x = 3; wear.z = 4; over = V(0.20, 0.31, 0.52)
            trousers = V(0.24, 0.27, 0.35); hat(.helmet, V(0.94, 0.74, 0.32)); metal = V(0.52, 0.57, 0.64); tool = .staff
        default:                                        // everyone else
            weave = [SIMD4(0, 1, 0, 0), SIMD4(2, 9, 0.5, 0), SIMD4(3, 9, 0.5, 0), SIMD4(4, 11, 0.6, 0)][pick(4, 23)]
            wear.x = [2, 4, 5, 4][pick(4, 15)]
            if softer && pick(3, 13) < 2 { wears.append(.skirt) }
            if pick(4, 17) == 0 { hat(.strawHat, V(0.86, 0.70, 0.38)) } else { extra = V(0.86, 0.60, 0.34) }
        }
        if let top { wears.append(top) }
        if wears.contains(.skirt) { trousers = shirt * 0.62 }
    }

    /// The player or a friend, as they chose to look.
    init(player a: bf_player_appearance) {
        isPlayer = true
        func of<T>(_ t: [T], _ i: UInt8) -> T { t[Int(i) % t.count] }
        skin = of(CharacterAppearance.skinPalette, a.skin); hair = of(CharacterAppearance.hairPalette, a.hair_color)
        shirt = of(CharacterAppearance.shirtPalette, a.shirt); iris = of(CharacterAppearance.eyeColorPalette, a.eye_color)
        over = V(0.40, 0.28, 0.16); wear.x = 4; trousers = V(0.34, 0.33, 0.38)
        let h = CharacterAppearance.headShapeFactors(Int(a.head_shape)), b = CharacterAppearance.bodyShapeFactors(Int(a.body_shape))
        head = SIMD2(Float(h.0), Float(h.1)); body = SIMD2(Float(b.0), Float(b.1))
        let top: People.Piece? = of([nil, .buzz, .short, .parted, .long, .ponytail, .spiky, .mohawk, .curly, .bun], a.hair_style)
        nose = of([V(1, 1, 1), V(1.25, 1.25, 1.15), V(0.75, 0.80, 1.55), V(1.55, 0.90, 0.90), V(0.70, 0.70, 0.70),
                   V(0.85, 1.65, 1.15), V(0.95, 0.85, 1.35), V(1.20, 0.80, 0.55), V(1.65, 1.20, 1.0), V(0.62, 1.20, 1.10)], a.nose)
        switch a.mouth % 10 {
        case 0: break                                                           // Smile
        case 1: mouth = SIMD4(0.23, 0.13, 0.075, -0.38); more.y = 1             // Grin
        case 2: mouth = SIMD4(0.16, 0, 0, -0.41)                                // Neutral
        case 3: mouth = SIMD4(0.085, 0, 0.13, -0.36)                            // Whoa
        case 4: mouth = SIMD4(0.18, -0.10, 0, -0.42)                            // Frown
        case 5: mouth = SIMD4(0.18, 0.07, 0, -0.40); more.z = 0.24              // Smirk
        case 6: mouth = SIMD4(0.23, 0.12, 0.17, -0.36)                          // Laugh
        case 7: mouth = SIMD4(0.085, 0.045, 0, -0.41)                           // Tiny
        case 8: mouth = SIMD4(0.30, 0.19, 0, -0.38)                             // Big Smile
        default: mouth = SIMD4(0.17, 0.07, 0, -0.40)                            // Content
        }
        switch a.eye_style % 10 {
        case 1: eyes.x = 0.086; eyes.y = 0.142                                  // Oval
        case 2: eyes.x = 0.130; eyes.y = 0.102                                  // Wide
        case 3: eyes.x = 0.130; eyes.y = 0.152; wear.w = 0.88                   // Big
        case 4: eyes.x = 0.074; eyes.y = 0.084                                  // Small
        case 5: lid = 0.52                                                      // Sleepy
        case 6: eyes.y = 0.066; wear.w = 1.0                                    // Squint
        case 7: more.w += 4                                                     // Happy
        case 8: more.x = 1; wear.w = 0.90                                       // Sparkle
        case 9: more.x = 2; wear.w = 0.94                                       // Starry
        default: break                                                          // Round
        }
        // What they wear against monsters: 1 helmet, 2 chest, 4 boots, and what each is made of.
        let armour = a._reserved.0, made = a._reserved.1
        func colour(_ slot: UInt8) -> V { (made >> (slot * 2)) & 3 == 2 ? V(0.58, 0.66, 0.75) : [V(0.74, 0.56, 0.31), V(0.68, 0.44, 0.23), V(0.48, 0.30, 0.16)][Int(slot)] }
        if armour & 2 != 0 { wear.x = 6; over = colour(1) }
        if armour & 4 != 0 { shoes = colour(2) }
        if armour & 1 != 0 {
            metal = colour(0); extra = V(0.94, 0.74, 0.32); wears.append(.helmet)
            switch top { case .long?, .ponytail?, .short?, .buzz?: wears.append(top!); case nil: break; default: wears.append(.short) }
        } else if let top { wears.append(top) }
    }
}
