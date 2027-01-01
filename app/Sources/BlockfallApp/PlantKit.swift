import Metal
import simd

/// The small things on the ground, as each hand makes them (#369): flowers, tufts, bushes, pebbles,
/// sticks. Classic keeps the models it always had. A model has at most five parts.
final class PlantKit {
    enum Hand: Int, CaseIterable { case classic, clean, felt, paper }
    /// `colour.x` below zero asks the shader for a colour of the place: see lkPropColor.
    struct Part { let at, half, colour: SIMD3<Float>; let shape: Float }

    let table: MTLBuffer, corners: PlantCorners
    /// Corners of one part, and of the whole model, for every row of Renderer.propTypeRows. Then twice more
    /// for the leaves of oak and birch within reach, which are rounder.
    let each: [Int], counts: [Int]

    /// For comparing: trees and plants as they were before packs.
    static var asBefore = false
    /// And without the rounder crowns close by.
    static var roundNear = true
    private static let lock = NSLock()
    nonisolated(unsafe) private static var made: [Int: PlantKit] = [:]
    static func of(_ look: Look?, _ device: MTLDevice) -> PlantKit {
        let hand = look.map { Hand(rawValue: Int($0.leaves) + 1) ?? .clean } ?? .classic, asked = asBefore ? .classic : hand
        lock.lock(); defer { lock.unlock() }
        if let kit = made[asked.rawValue], kit.table.device === device { return kit }
        let kit = PlantKit(device, asked); made[asked.rawValue] = kit; return kit
    }

    private init(_ device: MTLDevice, _ hand: Hand) {
        let rows = Renderer.propTypeRows, slots = Renderer.propMaxCuboids
        let models = rows.map { type -> [Part] in
            if hand != .classic, let m = PlantKit.model(type, hand) { return m }
            return Renderer.propModel(type).map { Part(at: $0.0, half: $0.1, colour: $0.2, shape: Renderer.propPartShape(type)) }
        }
        var parts = [PropCuboidGPU](repeating: PropCuboidGPU(cx: 0, cy: 0, cz: 0, hx: 0, hy: 0, hz: 0, r: 0, g: 0, b: 0), count: rows.count * slots)
        for (row, model) in models.enumerated() { for (s, p) in model.prefix(slots).enumerated() {
            parts[row * slots + s] = PropCuboidGPU(cx: p.at.x, cy: p.at.y, cz: p.at.z, hx: p.half.x, hy: p.half.y, hz: p.half.z, r: p.colour.x, g: p.colour.y, b: p.colour.z, shape: p.shape)
        } }
        let usual = zip(rows, models).map { type, model in
            if model.first.map({ $0.shape == Renderer.propPartShape(type) }) == true, Set(model.map(\.shape)).count == 1 { return Renderer.propRowVertsPerShape[rows.firstIndex(of: type)!] }
            return model.contains { $0.shape == 1 && $0.half.max() > 0.24 } ? 144 : 72       // a big ball gets more corners
        }
        let close = [5, 27].map { type in models[rows.firstIndex(of: type)!] }
        each = usual + close.map { _ in hand == .classic ? 144 : 192 }
        counts = zip(models + close, each).map { min($0.count, slots) * $1 }
        corners = PlantCorners(device, shapes: (models + close).map { $0.prefix(slots).map { Int($0.shape) } }, each: each)
        table = device.makeBuffer(bytes: parts, length: parts.count * MemoryLayout<PropCuboidGPU>.stride, options: .storageModeShared)!
    }

    // ---- the models ----
    private static func ball(_ x: Float, _ y: Float, _ z: Float, _ r: Float, _ h: Float, _ c: SIMD3<Float>, long: Float? = nil) -> Part { Part(at: SIMD3(x, y, z), half: SIMD3(long ?? r, h, r), colour: c, shape: 1) }
    private static func spike(_ x: Float, _ z: Float, _ r: Float, _ h: Float, _ c: SIMD3<Float>) -> Part { Part(at: SIMD3(x, h, z), half: SIMD3(r, h, r), colour: c, shape: 2) }
    private static func rod(_ x: Float, _ y: Float, _ z: Float, _ r: Float, _ h: Float, _ c: SIMD3<Float>) -> Part { Part(at: SIMD3(x, y, z), half: SIMD3(r, h, r), colour: c, shape: 3) }

    private static func model(_ type: UInt32, _ hand: Hand) -> [Part]? {
        let felt = hand == .felt, paper = hand == .paper
        func grass(_ k: Float) -> SIMD3<Float> { SIMD3(-1, k, 0) }
        func leaf(_ k: Float) -> SIMD3<Float> { SIMD3(-2, k, 0) }
        let bloom = SIMD3<Float>(-3, 1, 0), pale = SIMD3<Float>(-3, 1.25, 0), cap = SIMD3<Float>(-4, 1, 0)
        let cream = SIMD3<Float>(0.99, 0.95, 0.84), gold = SIMD3<Float>(1.0, 0.80, 0.28)
        let stone: SIMD3<Float> = felt ? SIMD3(0.66, 0.62, 0.60) : paper ? SIMD3(0.72, 0.71, 0.86) : SIMD3(0.76, 0.80, 0.88)
        let bark: SIMD3<Float> = felt ? SIMD3(0.58, 0.39, 0.25) : paper ? SIMD3(0.64, 0.42, 0.44) : SIMD3(0.70, 0.52, 0.38)
        let berry: SIMD3<Float> = felt ? SIMD3(0.84, 0.32, 0.20) : paper ? SIMD3(0.96, 0.42, 0.48) : SIMD3(0.96, 0.30, 0.36)
        switch type {
        case 36, 37:
            // A button on a thread; or petals around a yellow middle.
            if felt { return [rod(0.5, 0.20, 0.5, 0.030, 0.20, grass(0.8)), rod(0.5, 0.42, 0.5, 0.165, 0.032, bloom), rod(0.5, 0.455, 0.5, 0.085, 0.020, cream), ball(0.62, 0.05, 0.5, 0.07, 0.035, grass(1.05), long: 0.11)] }
            return [rod(0.5, 0.20, 0.5, 0.022, 0.20, grass(0.85)), ball(0.5, 0.41, 0.5, paper ? 0.19 : 0.175, 0.055, bloom), ball(0.5, 0.45, 0.5, 0.115, 0.045, pale), ball(0.5, 0.485, 0.5, 0.055, 0.040, gold), ball(0.61, 0.07, 0.5, 0.055, 0.025, grass(1.1), long: 0.12)]
        case 39:
            if felt { return [rod(0.5, 0.13, 0.5, 0.075, 0.13, cream), ball(0.5, 0.30, 0.5, 0.215, 0.110, cap), ball(0.44, 0.395, 0.56, 0.045, 0.025, cream), ball(0.58, 0.375, 0.42, 0.040, 0.025, cream)] }
            return [rod(0.5, 0.14, 0.5, 0.060, 0.14, cream), ball(0.5, 0.30, 0.5, 0.200, 0.130, cap), ball(0.42, 0.395, 0.56, 0.045, 0.030, cream), ball(0.60, 0.380, 0.46, 0.038, 0.030, cream), ball(0.48, 0.385, 0.38, 0.034, 0.028, cream)]
        case 38:
            let places: [(Float, Float, Float)] = [(0.50, 0.50, 0.36), (0.34, 0.57, 0.26), (0.66, 0.45, 0.29), (0.47, 0.33, 0.21), (0.58, 0.68, 0.23)]
            // Threads of thick yarn stand up straight, blades come to a point.
            return places.enumerated().map { i, p in felt ? rod(p.0, p.2 * 0.80, p.1, 0.040, p.2 * 0.80, grass(0.84 + Float(i) * 0.08)) : spike(p.0, p.1, paper ? 0.095 : 0.075, p.2, grass(0.88 + Float(i) * 0.07)) }
        case 41:
            return [ball(0.47, 0.09, 0.50, felt ? 0.20 : 0.18, felt ? 0.10 : 0.12, stone, long: 0.24), ball(0.72, 0.06, 0.40, 0.105, 0.075, stone * 0.90), ball(0.60, 0.05, 0.72, 0.075, 0.055, stone * 1.10)]
        case 42:
            if felt { return [ball(0.50, 0.30, 0.50, 0.36, 0.33, leaf(0.95)), ball(0.27, 0.15, 0.66, 0.16, 0.15, leaf(1.15)), ball(0.34, 0.47, 0.76, 0.062, 0.062, berry), ball(0.82, 0.36, 0.42, 0.066, 0.066, berry), ball(0.50, 0.63, 0.44, 0.060, 0.060, berry)] }
            return [ball(0.46, 0.26, 0.46, 0.32, 0.28, leaf(0.92)), ball(0.66, 0.20, 0.64, 0.23, 0.22, leaf(1.16)), ball(0.45, 0.49, 0.54, 0.22, 0.17, leaf(1.06)), ball(0.34, 0.33, 0.74, 0.060, 0.060, berry), ball(0.80, 0.36, 0.50, 0.060, 0.060, berry)]
        case 43:
            let stalk = grass(0.80), tip: SIMD3<Float> = felt ? SIMD3(0.56, 0.34, 0.20) : SIMD3(0.55, 0.36, 0.26)
            return [rod(0.44, 0.80, 0.50, felt ? 0.045 : 0.032, 0.80, stalk), rod(0.60, 0.62, 0.44, felt ? 0.040 : 0.028, 0.62, stalk), ball(0.44, 1.62, 0.50, 0.085, 0.24, tip), ball(0.60, 1.26, 0.44, 0.075, 0.19, tip * 1.12), spike(0.52, 0.62, 0.060, 0.55, grass(1.05))]
        case 44:
            let c: SIMD3<Float> = felt ? SIMD3(0.42, 0.55, 0.30) : paper ? SIMD3(0.28, 0.62, 0.52) : SIMD3(0.38, 0.70, 0.42)
            return [ball(0.50, 0.44, 0.50, 0.22, 0.54, c), ball(0.72, 0.44, 0.50, 0.09, 0.075, c, long: 0.16), ball(0.82, 0.56, 0.50, 0.085, 0.17, c * 1.06), ball(0.28, 0.62, 0.50, 0.09, 0.070, c, long: 0.16), ball(0.19, 0.75, 0.50, 0.085, 0.17, c * 1.06)]
        case 45:
            return [ball(0.50, 0.06, 0.50, 0.16, 0.065, SIMD3(0.99, 0.88, 0.82), long: 0.14), ball(0.50, 0.10, 0.43, 0.09, 0.060, SIMD3(0.97, 0.74, 0.72))]
        case 46:
            return [rod(0.48, 0.035, 0.50, 0.40, 0.022, leaf(1.05)), rod(0.80, 0.045, 0.20, 0.16, 0.020, leaf(1.25)), ball(0.40, 0.09, 0.60, 0.10, 0.060, SIMD3(0.99, 0.72, 0.80)), ball(0.40, 0.13, 0.60, 0.050, 0.045, gold)]
        case 47:
            return [ball(0.50, 0.06, 0.46, 0.065, 0.060, bark, long: 0.38), ball(0.38, 0.06, 0.62, 0.050, 0.048, bark * 0.86, long: 0.19), ball(0.84, 0.065, 0.46, 0.045, 0.045, SIMD3(0.93, 0.78, 0.58))]
        default: return nil
        }
    }
}
