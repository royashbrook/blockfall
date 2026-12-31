import Foundation
import Metal
import simd
import CBlockcore

/// A look (#362): one table of colours and a few numbers that say how the same world is
/// painted. Blocks, saves and play never change, and it belongs to the player, not the world.
///
/// To add a look, write one more table at the end and put it in `all`. The settings screens,
/// the checks and the pictures find it there. The shaders that read a table are in
/// LookShaders.swift. Classic, the game's first look, has no table and shaders of its own.
struct Look {
    let id: String           // what the settings remember, never shown
    let name: String

    // Light and air, each by day, at sunset and by night.
    let sun, sky, bounce: [SIMD4<Float>]              // sunlight, light from above, light off the ground
    let zenith, mid, horizon, glow: [SIMD4<Float>]    // the sky from top to bottom, and around the sun
    let cloudLit, cloudDim: [SIMD4<Float>]

    // What things are made of. A block that is not named keeps its Classic colour.
    let grass: [SIMD4<Float>]        // two greens that drift into each other, and dry patches
    let deepWater, shallowWater: SIMD4<Float>
    let leafSun: SIMD4<Float>        // the colour of light through a leaf
    let leafGreen: Float             // how far a leaf stays green in coloured light, 0 to 1
    let shade: SIMD4<Float>          // added to what is dark
    let blocks: [Int: SIMD4<Float>]

    let greyPaper: SIMD4<Float>      // what the Grey is drawn on
    let greyPage: Float              // 1: a page nobody coloured in, with pencil in the shade. 0: a faded photograph

    // The air: how far you see, how suddenly it closes, how much mist lies low.
    let haze: SIMD3<Float>
    // The brush, each 0 to 1.
    let lightSteps: Float            // light in flat steps
    let cutShadows: Float            // shadow edges cut by hand
    let strokes: Float               // brush strokes on the land
    let washes: Float                // the sky laid on in uneven washes
    // Clouds: how wide they are pulled, how soft the edge, how much they billow, how flat the paint.
    let cloudShape: SIMD4<Float>
    let sunSize: Float               // in degrees
    let sunGlow: Float
    let sparkle: Float               // sun on the water
    let colour: Float                // 1 as mixed, more is stronger
    let shadowReach: Float           // in blocks

    /// Fresh Morning, Honey Light and so on, and last Classic, which is nil.
    static let choices: [(id: String, name: String, look: Look?)] =
        all.map { ($0.id, $0.name, $0) } + [("classic", "Classic", nil)]

    static let key = "gfxLook"

    /// What the player chose. Before that, what this copy of the app starts with: Classic,
    /// unless its Info.plist names another.
    static func saved() -> Look? {
        let id = ProcessInfo.processInfo.environment["BF_LOOK"]
            ?? UserDefaults.standard.string(forKey: key)
            ?? Bundle.main.object(forInfoDictionaryKey: "BFFirstLook") as? String
        return all.first { $0.id == id }
    }

    static func id(of look: Look?) -> String { look?.id ?? "classic" }

    // ---- to the shaders ----------------------------------------------------

    private static let tables = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0.table()) })

    /// In the order of LkTable in LookShaders.swift.
    private func table() -> [SIMD4<Float>] {
        let light = [sun, sky, bounce, zenith, mid, horizon, glow, cloudLit, cloudDim].flatMap { $0 }
        let things = grass + [deepWater, shallowWater, SIMD4(leafSun.x, leafSun.y, leafSun.z, leafGreen), shade,
                              SIMD4(greyPaper.x, greyPaper.y, greyPaper.z, greyPage)]
        let numbers = [
            SIMD4(haze.x, haze.y, haze.z, colour),
            SIMD4(lightSteps, cutShadows, strokes, washes),
            cloudShape,
            SIMD4(cos(sunSize * .pi / 180), sunGlow, sparkle, shadowReach),
        ]
        let picks = (0..<64).map { blocks[$0] ?? SIMD4(0, 0, 0, 0) }
        return light + things + numbers + picks
    }

    static let slot = 7

    /// Hand the table to everything this encoder draws.
    func bind(_ enc: MTLRenderCommandEncoder) {
        Look.tables[id]!.withUnsafeBytes {
            enc.setVertexBytes($0.baseAddress!, length: $0.count, index: Look.slot)
            enc.setFragmentBytes($0.baseAddress!, length: $0.count, index: Look.slot)
        }
        LampLight.bindNone(enc)
        Noises.on(enc.device).bind(enc)
    }

    /// Shaders for a look, or for Classic, which compiles the same text it always did.
    static func options(for look: Look?) -> MTLCompileOptions? {
        guard look != nil else { return nil }
        let o = MTLCompileOptions()
        o.preprocessorMacros = ["BF_LOOK": NSNumber(value: 1)]
        return o
    }
}

/// A colour as it should appear on screen, turned into light, and how strong it shines.
private func rgb(_ r: Float, _ g: Float, _ b: Float, _ strength: Float = 1) -> SIMD4<Float> {
    func light(_ c: Float) -> Float { c * (c * (c * 0.305306011 + 0.682171111) + 0.012522878) * strength }
    return SIMD4(light(r), light(g), light(b), 1)
}

extension Look {
    static let all = [freshMorning, honeyLight, pictureBook]

    /// The whole world was just washed and the sun came out.
    static let freshMorning = Look(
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
        shade:     rgb(0, 0, 0),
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

    /// It is always the warm hour before dinner.
    static let honeyLight = Look(
        id: "honey-light", name: "Honey Light",
        sun:       [rgb(1.00, 0.90, 0.70, 1.30), rgb(1.00, 0.74, 0.46, 1.80), rgb(0, 0, 0)],
        sky:       [rgb(0.78, 0.77, 0.96, 0.58), rgb(0.64, 0.62, 0.92, 0.60), rgb(0.42, 0.44, 0.80, 0.38)],
        bounce:    [rgb(0.90, 0.72, 0.52, 0.55), rgb(0.92, 0.58, 0.44, 0.50), rgb(0.36, 0.32, 0.50, 0.22)],
        zenith:    [rgb(0.36, 0.60, 0.82), rgb(0.36, 0.43, 0.70), rgb(0.08, 0.07, 0.21)],
        mid:       [rgb(0.72, 0.82, 0.84), rgb(0.84, 0.64, 0.68), rgb(0.18, 0.15, 0.34)],
        horizon:   [rgb(0.99, 0.90, 0.72), rgb(1.00, 0.79, 0.54), rgb(0.36, 0.28, 0.44)],
        glow:      [rgb(1.00, 0.86, 0.56), rgb(1.00, 0.64, 0.30), rgb(0.42, 0.34, 0.50)],
        cloudLit:  [rgb(1.00, 0.95, 0.84), rgb(1.00, 0.76, 0.52), rgb(0.36, 0.30, 0.46)],
        cloudDim:  [rgb(0.80, 0.74, 0.78), rgb(0.64, 0.42, 0.58), rgb(0.18, 0.15, 0.32)],
        grass:     [rgb(0.34, 0.57, 0.36), rgb(0.45, 0.67, 0.39), rgb(0.68, 0.72, 0.42)],
        deepWater: rgb(0.20, 0.44, 0.52), shallowWater: rgb(0.56, 0.72, 0.62),
        leafSun:   rgb(0.90, 0.86, 0.38, 0.36), leafGreen: 0,
        shade:     rgb(0.24, 0.14, 0.20, 0.10),
        blocks: [
            1: rgb(0.55, 0.63, 0.29), 2: rgb(0.77, 0.62, 0.48), 3: rgb(0.72, 0.71, 0.75),
            4: rgb(0.70, 0.56, 0.44), 5: rgb(0.34, 0.56, 0.32), 6: rgb(0.95, 0.83, 0.60),
            8: rgb(0.79, 0.77, 0.80), 10: rgb(0.67, 0.65, 0.69), 21: rgb(0.50, 0.35, 0.26),
            22: rgb(0.92, 0.87, 0.77), 23: rgb(0.86, 0.77, 0.62), 24: rgb(0.80, 0.42, 0.30),
            27: rgb(0.66, 0.70, 0.34), 48: rgb(0.29, 0.41, 0.28), 49: rgb(0.43, 0.30, 0.24),
        ],
        greyPaper: rgb(1.00, 0.93, 0.85, 1.05), greyPage: 0,
        haze: SIMD3(235, 1.35, 0.5),
        lightSteps: 0, cutShadows: 0, strokes: 0, washes: 0,
        cloudShape: SIMD4(1.55, 0.30, 1.0, 0),
        sunSize: 5.2, sunGlow: 0.9, sparkle: 0.8, colour: 1.04, shadowReach: 20)

    /// You walked into the pages of a painted book.
    static let pictureBook = Look(
        id: "picture-book", name: "Picture Book",
        sun:       [rgb(1.00, 0.95, 0.80, 1.12), rgb(1.00, 0.70, 0.52, 1.75), rgb(0, 0, 0)],
        sky:       [rgb(0.58, 0.62, 0.94, 0.66), rgb(0.60, 0.48, 0.88, 0.66), rgb(0.36, 0.42, 0.86, 0.39)],
        bounce:    [rgb(0.66, 0.60, 0.72, 0.55), rgb(0.80, 0.50, 0.66, 0.50), rgb(0.30, 0.30, 0.58, 0.24)],
        zenith:    [rgb(0.24, 0.62, 0.80), rgb(0.35, 0.29, 0.62), rgb(0.09, 0.10, 0.28)],
        mid:       [rgb(0.52, 0.81, 0.85), rgb(0.86, 0.48, 0.64), rgb(0.17, 0.20, 0.42)],
        horizon:   [rgb(0.97, 0.94, 0.82), rgb(1.00, 0.78, 0.58), rgb(0.32, 0.32, 0.56)],
        glow:      [rgb(1.00, 0.95, 0.76), rgb(1.00, 0.70, 0.44), rgb(0.40, 0.40, 0.62)],
        cloudLit:  [rgb(1.00, 0.98, 0.92), rgb(1.00, 0.82, 0.72), rgb(0.38, 0.40, 0.62)],
        cloudDim:  [rgb(0.62, 0.71, 0.89), rgb(0.66, 0.40, 0.66), rgb(0.19, 0.21, 0.42)],
        grass:     [rgb(0.25, 0.56, 0.47), rgb(0.35, 0.64, 0.47), rgb(0.56, 0.73, 0.48)],
        deepWater: rgb(0.13, 0.47, 0.66), shallowWater: rgb(0.36, 0.74, 0.76),
        leafSun:   rgb(0.92, 0.86, 0.50, 0.28), leafGreen: 0.65,
        shade:     rgb(0.42, 0.34, 0.60, 0.05),
        blocks: [
            1: rgb(0.42, 0.69, 0.46), 2: rgb(0.76, 0.56, 0.52), 3: rgb(0.68, 0.70, 0.80),
            4: rgb(0.84, 0.65, 0.50), 5: rgb(0.25, 0.58, 0.46), 6: rgb(0.98, 0.88, 0.68),
            8: rgb(0.78, 0.77, 0.86), 10: rgb(0.62, 0.62, 0.75), 21: rgb(0.52, 0.36, 0.38),
            22: rgb(0.96, 0.92, 0.86), 23: rgb(0.95, 0.82, 0.64), 24: rgb(0.93, 0.47, 0.43),
            27: rgb(0.52, 0.72, 0.42), 48: rgb(0.18, 0.45, 0.45), 49: rgb(0.45, 0.31, 0.35),
        ],
        greyPaper: rgb(1.00, 0.985, 0.95, 1.16), greyPage: 1,
        haze: SIMD3(260, 1.45, 0),
        lightSteps: 1, cutShadows: 1, strokes: 1, washes: 1,
        cloudShape: SIMD4(1.1, 0.05, 1.0, 1),
        sunSize: 5.6, sunGlow: 0.6, sparkle: 0.8, colour: 1.10, shadowReach: 14)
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
