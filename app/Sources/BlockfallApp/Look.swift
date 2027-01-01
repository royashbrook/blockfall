import Foundation
import Metal
import simd
import CBlockcore

/// A look (#362): one table of colours and a few numbers that say how the same world is
/// painted. Blocks, saves and play never change, and it belongs to the player, not the world.
///
/// The numbers come from light.txt of a pack (#369), see PackLight.swift and packs/. The shaders
/// that read them are in LookShaders.swift. Classic, the game's first look, has none of this and
/// shaders of its own.
/// A colour as it appears on the screen, and how strong it shines.
struct Paint: Equatable {
    var colour: SIMD3<Float>, strength: Float = 1
    /// As light, which is what the shaders reckon with.
    var light: SIMD4<Float> { SIMD4(colour * (colour * (colour * 0.305306011 + 0.682171111) + 0.012522878) * strength, 1) }
}

struct Look {
    var id: String           // what the settings remember, never shown
    var name: String

    // Light and air, each by day, at sunset and by night.
    var sun, sky, bounce: [Paint]              // sunlight, light from above, light off the ground
    var zenith, mid, horizon, glow: [Paint]    // the sky from top to bottom, and around the sun
    var cloudLit, cloudDim: [Paint]

    // What things are made of. A block that is not named keeps its Classic colour.
    var grass: [Paint]        // two greens that drift into each other, and dry patches
    var deepWater, shallowWater: Paint
    var leafSun: Paint        // the colour of light through a leaf
    var leafGreen: Float             // how far a leaf stays green in coloured light, 0 to 1
    var shade: Paint          // added to what is dark
    var blocks: [Int: Paint]

    var greyPaper: Paint      // what the Grey is drawn on
    var greyPage: Float              // 1: a page nobody coloured in, pale all over. 0: a faded photograph

    // The air: how far you see, how suddenly it closes, how much mist lies low.
    var haze: SIMD3<Float>
    // The brush, each 0 to 1.
    var lightSteps: Float            // light in flat steps
    var cutShadows: Float            // shadow edges cut by hand
    var strokes: Float               // brush strokes on the land
    var washes: Float                // the sky laid on in uneven washes
    // Clouds: how wide they are pulled, how soft the edge, how much they billow, how flat the paint.
    var cloudShape: SIMD4<Float>
    var sunSize: Float               // in degrees
    var sunGlow: Float
    var sparkle: Float               // sun on the water
    var colour: Float                // 1 as mixed, more is stronger
    var shadowReach: Float           // in blocks
    var leaves: Float = 0            // 0 leaves, 1 pompons of wool, 2 cut paper
    var bunches: Float = 0           // leaves gather into big round shapes
    var otherTrees = Paint(colour: SIMD3(0.5, 0.7, 0.3), strength: 1), rareTrees = Paint(colour: SIMD3(0.5, 0.7, 0.3), strength: 1)
    var otherTreesShare: Float = 0, rareTreesShare: Float = 0
    /// Leaves and needles by name, for light.txt.
    subscript(block id: Int) -> Paint { get { blocks[id] ?? Paint(colour: SIMD3(0.4, 0.6, 0.3), strength: 1) } set { blocks[id] = newValue } }

    /// Everything there is to choose, the player's own packs last. Classic has no look, it is nil.
    static var choices: [(id: String, name: String, look: Look?)] { Packs.all.map { ($0.id, $0.info.name, $0.look) } }
    /// The looks that come with the game.
    static var all: [Look] { Packs.all.filter { !$0.isOwn }.compactMap(\.look) }

    static let key = "gfxLook"

    /// What the player chose. Whoever never chose, or chose something that is not there any more,
    /// starts with Fresh Morning.
    static func saved() -> Look? {
        let id = ProcessInfo.processInfo.environment["BF_LOOK"] ?? UserDefaults.standard.string(forKey: key)
        return (id.flatMap(Packs.with) ?? Packs.all[0]).look
    }

    static func id(of look: Look?) -> String { look?.id ?? "classic" }

    // ---- to the shaders ----------------------------------------------------

    /// In the order of LkTable in LookShaders.swift.
    static let darkest: Float = 0.045        // of the light in the shade
    func table() -> [SIMD4<Float>] {
        var light = [sun, sky, bounce, zenith, mid, horizon, glow, cloudLit, cloudDim].flatMap { $0.map(\.light) }
        // However dark somebody makes a pack, the night never gets so dark that you can't see where you walk.
        // People and monsters have a light of their own, which no pack can change: see entLit.
        for i in [3, 4, 5] {
            let c = light[i], l = simd_dot(SIMD3(c.x, c.y, c.z), SIMD3(0.2126, 0.7152, 0.0722))
            if l < Look.darkest { light[i] += SIMD4(0.83, 0.99, 1.67, 0) * (Look.darkest - l) }
        }
        let leaf = leafSun.light, page = greyPaper.light
        let things = grass.map(\.light) + [deepWater.light, shallowWater.light, SIMD4(leaf.x, leaf.y, leaf.z, leafGreen), shade.light,
                              SIMD4(page.x, page.y, page.z, greyPage)]
        let numbers = [
            SIMD4(haze.x, haze.y, haze.z, colour),
            SIMD4(lightSteps, cutShadows, strokes, washes),
            cloudShape,
            SIMD4(cos(sunSize * .pi / 180), sunGlow, sparkle, shadowReach),
            SIMD4(leaves, bunches, otherTreesShare, rareTreesShare),
            otherTrees.light, rareTrees.light,
        ]
        let picks = (0..<64).map { blocks[$0]?.light ?? SIMD4(0, 0, 0, 0) }
        return light + things + numbers + picks
    }

    static let slot = 7
    /// Where the kind of trees is in the table.
    static let treesAt = 39

    /// Hand the table to everything this encoder draws.
    func bind(_ enc: MTLRenderCommandEncoder) {
        var table = Packs.of(self).table
        if PlantKit.asBefore { table[Look.treesAt] = SIMD4(0, 0, 0, -1) }
        table.withUnsafeBytes {
            enc.setVertexBytes($0.baseAddress!, length: $0.count, index: Look.slot)
            enc.setFragmentBytes($0.baseAddress!, length: $0.count, index: Look.slot)
        }
        LampLight.bindNone(enc)
        Noises.on(enc.device).bind(enc)
        (Packs.withoutPictures ? .none(enc.device) : Packs.pictures[id] ?? .none(enc.device)).bind(enc)
    }

    /// Shaders for a look, or for Classic, which compiles the same text it always did.
    static func options(for look: Look?) -> MTLCompileOptions? {
        guard look != nil else { return nil }
        let o = MTLCompileOptions()
        o.preprocessorMacros = ["BF_LOOK": NSNumber(value: 1)]
        return o
    }
}

private func rgb(_ r: Float, _ g: Float, _ b: Float, _ strength: Float = 1) -> Paint { Paint(colour: SIMD3(r, g, b), strength: strength) }

extension Look {
    /// What a pack starts with that has no light.txt. The packs' own light is in packs/.
    static let plain = Look(
        id: "fresh-morning", name: "Fresh Morning",
        //          day                         sunset                      night
        sun:       [rgb(1.00, 0.96, 0.84, 1.10), rgb(1.00, 0.76, 0.50, 1.55), rgb(0, 0, 0)],
        sky:       [rgb(0.66, 0.80, 1.00, 0.62), rgb(0.66, 0.68, 0.96, 0.62), rgb(0.38, 0.52, 0.92, 0.38)],
        bounce:    [rgb(0.66, 0.72, 0.62, 0.55), rgb(0.78, 0.60, 0.58, 0.50), rgb(0.30, 0.36, 0.60, 0.22)],
        zenith:    [rgb(0.13, 0.46, 0.92), rgb(0.24, 0.45, 0.82), rgb(0.05, 0.09, 0.25)],
        mid:       [rgb(0.40, 0.73, 0.98), rgb(0.66, 0.74, 0.92), rgb(0.11, 0.18, 0.40)],
        horizon:   [rgb(0.70, 0.87, 0.98), rgb(1.00, 0.82, 0.70), rgb(0.21, 0.30, 0.52)],
        glow:      [rgb(0.92, 0.95, 0.94), rgb(1.00, 0.74, 0.46), rgb(0.30, 0.38, 0.62)],
        cloudLit:  [rgb(1.00, 1.00, 1.00), rgb(1.00, 0.88, 0.78), rgb(0.34, 0.42, 0.62)],
        cloudDim:  [rgb(0.62, 0.77, 0.94), rgb(0.70, 0.58, 0.78), rgb(0.14, 0.20, 0.40)],
        grass:     [rgb(0.30, 0.60, 0.38), rgb(0.42, 0.69, 0.38), rgb(0.58, 0.74, 0.40)],
        deepWater: rgb(0.08, 0.50, 0.78), shallowWater: rgb(0.38, 0.84, 0.86),
        leafSun:   rgb(0.74, 0.92, 0.40, 0.24), leafGreen: 0,
        shade:     rgb(0, 0, 0, 0),
        blocks: [
            1: rgb(0.45, 0.71, 0.34),    // grass, far away
            2: rgb(0.76, 0.63, 0.50),    // dirt
            3: rgb(0.69, 0.72, 0.77),    // stone
            4: rgb(0.80, 0.66, 0.50),    // oak boards
            5: rgb(0.33, 0.62, 0.30),    // oak leaves
            6: rgb(0.96, 0.89, 0.70),    // sand
            8: rgb(0.76, 0.78, 0.83),    // stone brick
            10: rgb(0.64, 0.67, 0.73),   // cobble
            21: rgb(0.55, 0.42, 0.33),   // oak log
            22: rgb(0.93, 0.92, 0.87),   // birch log
            23: rgb(0.92, 0.84, 0.68),   // birch boards
            24: rgb(0.90, 0.50, 0.42),   // clay brick
            27: rgb(0.58, 0.77, 0.38),   // birch leaves
            48: rgb(0.20, 0.48, 0.38),   // pine needles
            49: rgb(0.48, 0.36, 0.30),   // pine log
        ],
        greyPaper: rgb(0.97, 0.99, 1.00, 1.14), greyPage: 1,
        haze: SIMD3(330, 1.7, 0),
        lightSteps: 0, cutShadows: 0, strokes: 0, washes: 0,
        cloudShape: SIMD4(1.0, 0.07, 1.0, 0),
        sunSize: 3.5, sunGlow: 0.35, sparkle: 1.0, colour: 1.08, shadowReach: 14)

}

extension Look {
    /// Where a copy of Classic starts. Classic itself has a light of its own that no file can say; this comes close.
    static let likeClassic: Look = {
        var l = plain
        l.id = "like-classic"; l.name = "Classic"
        l.sun = [rgb(1.00, 0.98, 0.90, 1.05), rgb(1.00, 0.76, 0.46, 1.40), rgb(0, 0, 0)]
        l.sky = [rgb(0.86, 0.90, 0.98, 0.72), rgb(0.78, 0.70, 0.84, 0.66), rgb(0.40, 0.46, 0.74, 0.40)]
        l.bounce = [rgb(0.80, 0.80, 0.72, 0.60), rgb(0.86, 0.66, 0.54, 0.52), rgb(0.26, 0.30, 0.48, 0.22)]
        l.zenith = [rgb(0.36, 0.64, 0.86), rgb(0.42, 0.42, 0.74), rgb(0.02, 0.02, 0.30)]
        l.mid = [rgb(0.55, 0.75, 0.88), rgb(0.84, 0.66, 0.72), rgb(0.05, 0.08, 0.42)]
        l.horizon = [rgb(0.76, 0.82, 0.88), rgb(0.96, 0.76, 0.58), rgb(0.14, 0.22, 0.50)]
        l.glow = [rgb(0.94, 0.92, 0.84), rgb(1.00, 0.72, 0.42), rgb(0.24, 0.32, 0.58)]
        l.cloudLit = [rgb(0.86, 0.88, 0.92), rgb(0.94, 0.82, 0.78), rgb(0.20, 0.26, 0.48)]
        l.cloudDim = [rgb(0.70, 0.74, 0.82), rgb(0.66, 0.56, 0.74), rgb(0.10, 0.14, 0.34)]
        l.grass = [rgb(0.45, 0.80, 0.34), rgb(0.50, 0.82, 0.38), rgb(0.62, 0.80, 0.42)]
        l.deepWater = rgb(0.18, 0.44, 0.80); l.shallowWater = rgb(0.48, 0.70, 0.86)
        l.leafSun = rgb(0.66, 0.92, 0.36, 0.14); l.blocks = [:]
        l.greyPage = 0; l.cloudShape = SIMD4(2.2, 0.50, 0.7, 0); l.colour = 1.12; l.sunSize = 4; l.haze = SIMD3(300, 1.6, 0)
        return l
    }()
}

/// Two small pictures of soft noise, for leaves, clouds, water and grass (#362). The numbers are
/// those of lkHash and lkHash3 in LookShaders.swift, which works them out where no picture is at hand.
final class Noises {
    private let even, deep: MTLTexture
    private static var made: Noises?

    static func on(_ device: MTLDevice) -> Noises {
        if let made, made.even.device === device { return made }
        let new = Noises(device)
        made = new
        return new
    }

    private init(_ device: MTLDevice) {
        func mixed(_ a: UInt32) -> UInt32 {
            var v = a
            v ^= v >> 17; v = v &* 0xbf324c81; v ^= v >> 11; v = v &* 0x9f34a21d; v ^= v >> 16
            return v
        }
        let from: UInt32 = 40000
        var flat = [UInt16](), solid = [UInt16]()
        for y in 0..<UInt32(256) { for x in 0..<UInt32(256) {
            flat.append(UInt16(mixed((x + from) &* 1597 &+ (y + from) &* 51749) >> 16))
        } }
        for z in 0..<UInt32(32) { for y in 0..<UInt32(32) { for x in 0..<UInt32(32) {
            let v = mixed((x + from) &* 1597 &+ (y + from) &* 51749 &+ (z + from) &* 244944)
            solid += [v & 1023, (v >> 10) & 1023, (v >> 20) & 1023, 1023].map { UInt16($0 * 65535 / 1023) }
        } } }
        func make(_ kind: MTLTextureType, _ format: MTLPixelFormat, _ side: Int, _ depth: Int, _ pixels: [UInt16], _ size: Int) -> MTLTexture {
            let d = MTLTextureDescriptor()
            d.textureType = kind; d.pixelFormat = format
            d.width = side; d.height = side; d.depth = depth
            d.usage = .shaderRead; d.storageMode = .shared
            guard let t = device.makeTexture(descriptor: d) else { fatalError("no room for the noise pictures") }
            t.replace(region: MTLRegionMake3D(0, 0, 0, side, side, depth), mipmapLevel: 0, slice: 0,
                      withBytes: pixels, bytesPerRow: side * size, bytesPerImage: side * side * size)
            return t
        }
        even = make(.type2D, .r16Unorm, 256, 1, flat, 2)
        deep = make(.type3D, .rgba16Unorm, 32, 32, solid, 8)
    }

    func bind(_ enc: MTLRenderCommandEncoder) {
        enc.setFragmentTexture(even, index: 8)
        enc.setFragmentTexture(deep, index: 9)
    }
}

/// Light from the sky and from lamps in a box around the player. The land has its light baked
/// in; this is how people, plants and other small things get the same light (#362).
final class LampLight {
    private let device: MTLDevice
    private var boxes: [MTLTexture] = [], shown = 0
    private var bytes = [UInt8](repeating: 0, count: Int(BF_LIGHT_BOX_BYTES))
    private var origin = SIMD4<Float>(), readAt = -1.0
    private static let slot = 8, textureSlot = 7

    init(_ device: MTLDevice) { self.device = device }

    /// Reads the box again when the player has moved on, and often enough that a new lamp
    /// lights what stands around it.
    func update(_ engine: bf_engine, around p: SIMD3<Float>, now: Double) {
        let xz = Int32(BF_LIGHT_BOX_XZ), y = Int32(BF_LIGHT_BOX_Y)
        let middle = SIMD3(origin.x + Float(xz) / 2, origin.y + Float(y) / 2, origin.z + Float(xz) / 2)
        let moved = origin.w < 0.5 || simd_reduce_max(simd_abs(p - middle)) > 6
        guard moved || now - readAt > 0.25 || now < readAt else { return }
        // A frame that is still being drawn keeps the box it was given.
        if boxes.isEmpty {
            let d = MTLTextureDescriptor()
            d.textureType = .type3D; d.pixelFormat = .rg8Unorm
            d.width = Int(xz); d.height = Int(y); d.depth = Int(xz)
            d.usage = .shaderRead; d.storageMode = .shared
            boxes = (0..<4).compactMap { _ in device.makeTexture(descriptor: d) }
            if boxes.count < 4 { boxes = []; return }
        }
        let from = bf_ivec3(x: Int32(p.x.rounded(.down)) - xz / 2, y: Int32(p.y.rounded(.down)) - y / 2,
                            z: Int32(p.z.rounded(.down)) - xz / 2)
        guard bf_light_box(engine, from, &bytes, UInt32(bytes.count)) == BF_OK else { return }
        shown = (shown + 1) % boxes.count
        let row = Int(xz) * 2
        boxes[shown].replace(region: MTLRegionMake3D(0, 0, 0, Int(xz), Int(y), Int(xz)), mipmapLevel: 0, slice: 0,
                             withBytes: bytes, bytesPerRow: row, bytesPerImage: row * Int(y))
        origin = SIMD4(Float(from.x), Float(from.y), Float(from.z), 1)
        readAt = now
    }

    func bind(_ enc: MTLRenderCommandEncoder) {
        guard origin.w > 0.5 else { return }
        enc.setFragmentBytes(&origin, length: 16, index: LampLight.slot)
        enc.setFragmentTexture(boxes[shown], index: LampLight.textureSlot)
    }

    /// Open sky and no lamps, for a picture without a world.
    static func bindNone(_ enc: MTLRenderCommandEncoder) {
        var off = SIMD4<Float>()
        enc.setFragmentBytes(&off, length: 16, index: slot)
    }
}
