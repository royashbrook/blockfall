import CBlockcore
import Foundation
import simd

private typealias V = SIMD3<Float>
private func turned(_ a: Float, _ x: Float, _ y: Float, _ z: Float) -> simd_quatf { simd_quatf(angle: a, axis: SIMD3(x, y, z)) }
private func pitch(_ a: Float) -> simd_quatf { turned(a, 1, 0, 0) }
private func roll(_ a: Float) -> simd_quatf { turned(a, 0, 0, 1) }
private func yaw(_ a: Float) -> simd_quatf { turned(a, 0, 1, 0) }

/// Animals (#362): each one known from its outline alone, by one thing it has more of than others.
final class Animals {
    private let figures: Figures
    private let necker: Int, others: [UInt32: Int]
    /// The kinds of bf_entity_draw that are modelled here.
    static let kinds: Set<UInt32> = [0, 1, 3, 8, 10, 12]

    // ---- the long-necked one: all neck, with a coat like dry earth ---------

    private enum N {
        static let legX: Float = 0.120, front: Float = 0.185, back: Float = -0.225
        static let root = V(0, 0.76, 0.215), bend = V(0, 1.16, 0.345), nape = V(0, 1.58, 0.330), head = V(0, 1.655, 0.405)
        static let hips = [V(legX, 0.52, front), V(-legX, 0.52, front), V(legX, 0.52, back), V(-legX, 0.52, back)]
        static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.64, 0)), .init(parent: 0, at: root), .init(parent: 14, at: nape)]
            + hips.enumerated().flatMap { i, h in [Pose.Joint(parent: 0, at: h), Pose.Joint(parent: 3 + i * 2, at: V(h.x, 0.30, h.z))] }
            + [.init(parent: 0, at: V(0, 0.76, -0.37)), .init(parent: 2, at: head + V(0.09, 0.06, -0.04)), .init(parent: 2, at: head + V(-0.09, 0.06, -0.04)),
               .init(parent: 1, at: bend)]
        static let order = Pose.order(joints)
        static let spine = [Bone(id: 0, a: V(0, 0.68, 0.14), b: V(0, 0.66, -0.20)), Bone(id: 1, a: root + V(0, 0.08, 0.02), b: bend), Bone(id: 14, a: bend, b: nape),
                            Bone(id: 2, a: head, b: head + V(0, -0.02, 0.12))]
        static let legs = hips.enumerated().flatMap { i, h in [Bone(id: 3 + i * 2, a: h, b: V(h.x, 0.30, h.z)), Bone(id: 4 + i * 2, a: V(h.x, 0.30, h.z), b: V(h.x, 0.02, h.z))] }
        static let ears = [Bone(id: 12, a: head + V(0.10, 0.07, -0.04), b: head + V(0.20, 0.09, -0.05)), Bone(id: 13, a: head + V(-0.10, 0.07, -0.04), b: head + V(-0.20, 0.09, -0.05))]

        static func body(_ p: V) -> Float {
            let m = Clay.mirror(p)
            var d = Clay.rod(p, V(0, 0.685, 0.13), V(0, 0.665, -0.195), 0.178, 0.186)
            var n = Clay.rod(p, root, bend, 0.128, 0.084)
            n = Clay.join(n, Clay.rod(p, bend, nape, 0.084, 0.070), 0.06)
            d = Clay.join(d, n, 0.16)
            for z in [front, back] {
                d = Clay.join(d, Clay.rod(m, V(legX * 0.78, 0.60, z), V(legX, 0.31, z), 0.098, 0.058), 0.08)
                d = Clay.join(d, Clay.rod(m, V(legX, 0.31, z), V(legX, 0.09, z), 0.058, 0.054), 0.02)
            }
            var h = Clay.ball(p, head, V(0.112, 0.108, 0.118))
            h = Clay.join(h, Clay.ball(p, head + V(0, -0.034, 0.130), V(0.088, 0.072, 0.092)), 0.06)
            d = Clay.join(d, h, 0.06)
            let q = roll(0.30).inverse.act(m - head - V(0.158, 0.078, -0.045))
            return Clay.join(d, Clay.ball(q, .zero, V(0.078, 0.034, 0.046)), 0.025)
        }
        static func muzzle(_ p: V) -> Float { Clay.cut(body(p) - 0.007, 0.150 - (p.z - head.z) - (head.y - p.y) * 0.30, 0.02) }
        static func horns(_ p: V) -> Float {
            let m = Clay.mirror(p), a = head + V(0.046, 0.085, -0.020), b = a + V(0.012, 0.092, -0.008)
            return Clay.join(Clay.rod(m, a, b, 0.020, 0.018), simd_distance(m, b) - 0.033, 0.018)
        }
        static func hooves(_ p: V) -> Float {
            let m = Clay.mirror(p)
            var d: Float = 1
            for z in [front, back] { d = min(d, Clay.rod(m, V(legX, 0.090, z), V(legX, 0.030, z + 0.010), 0.060, 0.074)) }
            return Clay.cut(d, p.y - 0.004, 0.02)
        }
        static func mane(_ p: V) -> Float {
            var d: Float = 1
            for i in 0..<9 {
                let t = Float(i) / 8, a = t < 0.5 ? simd_mix(root, bend, V(repeating: t * 2)) : simd_mix(bend, nape, V(repeating: t * 2 - 1))
                d = Clay.join(d, simd_distance(p, a + V(0, 0.055, -0.100 + 0.028 * t)) - 0.043 + 0.006 * t, 0.035)
            }
            let tail = Clay.join(Clay.rod(p, V(0, 0.76, -0.355), V(0, 0.52, -0.435), 0.024, 0.018), Clay.ball(p, V(0, 0.455, -0.445), V(0.038, 0.070, 0.038)), 0.03)
            return min(d, tail)
        }
        static func model() -> Figures.Model {
            let low = V(-0.27, -0.02, -0.50), high = V(0.27, 1.90, 0.68), tail = Bone(id: 11, a: V(0, 0.72, -0.37), b: V(0, 0.44, -0.44))
            return Figures.Model(surfaces: [
                Surface(colour: 0, bones: spine + legs + ears, low: low, high: high, step: 0.034, shape: body, face: true),
                Surface(colour: 1, bones: [spine[3]], low: head + V(-0.14, -0.15, 0.02), high: head + V(0.14, 0.08, 0.26), step: 0.022, shape: muzzle, face: true),
                Surface(colour: 5, bones: [spine[3]], low: head + V(-0.12, 0.04, -0.09), high: head + V(0.12, 0.24, 0.06), step: 0.021, shape: horns, thin: true),
                Surface(colour: 3, bones: legs, low: V(-0.22, -0.02, -0.33), high: V(0.22, 0.18, 0.31), step: 0.027, shape: hooves),
                Surface(colour: 4, bones: spine + [tail], low: V(-0.08, 0.36, -0.52), high: V(0.08, 1.72, 0.40), step: 0.030, shape: mane),
            ], whole: body)
        }
    }

    init(_ figures: Figures) {
        self.figures = figures
        necker = figures.add([N.model()])
        let first = figures.add([Hopper.model(), Chick.model(), Stag.model(), Bear.model(), Ram.model()])
        others = [0: first, 8: first + 1, 10: first + 2, 12: first + 3, 3: first + 4]
        if ProcessInfo.processInfo.environment["BF_PEOPLE_COUNT"] != nil { for (k, n) in [1: necker].merging(others, uniquingKeysWith: { a, _ in a }) { print("PIECE animal \(k): \(figures.size(n)) triangles") } }
    }

    /// Four legs in the order of a slow walk, one after the other. `at` is the first of a leg's two bones.
    private static func walk(_ p: inout Pose, _ step: Float, _ much: Float, stride: Float) {
        for (i, late) in [Float(0.0), 0.5, 0.75, 0.25].enumerated() {
            let t = step + late * 2 * .pi, a = sin(t), fold = max(0, cos(t))
            p.turn[3 + i * 2] = pitch((-a * stride - fold * 0.18) * much)
            p.turn[4 + i * 2] = pitch((i < 2 ? fold * 0.95 : -fold * 0.30 + 0.04 + fold * 0.75) * much)
        }
    }

    /// Coats by kind: fur, light parts, feet, tail or buds, horns or nose, pattern. A species always has the same.
    private static let coats: [UInt32: [(V, V, V, V, V, V)]] = [
        0: [(V(0.72, 0.52, 0.38), V(0.97, 0.82, 0.76), V(0.60, 0.42, 0.30), V(0.99, 0.95, 0.88), V(0.9, 0.5, 0.5), V(0.60, 0.42, 0.30)),
            (V(0.93, 0.93, 0.96), V(0.98, 0.80, 0.82), V(0.80, 0.82, 0.90), V(1, 1, 1), V(0.9, 0.5, 0.5), V(0.80, 0.82, 0.90)),
            (V(0.55, 0.55, 0.66), V(0.93, 0.80, 0.84), V(0.44, 0.44, 0.55), V(0.92, 0.92, 0.97), V(0.9, 0.5, 0.5), V(0.44, 0.44, 0.55))],
        8: [(V(0.99, 0.80, 0.30), V(1.00, 0.94, 0.72), V(0.93, 0.50, 0.22), V(0.95, 0.42, 0.34), V(0.95, 0.55, 0.20), V(0.96, 0.66, 0.24)),
            (V(0.93, 0.62, 0.48), V(1.00, 0.90, 0.80), V(0.90, 0.56, 0.22), V(0.40, 0.56, 0.72), V(0.95, 0.55, 0.20), V(0.80, 0.44, 0.34)),
            (V(0.60, 0.78, 0.86), V(0.97, 0.97, 0.93), V(0.93, 0.56, 0.24), V(0.98, 0.78, 0.34), V(0.95, 0.55, 0.20), V(0.40, 0.58, 0.72))],
        10: [(V(0.80, 0.52, 0.32), V(0.99, 0.92, 0.80), V(0.34, 0.23, 0.18), V(0.96, 0.62, 0.66), V(0.58, 0.40, 0.27), V(0.99, 0.90, 0.74)),
             (V(0.52, 0.46, 0.56), V(0.92, 0.88, 0.90), V(0.27, 0.23, 0.30), V(0.58, 0.80, 0.62), V(0.44, 0.36, 0.38), V(0.84, 0.80, 0.90)),
             (V(0.66, 0.42, 0.28), V(0.98, 0.88, 0.74), V(0.30, 0.20, 0.16), V(0.99, 0.80, 0.40), V(0.50, 0.35, 0.24), V(0.95, 0.82, 0.62))],
        3: [(V(0.44, 0.34, 0.32), V(0.80, 0.66, 0.56), V(0.20, 0.15, 0.15), V(0.97, 0.93, 0.85), V(0.86, 0.68, 0.42), V(1, 1, 1)),
            (V(0.34, 0.30, 0.42), V(0.70, 0.62, 0.70), V(0.18, 0.15, 0.20), V(0.72, 0.70, 0.84), V(0.93, 0.76, 0.46), V(1, 1, 1)),
            (V(0.52, 0.36, 0.28), V(0.88, 0.72, 0.58), V(0.22, 0.16, 0.14), V(0.90, 0.78, 0.62), V(0.72, 0.54, 0.36), V(1, 1, 1))],
        12: [(V(0.56, 0.37, 0.25), V(0.90, 0.74, 0.55), V(0.40, 0.26, 0.18), V(0.40, 0.26, 0.18), V(0.17, 0.12, 0.12), V(0.48, 0.31, 0.21)),
             (V(0.40, 0.31, 0.30), V(0.84, 0.70, 0.56), V(0.28, 0.21, 0.21), V(0.28, 0.21, 0.21), V(0.14, 0.11, 0.12), V(0.33, 0.25, 0.25)),
             (V(0.74, 0.55, 0.37), V(0.97, 0.86, 0.68), V(0.55, 0.39, 0.26), V(0.55, 0.39, 0.26), V(0.20, 0.14, 0.12), V(0.66, 0.48, 0.32))],
    ]

    /// Hopper, chick, stag and bear.
    func show(_ kind: UInt32, _ now: People.Doing, species: SIMD3<Float>, in pack: Pack, world: simd_float4x4, at: SIMD4<Float>, away: Float) {
        guard let model = others[kind], let coats = Animals.coats[kind] else { return }
        var f = Figure(), p = Pose(), d = now
        let m = pack.movement, made = pack.stuff
        if m.pictures > 0 {
            func hold(_ x: Float, _ by: Float) -> Float { (x / by + d.hash).rounded(.down) * by }
            d.clock = hold(d.clock, 1 / m.pictures); d.step = hold(d.step, 11.2 / m.pictures)
        }
        let sum = species.x * 3.1 + species.y * 7.7 + species.z * 13.3, c = coats[Int(abs(sum) * 97) % coats.count]
        f.at = at
        f.paint([0: c.0, 1: c.1, 2: c.5, 3: c.2, 4: c.3, 5: c.4, 7: V(0.12, 0.09, 0.09), 8: kind == 0 ? V(0.86, 0.42, 0.42) : V(0.30, 0.18, 0.15), 10: c.5])
        if kind == 12 { f.paint([8: V(0.25, 0.15, 0.13)]) }
        made.dress(&f, animal: kind)
        let t = d.clock + d.hash * 20, still = 1 - d.walk, w = d.walk, half = d.step * 0.5
        f.gaze = SIMD4(0, 0, 1 - pow(abs(sin(d.clock * 0.45 + d.hash)), 70), 2); f.brow.z = 0
        func flick(_ rate: Float, _ shift: Float) -> Float { pow(abs(sin(t * rate + shift)), 24) }
        let look = sin(t * 0.37) * 0.40 * still, up = abs(cos(d.step))
        let breath = sin(t * 1.3) * 0.010 * m.idle
        var joints: [Pose.Joint], lift: Float = 0, press = (0.5 - up) * m.squash * w
        switch kind {
        case 0:                             // It sits, and then it goes in leaps.
            joints = Hopper.joints
            f.head = SIMD4(Hopper.head, 0.200); f.eyes = SIMD4(0.68, 0.20, 0.72, 0.29); f.mouth = SIMD4(0.20, 0.16, 0.86, -0.46)
            let leap = max(0, sin(half)), air = leap * w, land = max(0, -sin(half)) * w
            lift = air * 0.24 * (0.5 + 0.5 * m.bounce); press = land * (0.45 + 0.55 * m.squash) - air * 0.5 * (0.3 + m.squash)
            p.turn[0] = pitch((-cos(half) * 0.20 * leap * 2) * w + 0.04 * still)
            for i in [3, 5] { p.turn[i] = pitch(-air * 0.9 * m.stride + still * sin(t * 2.2) * 0.04) }
            for i in [7, 9] { p.turn[i] = pitch(air * 1.15 * m.stride) }
            let munch = still * simd_smoothstep(0.2, 0.7, sin(t * 0.5)) * sin(t * 9) * 0.03
            p.turn[2] = pitch(munch - 0.05 * air) * yaw(look)
            let late = cos(half - m.softness * 0.9) * w
            p.turn[12] = pitch(-air * 0.55 + late * 0.22) * roll(-0.05 - flick(0.8, 0) * 0.30); p.turn[13] = pitch(-air * 0.55 + late * 0.22) * roll(0.05 + flick(0.67, 1) * 0.30)
            p.turn[14] = pitch(-air * 0.35 + late * 0.30 * (1 + m.softness)); p.turn[15] = pitch(still * 0.85 - air * 0.35 + late * 0.30) * roll(still * 0.55)       // one ear hangs over while it sits
            p.size[11] = V(repeating: 1 + flick(1.1, 2) * 0.10)
        case 8:                             // It waddles, and pecks.
            joints = Chick.joints
            f.head = SIMD4(0, 0.68, 0.05, 0.240); f.eyes = SIMD4(0.64, 0.24, 0.72, 0.20); f.mouth = SIMD4(0.2, 0.1, 9, 0)
            let peck = still * simd_smoothstep(0.62, 0.80, sin(t * 0.31)), tap = peck * max(0, sin(t * 7)) * 0.5
            lift = up * 0.05 * m.bounce * w
            p.turn[0] = pitch(peck * 0.55 + tap * 0.5) * roll(sin(d.step) * (0.16 + 0.10 * m.tilt) * w)
            p.turn[2] = yaw(look * 0.6) * pitch(tap * 0.2)
            for (i, s) in [(3, Float(1)), (5, -1)] { p.turn[i] = pitch(-sin(d.step) * s * 0.85 * m.stride * w - (peck * 0.55 + tap * 0.5)); p.turn[i + 1] = pitch(max(0, cos(d.step) * s) * 0.9 * w) }
            let flap = max(0, sin(t * 0.9) - 0.93) * 14 * still
            for (i, s) in [(12, Float(1)), (13, -1)] { p.turn[i] = roll(s * (0.06 + abs(sin(d.step)) * 0.30 * w + flap * abs(sin(t * 16)) * 0.9)) }
            p.turn[14] = pitch(-cos(d.step * 2 - m.softness) * 0.28 * w + sin(t * 1.7) * 0.06) * roll(sin(t * 1.1) * 0.06)
        case 10:
            joints = Stag.joints
            f.head = SIMD4(Stag.head, 0.115); f.eyes = SIMD4(0.80, 0.18, 0.60, 0.29); f.mouth = SIMD4(0.34, 0.14, 1.45, -0.74); f.coat = SIMD4(7, 9.0, 0.70, 1.02)
            let graze = still * simd_smoothstep(0.50, 0.82, sin(t * 0.21 + 2))
            Animals.walk(&p, d.step, w, stride: 0.46 * m.stride)
            lift = -up * 0.014 * w + (m.bounce - 1) * up * 0.05 * w
            p.turn[1] = pitch(graze * 1.55 + sin(d.step * 2) * 0.05 * w + sin(t * 0.6) * 0.03); p.turn[2] = pitch(-graze * 0.55 + graze * sin(t * 5) * 0.06) * yaw(look * (1 - graze))
            p.turn[11] = pitch(-flick(0.9, 3) * 0.6) * yaw(sin(t * 6) * 0.2 * flick(0.4, 0))
            p.turn[12] = roll(flick(0.8, 0) * 0.45); p.turn[13] = roll(-flick(0.67, 1) * 0.45)
        case 3:                             // Short quick steps. Before it runs at a gate it lowers its horns, and it calls the others with its head up.
            joints = Ram.joints
            f.head = SIMD4(Ram.head, 0.205); f.eyes = SIMD4(0.70, 0.20, 0.72, 0.19); f.mouth = SIMD4(0.30, 0.16, 0.98, -0.84); f.brow.z = 0
            let charge = now.action == 18 ? now.progress : 0, rally = now.action == 19 ? sin(t * 2.2) * 0.5 + 0.5 : 0, calm = charge > 0 || rally > 0 ? 0 : still
            let chew = calm * simd_smoothstep(-0.2, 0.4, sin(t * 0.33)) * sin(t * 5)
            Animals.walk(&p, d.step * 1.1, charge > 0 ? 0 : w, stride: 0.44 * m.stride)
            p.turn[0] = pitch(charge * 0.26) * roll(cos(d.step * 1.1) * (0.06 + 0.05 * m.tilt) * w); press += charge * 0.5
            for i in [3, 5, 7, 9] { p.turn[i] = p.turn[i] * pitch(-charge * 0.26) }
            lift = up * 0.030 * m.bounce * w
            p.turn[1] = pitch(charge * 0.50 - rally * 0.45 + sin(d.step * 2.2) * 0.05 * w) * yaw(look * 0.5 * calm); p.turn[2] = pitch(charge * 0.20 - rally * 0.20 + chew * 0.03) * yaw(look * 0.4 * calm) * roll(chew * 0.025)
            p.turn[12] = roll(-flick(0.8, 0) * 0.5); p.turn[13] = roll(flick(0.67, 1) * 0.5)
        default:                            // Slow and heavy, its shoulders roll from side to side.
            joints = Bear.joints
            f.head = SIMD4(Bear.head, 0.215); f.eyes = SIMD4(0.47, 0.30, 0.86, 0.135); f.mouth = SIMD4(0.20, 0.14, 1.05, -0.56)
            let sniff = still * simd_smoothstep(0.45, 0.80, sin(t * 0.27 + 1))
            Animals.walk(&p, d.step * 0.8, w, stride: 0.36 * m.stride)
            p.turn[0] = roll(cos(d.step * 0.8) * (0.05 + 0.06 * m.tilt) * w) * yaw(sin(d.step * 0.8) * 0.05 * w); lift = (m.bounce - 1) * up * 0.03 * w
            p.turn[1] = pitch(sniff * 0.42 + sin(d.step * 1.6) * 0.05 * w) * yaw(look * 0.5); p.turn[2] = pitch(sniff * 0.15 + sniff * sin(t * 4) * 0.05) * yaw(look * 0.5)
            p.turn[12] = roll(-flick(0.8, 0) * 0.3); p.turn[13] = roll(flick(0.67, 1) * 0.3)
        }
        f.dress(made)
        for i in 4...10 where i % 2 == 0 && kind >= 10 { p.turn[i] = simd_slerp(simd_quatf(ix: 0, iy: 0, iz: 0, r: 1), p.turn[i], min(1, m.bend)) }
        if kind >= 10 { p.turn[0] = p.turn[0] * roll(cos(d.step) * 0.08 * m.tilt * w); let late = sin(d.step - m.softness * 1.2); p.turn[2] = p.turn[2] * pitch(late * 0.10 * m.softness * w) }
        p.move[0].y += lift
        p.size[0] *= V((1 + press * 0.16 + breath) * made.width, 1 - press * 0.20, 1 + press * 0.10 + breath)
        if kind == 0 || kind == 12 { p.size[2] *= V(repeating: made.head) }
        let bones = p.bones(joints, Pose.order(joints), in: world), at0 = bones[0] * SIMD4(0, 0.5, 0, 1), ahead = bones[0] * SIMD4(0, 0, 1, 0)
        f.middle = SIMD4(at0.x, at0.y, at0.z, 0); f.front = SIMD4(simd_normalize(SIMD3(ahead.x, ahead.y, ahead.z)), 0)
        figures.show(f, bones: bones, models: [model], away: away)
    }

    func show(_ now: People.Doing, in pack: Pack, world: simd_float4x4, at: SIMD4<Float>, away: Float) {
        var f = Figure(), p = Pose(), d = now
        let m = pack.movement, made = pack.stuff
        if m.pictures > 0 {                 // a flip book: every pose stays for a moment
            func hold(_ x: Float, _ by: Float) -> Float { (x / by + d.hash).rounded(.down) * by }
            d.clock = hold(d.clock, 1 / m.pictures); d.step = hold(d.step, 11.2 / m.pictures)
        }
        f.at = at
        f.head = SIMD4(N.head, 0.112)
        f.eyes = SIMD4(0.66, 0.30, 0.74, 0.27); f.mouth = SIMD4(0.42, 0.20, 1.45, -0.66); f.gaze = SIMD4(0, 0, 1 - pow(abs(sin(d.clock * 0.45 + d.hash)), 70), 2); f.brow.z = 0
        f.coat = SIMD4(1, 7.2, 0.42, 1.52)
        f.dress(made)
        f.paint([0: V(0.95, 0.76, 0.46), 1: V(0.98, 0.90, 0.78), 3: V(0.32, 0.22, 0.17), 4: V(0.50, 0.29, 0.16), 5: V(0.45, 0.27, 0.16), 7: V(0.13, 0.09, 0.08), 8: V(0.42, 0.24, 0.18), 10: V(0.72, 0.42, 0.20)])
        made.dress(&f, animal: 1)
        // It looks about up there, and now and then bends all the way down for a bite.
        let t = d.clock + d.hash * 20, still = 1 - d.walk
        let bite = still * simd_smoothstep(0.55, 0.85, sin(t * 0.23)), breath = sin(t * 1.3)
        p.size[0] = V((1 + breath * 0.008 * m.idle) * made.width, 1, 1)
        p.turn[1] = pitch(bite * 1.55 + sin(t * 0.6) * 0.03 + sin(d.step * 2) * 0.05 * d.walk) * roll(sin(t * 0.41) * 0.05)
        p.turn[14] = pitch(bite * 0.62 + sin(t * 0.6 - 0.8) * 0.04) * yaw(sin(t * 0.37) * 0.22 * (1 - bite))
        p.turn[2] = pitch(0.10 - bite * 0.55 + bite * sin(t * 5) * 0.07) * yaw(sin(t * 0.37 - 0.4) * 0.35 * (1 - bite))
        p.turn[11] = roll(sin(t * 1.9) * 0.35) * pitch(0.05)
        let flick = pow(abs(sin(t * 0.8)), 24)
        p.turn[12] = roll(flick * 0.5); p.turn[13] = roll(-pow(abs(sin(t * 0.67 + 1)), 24) * 0.5)
        Animals.walk(&p, d.step, d.walk, stride: 0.42 * m.stride)
        for i in 4...10 where i % 2 == 0 { p.turn[i] = simd_slerp(simd_quatf(ix: 0, iy: 0, iz: 0, r: 1), p.turn[i], min(1, m.bend)) }
        // The body hops and rocks, and the long neck follows it, late if the pack is soft.
        let up = abs(cos(d.step)), late = sin(d.step - m.softness * 1.2)
        p.move[0].y = ((m.bounce - 1) * up * 0.045 - up * 0.012) * d.walk
        p.turn[0] = roll(cos(d.step) * 0.10 * m.tilt * d.walk)
        p.turn[1] = p.turn[1] * pitch(late * 0.12 * m.softness * d.walk + (0.5 - up) * 0.10 * m.squash * d.walk) * roll(-cos(d.step - m.softness) * 0.10 * (m.tilt + m.softness) * d.walk)
        let press = (0.5 - up) * m.squash * d.walk
        p.size[0] *= V(1 + press * 0.10, 1 - press * 0.12, 1 + press * 0.06)
        let bones = p.bones(N.joints, N.order, in: world), at0 = bones[0] * SIMD4(0, 0.7, 0, 1), ahead = bones[0] * SIMD4(0, 0, 1, 0)
        f.middle = SIMD4(at0.x, at0.y, at0.z, 0); f.front = SIMD4(simd_normalize(SIMD3(ahead.x, ahead.y, ahead.z)), 0)
        figures.show(f, bones: bones, models: [necker], away: away)
    }
}

// ---- four more animals. Each has one thing it has more of than anybody else ----------------

/// What the animals have in common: bones 0 body, 1 neck, 2 head, 3 to 10 four legs of two, 11 tail, 12 and 13 ears or wings.
private protocol Beast {
    static var head: V { get }
    static var joints: [Pose.Joint] { get }
    static func model() -> Figures.Model
}
private func legs(_ hips: [V], knee: Float) -> [Pose.Joint] { hips.enumerated().flatMap { i, h in [Pose.Joint(parent: 0, at: h), Pose.Joint(parent: 3 + i * 2, at: V(h.x, knee, h.z))] } }
private func legBones(_ hips: [V], knee: Float) -> [Bone] { hips.enumerated().flatMap { i, h in [Bone(id: 3 + i * 2, a: h, b: V(h.x, knee, h.z)), Bone(id: 4 + i * 2, a: V(h.x, knee, h.z), b: V(h.x, 0.02, h.z))] } }
private func four(_ x: Float, _ y: Float, _ front: Float, _ back: Float) -> [V] { [V(x, y, front), V(-x, y, front), V(x, y, back), V(-x, y, back)] }

/// The hopper: all ears, each as big as its body.
private enum Hopper: Beast {
    static let head = V(0, 0.76, 0.15), ear = V(0.085, 0.94, 0.09), tip = V(0.155, 1.30, 0.04), end = V(0.190, 1.62, 0.02)
    static let hips = [V(0.11, 0.36, 0.22), V(-0.11, 0.36, 0.22), V(0.17, 0.26, -0.12), V(-0.17, 0.26, -0.12)]
    static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.34, -0.05)), .init(parent: 0, at: V(0, 0.56, 0.08)), .init(parent: 1, at: V(0, 0.60, 0.11))] + legs(hips, knee: 0.16)
        + [.init(parent: 0, at: V(0, 0.34, -0.34)), .init(parent: 2, at: ear), .init(parent: 2, at: V(-ear.x, ear.y, ear.z)), .init(parent: 12, at: tip), .init(parent: 13, at: V(-tip.x, tip.y, tip.z))]
    static let trunk = [Bone(id: 0, a: V(0, 0.44, 0.06), b: V(0, 0.34, -0.20)), Bone(id: 2, a: head, b: head + V(0, 0, 0.1))]
    static let ears = [Bone(id: 12, a: ear + V(0.01, 0.06, 0), b: tip), Bone(id: 13, a: V(-ear.x - 0.01, ear.y + 0.06, ear.z), b: V(-tip.x, tip.y, tip.z)), Bone(id: 14, a: tip, b: end), Bone(id: 15, a: V(-tip.x, tip.y, tip.z), b: V(-end.x, end.y, end.z))]
    static func leaf(_ m: V, _ wide: Float, _ deep: Float) -> Float {
        let axis = simd_normalize(end - ear), up = simd_dot(m - ear, axis), long = simd_distance(end, ear), t = max(0, min(1, up / long)), r = (0.34 + 0.66 * sin(min(1, t * 1.25 + 0.10) * .pi * 0.80)) * (1 - 0.25 * t)
        let q = m - ear - axis * (t * long), side = simd_normalize(V(axis.y, -axis.x, 0))
        let a = simd_dot(q, side), b = q.z, c = simd_dot(q, axis)
        return Clay.ball(V(a, c, b), .zero, V(wide * r, 0.05, deep * (0.6 + 0.4 * r)))
    }
    static func body(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d = Clay.ball(p, V(0, 0.37, -0.08), V(0.245, 0.265, 0.300))
        d = Clay.join(d, Clay.ball(p, V(0, 0.46, 0.10), V(0.180, 0.200, 0.180)), 0.12)
        d = Clay.join(d, Clay.ball(m, V(0.165, 0.245, -0.13), V(0.105, 0.170, 0.175)), 0.05)
        d = Clay.join(d, Clay.rod(m, V(0.165, 0.055, -0.10), V(0.175, 0.052, 0.20), 0.060, 0.066), 0.05)
        d = Clay.join(d, Clay.rod(m, V(0.105, 0.36, 0.22), V(0.095, 0.20, 0.285), 0.060, 0.050), 0.05)
        var h = Clay.ball(p, head, V(0.205, 0.190, 0.200))
        h = Clay.join(h, Clay.ball(m, head + V(0.075, -0.065, 0.120), V(0.100, 0.085, 0.095)), 0.06)
        return Clay.join(d, h, 0.07)
    }
    static func light(_ p: V) -> Float {
        let m = Clay.mirror(p)
        let inner = Clay.cut(leaf(m, 0.068, 0.046) - 0.004, 0.03 - (p.z - 0.02), 0.01)
        return min(max(body(p) - 0.006, simd_distance(p / V(0.8, 1.1, 1), V(0, 0.36, 0.28)) - 0.165), p.y > 0.96 ? inner : 1)
    }
    static func tail(_ p: V) -> Float { Clay.join(Clay.ball(p, V(0, 0.36, -0.40), V(0.115, 0.110, 0.100)), Clay.ball(p, V(0.03, 0.43, -0.42), V(0.070, 0.070, 0.065)), 0.04) }
    static func model() -> Figures.Model {
        Figures.Model(surfaces: [
            Surface(colour: 0, bones: trunk + legBones(hips, knee: 0.16), low: V(-0.34, -0.03, -0.42), high: V(0.34, 1.02, 0.42), step: 0.036, shape: body, face: true),
            Surface(colour: 0, bones: [trunk[1]] + ears, low: V(-0.36, 0.84, -0.10), high: V(0.36, 1.76, 0.22), step: 0.030, shape: { leaf(Clay.mirror($0), 0.105, 0.042) }, face: true, thin: true),
            Surface(colour: 1, bones: trunk + ears, low: V(-0.32, 0.10, -0.06), high: V(0.32, 1.70, 0.40), step: 0.030, shape: light, thin: true),
            Surface(colour: 4, bones: [Bone(id: 11, a: V(0, 0.36, -0.36), b: V(0, 0.36, -0.44))], low: V(-0.15, 0.22, -0.54), high: V(0.15, 0.54, -0.27), step: 0.036, shape: tail),
        ], whole: body)
    }
}

/// The chick: a ball on two thin legs, with three long feathers on top.
private enum Chick: Beast {
    static let head = V(0, 0.56, 0.06), hips = [V(0.10, 0.24, 0), V(-0.10, 0.24, 0), V(0.10, 0.24, 0), V(-0.10, 0.24, 0)]
    static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.30, 0)), .init(parent: 0, at: V(0, 0.46, 0)), .init(parent: 1, at: V(0, 0.48, 0))] + legs(hips, knee: 0.13)
        + [.init(parent: 0, at: V(0, 0.46, -0.28)), .init(parent: 0, at: V(0.27, 0.56, 0)), .init(parent: 0, at: V(-0.27, 0.56, 0)), .init(parent: 2, at: V(0, 0.84, 0))]
    static let trunk = [Bone(id: 0, a: V(0, 0.30, 0), b: V(0, 0.44, -0.10)), Bone(id: 2, a: V(0, 0.66, 0.06), b: V(0, 0.78, 0.04))]
    static func body(_ p: V) -> Float {
        var d = Clay.ball(p, V(0, 0.50, 0), V(0.315, 0.325, 0.310))
        d = Clay.join(d, Clay.ball(p, V(0, 0.68, 0.03), V(0.225, 0.190, 0.220)), 0.16)
        return Clay.join(d, Clay.rod(p, V(0, 0.52, -0.24), V(0, 0.66, -0.40), 0.105, 0.030), 0.10)
    }
    static func belly(_ p: V) -> Float { max(body(p) - 0.007, simd_distance(p / V(1, 1.05, 1), V(0, 0.385, 0.27)) - 0.225) }
    static func wing(_ p: V) -> Float { let m = Clay.mirror(p); return Clay.join(Clay.ball(pitch(0.35).act(m - V(0.310, 0.50, -0.02)), .zero, V(0.045, 0.130, 0.165)), Clay.ball(m, V(0.315, 0.44, -0.15), V(0.034, 0.055, 0.085)), 0.04) }
    static func legsAndBill(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d = Clay.rod(m, V(0.10, 0.26, 0), V(0.10, 0.035, 0), 0.026, 0.026)
        for x in [Float(-0.055), 0, 0.055] { d = Clay.join(d, Clay.rod(m, V(0.10, 0.026, 0), V(0.10 + x, 0.022, 0.105 - abs(x) * 0.5), 0.024, 0.018), 0.02) }
        return min(d, Clay.ball(p, V(0, 0.645, 0.285), V(0.058, 0.044, 0.085)))
    }
    static func plume(_ p: V) -> Float {
        var d: Float = 1
        for (x, z, h) in [(Float(0), Float(0.03), Float(0.27)), (0.085, -0.04, 0.20), (-0.085, -0.04, 0.20)] { let a = V(x * 0.3, 0.82, 0.01), b = V(x * 1.5, 0.84 + h, z - 0.12); d = Clay.join(d, Clay.join(Clay.rod(p, a, b, 0.020, 0.024), Clay.ball(p, b, V(0.040, 0.052, 0.036)), 0.02), 0.012) }
        return d
    }
    static func model() -> Figures.Model {
        let legs = legBones(Array(hips.prefix(2)), knee: 0.13)
        return Figures.Model(surfaces: [
            Surface(colour: 0, bones: trunk + [Bone(id: 11, a: V(0, 0.54, -0.30), b: V(0, 0.66, -0.40))], low: V(-0.34, 0.15, -0.46), high: V(0.34, 0.90, 0.34), step: 0.038, shape: body, face: true),
            Surface(colour: 1, bones: [trunk[0]], low: V(-0.26, 0.13, 0.04), high: V(0.26, 0.66, 0.36), step: 0.036, shape: belly),
            Surface(colour: 2, bones: [Bone(id: 12, a: V(0.30, 0.56, 0), b: V(0.31, 0.44, -0.10)), Bone(id: 13, a: V(-0.30, 0.56, 0), b: V(-0.31, 0.44, -0.10))], low: V(-0.38, 0.32, -0.28), high: V(0.38, 0.68, 0.18), step: 0.032, shape: wing),
            Surface(colour: 3, bones: legs + [trunk[1]], low: V(-0.20, -0.02, -0.05), high: V(0.20, 0.72, 0.40), step: 0.019, shape: legsAndBill, thin: true),
            Surface(colour: 4, bones: [Bone(id: 14, a: V(0, 0.84, 0), b: V(0, 1.08, -0.08))], low: V(-0.20, 0.78, -0.18), high: V(0.20, 1.20, 0.08), step: 0.022, shape: plume, thin: true),
        ], whole: body)
    }
}

/// The stag: it carries a little tree on its head, with buds on every twig.
private enum Stag: Beast {
    static let head = V(0, 1.17, 0.50), hips = four(0.115, 0.58, 0.24, -0.24), neck = V(0, 0.80, 0.24)
    static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.70, 0)), .init(parent: 0, at: neck), .init(parent: 1, at: V(0, 1.08, 0.42))] + legs(hips, knee: 0.32)
        + [.init(parent: 0, at: V(0, 0.82, -0.38)), .init(parent: 2, at: head + V(0.08, 0.05, -0.05)), .init(parent: 2, at: head + V(-0.08, 0.05, -0.05))]
    static let trunk = [Bone(id: 0, a: V(0, 0.72, 0.18), b: V(0, 0.72, -0.26)), Bone(id: 1, a: neck + V(0, 0.08, 0.04), b: V(0, 1.06, 0.41)), Bone(id: 2, a: head, b: head + V(0, -0.02, 0.14))]
    static let ears = [Bone(id: 12, a: head + V(0.10, 0.07, -0.05), b: head + V(0.25, 0.12, -0.08)), Bone(id: 13, a: head + V(-0.10, 0.07, -0.05), b: head + V(-0.25, 0.12, -0.08))]
    static func body(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d = Clay.rod(p, V(0, 0.735, 0.17), V(0, 0.720, -0.25), 0.170, 0.158)
        d = Clay.join(d, Clay.rod(p, neck, V(0, 1.10, 0.44), 0.118, 0.080), 0.12)
        for z in [Float(0.24), -0.24] { d = Clay.join(d, Clay.rod(m, V(0.095, 0.62, z), V(0.115, 0.32, z), 0.086, 0.044), 0.07); d = Clay.join(d, Clay.rod(m, V(0.115, 0.32, z), V(0.115, 0.08, z), 0.044, 0.040), 0.02) }
        var h = Clay.ball(p, head, V(0.112, 0.112, 0.122)); h = Clay.join(h, Clay.ball(p, head + V(0, -0.040, 0.135), V(0.070, 0.062, 0.095)), 0.05)
        d = Clay.join(d, h, 0.05)
        return Clay.join(d, Clay.ball(roll(0.42).inverse.act(m - head - V(0.175, 0.090, -0.060)), .zero, V(0.105, 0.046, 0.034)), 0.03)
    }
    static func light(_ p: V) -> Float {
        let b = body(p) - 0.011
        return min(max(b, p.y - 0.665 + abs(p.x) * 0.25, abs(p.z) - 0.34, 0.50 - p.y), min(max(b, simd_distance(p, head + V(0, -0.07, 0.155)) - 0.095), Clay.ball(p, V(0, 0.855, -0.415), V(0.062, 0.095, 0.055))))
    }
    static func tree(_ p: V) -> (wood: Float, buds: Float) {
        let m = Clay.mirror(p), a = head + V(0.045, 0.085, -0.030), b = a + V(0.110, 0.170, -0.060), c = b + V(0.055, 0.190, 0.010)
        var w = Clay.join(Clay.rod(m, a, b, 0.027, 0.023), Clay.rod(m, b, c, 0.023, 0.018), 0.01)
        let twigs = [(a + (b - a) * 0.55, V(0.050, 0.095, 0.115)), (b, V(0.120, 0.060, -0.030)), (b + (c - b) * 0.55, V(-0.085, 0.100, -0.010))]
        var buds = simd_distance(m, c + V(0, 0.01, 0)) - 0.040
        for (from, way) in twigs { w = Clay.join(w, Clay.rod(m, from, from + way, 0.020, 0.016), 0.012); buds = min(buds, simd_distance(m, from + way) - 0.036) }
        return (w, buds)
    }
    static func hooves(_ p: V) -> Float { let m = Clay.mirror(p); var d: Float = 1; for z in [Float(0.24), -0.24] { d = min(d, Clay.rod(m, V(0.115, 0.075, z), V(0.115, 0.026, z + 0.010), 0.045, 0.056)) }; return Clay.cut(d, p.y - 0.004, 0.02) }
    static func model() -> Figures.Model {
        Figures.Model(surfaces: [
            Surface(colour: 0, bones: trunk + legBones(hips, knee: 0.32) + ears, low: V(-0.32, -0.02, -0.46), high: V(0.32, 1.34, 0.74), step: 0.033, shape: body, face: true),
            Surface(colour: 1, bones: trunk + [Bone(id: 11, a: V(0, 0.80, -0.40), b: V(0, 0.92, -0.42))], low: V(-0.20, 0.48, -0.50), high: V(0.20, 1.24, 0.76), step: 0.028, shape: light, face: true),
            Surface(colour: 5, bones: [trunk[2]], low: head + V(-0.36, 0.04, -0.17), high: head + V(0.36, 0.52, 0.14), step: 0.020, shape: { tree($0).wood }, thin: true),
            Surface(colour: 4, bones: [trunk[2]], low: head + V(-0.36, 0.10, -0.20), high: head + V(0.36, 0.56, 0.18), step: 0.022, shape: { tree($0).buds }, thin: true),
            Surface(colour: 3, bones: legBones(hips, knee: 0.32), low: V(-0.20, -0.02, -0.32), high: V(0.20, 0.15, 0.33), step: 0.026, shape: hooves),
        ], whole: body)
    }
}

/// The bear: a hill with a small face. Nobody has shoulders like that.
private enum Bear: Beast {
    static let head = V(0, 0.88, 0.72), hips = four(0.235, 0.40, 0.30, -0.34)
    static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.50, 0)), .init(parent: 0, at: V(0, 0.78, 0.38)), .init(parent: 1, at: V(0, 0.86, 0.54))] + legs(hips, knee: 0.22)
        + [.init(parent: 0, at: V(0, 0.66, -0.60)), .init(parent: 2, at: head + V(0.15, 0.15, -0.06)), .init(parent: 2, at: head + V(-0.15, 0.15, -0.06))]
    static let trunk = [Bone(id: 0, a: V(0, 0.66, 0.20), b: V(0, 0.60, -0.40)), Bone(id: 1, a: V(0, 0.80, 0.42), b: V(0, 0.85, 0.54)), Bone(id: 2, a: head, b: head + V(0, -0.03, 0.18))]
    static let ears = [Bone(id: 12, a: head + V(0.16, 0.19, -0.06), b: head + V(0.17, 0.24, -0.06)), Bone(id: 13, a: head + V(-0.16, 0.19, -0.06), b: head + V(-0.17, 0.24, -0.06))]
    static func body(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d = Clay.ball(p, V(0, 0.60, -0.24), V(0.385, 0.370, 0.440))
        d = Clay.join(d, Clay.ball(p, V(0, 0.68, 0.14), V(0.360, 0.345, 0.380)), 0.18)
        d = Clay.join(d, Clay.rod(p, V(0, 0.76, 0.30), V(0, 0.87, 0.60), 0.215, 0.170), 0.14)
        for (z, r) in [(Float(0.30), Float(0.150)), (-0.34, 0.145)] { d = Clay.join(d, Clay.rod(m, V(0.220, 0.42, z), V(0.240, 0.13, z + 0.015), r, r * 0.90), 0.08) }
        d = Clay.join(d, Clay.ball(m, V(0.240, 0.075, 0.365), V(0.130, 0.072, 0.150)), 0.04); d = Clay.join(d, Clay.ball(m, V(0.240, 0.075, -0.280), V(0.125, 0.072, 0.145)), 0.04)
        d = Clay.cut(d, p.y - 0.004, 0.02)
        var h = Clay.ball(p, head, V(0.225, 0.205, 0.215)); h = Clay.join(h, Clay.ball(p, head + V(0, -0.060, 0.180), V(0.110, 0.088, 0.120)), 0.07)
        h = Clay.join(h, Clay.ball(m, head + V(0.165, 0.165, -0.050), V(0.070, 0.070, 0.040)), 0.03)
        d = Clay.join(d, h, 0.10)
        return Clay.join(d, Clay.ball(p, V(0, 0.68, -0.67), V(0.075, 0.070, 0.065)), 0.03)
    }
    static func light(_ p: V) -> Float { let b = body(p) - 0.007, m = Clay.mirror(p); return min(max(b, simd_distance(p, head + V(0, -0.085, 0.235)) - 0.128), max(b, simd_distance(m, head + V(0.165, 0.170, 0.000)) - 0.046)) }
    static func nose(_ p: V) -> Float { Clay.ball(p, head + V(0, -0.012, 0.288), V(0.055, 0.036, 0.034)) }
    static func model() -> Figures.Model {
        Figures.Model(surfaces: [
            Surface(colour: 0, bones: trunk + legBones(hips, knee: 0.22) + ears, low: V(-0.46, -0.02, -0.78), high: V(0.46, 1.22, 1.06), step: 0.048, shape: body, face: true),
            Surface(colour: 1, bones: [trunk[2]] + ears, low: head + V(-0.26, -0.24, -0.02), high: head + V(0.26, 0.26, 0.36), step: 0.028, shape: light, face: true),
            Surface(colour: 5, bones: [trunk[2]], low: head + V(-0.08, -0.07, 0.23), high: head + V(0.08, 0.05, 0.34), step: 0.020, shape: nose),
        ], whole: body)
    }
}

/// The ram: a cloud on short legs, and two horns rolled up like snail shells. The great ramlord is the same ram, only far bigger.
private enum Ram: Beast {
    static let head = V(0, 0.66, 0.50), hips = four(0.290, 0.40, 0.23, -0.27)
    static let joints: [Pose.Joint] = [.init(parent: -1, at: V(0, 0.55, 0)), .init(parent: 0, at: V(0, 0.68, 0.26)), .init(parent: 1, at: V(0, 0.68, 0.36))] + legs(hips, knee: 0.22)
        + [.init(parent: 0, at: V(0, 0.72, -0.48)), .init(parent: 2, at: head + V(0.20, 0.02, -0.06)), .init(parent: 2, at: head + V(-0.20, 0.02, -0.06))]
    static let trunk = [Bone(id: 0, a: V(0, 0.68, 0.10), b: V(0, 0.66, -0.26)), Bone(id: 2, a: head, b: head + V(0, -0.06, 0.16))]
    static let puffs: [(V, Float)] = (0..<26).map { i in
        let y = 1 - (Float(i) + 0.5) / 26 * 2, r = (1 - y * y).squareRoot(), a = Float(i) * 2.39996
        return (V(0, 0.70, -0.06) + V(cos(a) * r * 0.405, y * 0.285, sin(a) * r * 0.390), 0.155 + 0.025 * sin(Float(i) * 1.7))
    } + [(V(0, 0.98, 0.20), 0.150), (V(0.12, 0.96, 0.24), 0.110), (V(-0.12, 0.96, 0.24), 0.110), (V(0, 0.90, 0.37), 0.105)]
    static func wool(_ p: V) -> Float {
        var d = Clay.ball(p, V(0, 0.70, -0.06), V(0.460, 0.330, 0.440))
        for (c, r) in puffs { d = Clay.join(d, simd_distance(p, c) - r, 0.035) }
        return d
    }
    static func skin(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d: Float = 1
        for z in [Float(0.23), -0.27] { d = min(d, Clay.rod(m, V(0.280, 0.46, z), V(0.290, 0.11, z), 0.100, 0.076)) }
        var h = Clay.ball(p, head, V(0.205, 0.215, 0.205)); h = Clay.join(h, Clay.ball(p, head + V(0, -0.095, 0.145), V(0.150, 0.115, 0.125)), 0.08)
        h = Clay.join(h, Clay.ball(roll(-0.35).inverse.act(m - head - V(0.270, -0.035, -0.050)), .zero, V(0.105, 0.048, 0.036)), 0.03)
        return min(d, h)
    }
    static let spiral: [(V, Float)] = (0...15).map { i in
        let t = Float(i) / 15, a = -0.5 + t * 2 * .pi * 1.28, r = 0.195 * (1 - t * 0.74)
        return (head + V(0.225 + t * 0.085, 0.085, -0.045) + V(0, cos(a) * r, -sin(a) * r), 0.072 * (1 - t * 0.50))
    }
    static func horns(_ p: V) -> Float {
        let m = Clay.mirror(p)
        var d = Clay.rod(m, head + V(0.095, 0.165, 0.030), spiral[0].0, 0.066, spiral[0].1)
        for i in 1..<spiral.count { d = min(d, Clay.rod(m, spiral[i - 1].0, spiral[i].0, spiral[i - 1].1, spiral[i].1)) }
        return d
    }
    static func light(_ p: V) -> Float { max(skin(p) - 0.007, simd_distance(p, head + V(0, -0.125, 0.215)) - 0.155) }
    static func hooves(_ p: V) -> Float { let m = Clay.mirror(p); var d: Float = 1; for z in [Float(0.23), -0.27] { d = min(d, Clay.rod(m, V(0.290, 0.095, z), V(0.290, 0.045, z + 0.012), 0.082, 0.098)) }; return Clay.cut(d, p.y - 0.004, 0.02) }
    static func model() -> Figures.Model {
        let whole: Clay.Shape = { min(wool($0), skin($0)) }
        return Figures.Model(surfaces: [
            Surface(colour: 4, bones: [trunk[0]], low: V(-0.62, 0.26, -0.64), high: V(0.62, 1.20, 0.56), step: 0.052, shape: wool),
            Surface(colour: 0, bones: [trunk[1]] + legBones(hips, knee: 0.22) + [Bone(id: 12, a: head + V(0.21, -0.02, -0.05), b: head + V(0.36, -0.07, -0.05)), Bone(id: 13, a: head + V(-0.21, -0.02, -0.05), b: head + V(-0.36, -0.07, -0.05))], low: V(-0.44, 0.02, -0.40), high: V(0.44, 0.94, 0.82), step: 0.040, shape: skin, face: true),
            Surface(colour: 1, bones: [trunk[1]], low: head + V(-0.18, -0.26, 0.06), high: head + V(0.18, 0.04, 0.32), step: 0.032, shape: light, face: true),
            Surface(colour: 5, bones: [trunk[1]], low: head + V(-0.42, -0.24, -0.34), high: head + V(0.42, 0.36, 0.24), step: 0.032, shape: horns),
            Surface(colour: 3, bones: legBones(hips, knee: 0.22), low: V(-0.42, -0.02, -0.40), high: V(0.42, 0.20, 0.38), step: 0.036, shape: hooves),
        ], whole: whole)
    }
}
