import CBlockcore
import Foundation
import simd

private typealias V = SIMD3<Float>
private func turned(_ a: Float, _ x: Float, _ y: Float, _ z: Float) -> simd_quatf { simd_quatf(angle: a, axis: SIMD3(x, y, z)) }
private func pitch(_ a: Float) -> simd_quatf { turned(a, 1, 0, 0) }      // plus lets a hanging arm or leg swing back
private func roll(_ a: Float) -> simd_quatf { turned(a, 0, 0, 1) }
private func yaw(_ a: Float) -> simd_quatf { turned(a, 0, 1, 0) }

/// Villagers and players (#362). One body for all of them, dressed in pieces.
final class People {
    /// What a person can wear, each one piece of clay.
    enum Piece: Int, CaseIterable {
        case body, skirt
        case buzz, short, parted, long, ponytail, spiky, mohawk, curly, bun, braids         // hair
        case beard, longBeard, moustache
        case cap, strawHat, headscarf, helmet, leaf, flower
        case saw, pestle, axe, mallet, hammer, staff, broom
    }

    // The skeleton, feet at zero, looking along +z. Left is -x.
    private enum B { static let hips = 0, chest = 1, head = 2, armR = 3, foreR = 4, armL = 5, foreL = 6, legR = 7, shinR = 8, legL = 9, shinL = 10,
                                handR = 11, handL = 12, footR = 13, footL = 14, nose = 15 }
    private static let hip = V(0.102, 0.41, 0), knee = V(0.102, 0.225, 0.004), ankle = V(0.102, 0.085, 0)
    private static let shoulder = V(0.158, 0.815, 0), reach = simd_normalize(V(0.80, -0.60, 0)), armLength: Float = 0.42
    private static let elbow = shoulder + reach * armLength * 0.5, wrist = shoulder + reach * armLength
    // The arms are modelled held out, so that sleeve and side are never one piece of cloth.
    private static let armTilt: Float = 0.927
    fileprivate static let headAt = V(0, 1.115, 0.012), headSize = V(0.230, 0.226, 0.214)
    private static func other(_ p: V) -> V { V(-p.x, p.y, p.z) }

    private static let joints: [Pose.Joint] = [
        .init(parent: -1, at: V(0, 0.43, 0)), .init(parent: 0, at: V(0, 0.50, 0)), .init(parent: 1, at: V(0, 0.885, 0)),
        .init(parent: 1, at: shoulder), .init(parent: 3, at: elbow), .init(parent: 1, at: other(shoulder)), .init(parent: 5, at: other(elbow)),
        .init(parent: 0, at: hip), .init(parent: 7, at: knee), .init(parent: 0, at: other(hip)), .init(parent: 9, at: other(knee)),
        .init(parent: 4, at: wrist), .init(parent: 6, at: other(wrist)), .init(parent: 8, at: ankle), .init(parent: 10, at: other(ankle)),
        .init(parent: 2, at: headAt + V(0, -0.035, 0.205)),
    ]
    private static let order = Pose.order(joints)
    private static let trunk = [Bone(id: B.hips, a: V(0, 0.36, 0), b: V(0, 0.46, 0)), Bone(id: B.chest, a: V(0, 0.60, 0), b: V(0, 0.80, 0)),
                                Bone(id: B.chest, a: V(-0.150, 0.60, 0), b: V(0.150, 0.60, 0)), Bone(id: B.chest, a: V(-0.150, 0.71, 0), b: V(0.150, 0.71, 0)),
                                Bone(id: B.chest, a: V(-0.105, 0.825, 0), b: V(0.105, 0.825, 0))]
    private static let skullBone = Bone(id: B.head, a: headAt - V(0, 0.12, 0), b: headAt + V(0, 0.12, 0))
    private static let arms = [Bone(id: B.armR, a: shoulder + reach * 0.03, b: elbow), Bone(id: B.foreR, a: elbow, b: wrist),
                               Bone(id: B.armL, a: other(shoulder + reach * 0.03), b: other(elbow)), Bone(id: B.foreL, a: other(elbow), b: other(wrist))]
    private static let legs = [Bone(id: B.legR, a: hip, b: knee), Bone(id: B.shinR, a: knee, b: ankle),
                               Bone(id: B.legL, a: other(hip), b: other(knee)), Bone(id: B.shinL, a: other(knee), b: other(ankle))]

    // ---- shapes ------------------------------------------------------------

    private static func torso(_ p: V) -> Float {
        // A box with soft edges, a little wider at the hem.
        let wide = 0.186 - max(0, min(1, (p.y - 0.42) / 0.42)) * 0.022
        return Clay.box(V(p.x * 0.170 / wide, p.y, p.z), V(0, 0.625, 0), V(0.170, 0.265, 0.138), 0.092)
    }
    private static func skull(_ p: V) -> Float {
        let m = Clay.mirror(p), c = headAt, r = headSize
        var d = Clay.ball(p, c, r)
        d = Clay.join(d, Clay.ball(m, c + V(0.082, -0.078, 0.095), V(0.098, 0.090, 0.090)), 0.10)          // cheeks, and the chin between them
        d = Clay.join(d, Clay.ball(m, c + V(0.222, -0.018, -0.012), V(0.030, 0.046, 0.036)), 0.025)         // ears
        return Clay.join(d, Clay.rod(p, V(0, 0.80, -0.004), c - V(0, 0.08, 0), 0.082, 0.080), 0.045)
    }
    private static func nose(_ p: V) -> Float { Clay.ball(p, headAt + V(0, -0.035, 0.212), V(0.038, 0.034, 0.036)) }
    /// A mitten: a block with soft edges, and a short thumb in front.
    private static func hand(_ p: V) -> Float {
        let m = Clay.mirror(p) - wrist - reach * 0.052
        let q = V(simd_dot(m, V(0.60, 0.80, 0)), simd_dot(m, reach), m.z)
        let palm = Clay.box(q, .zero, V(0.047, 0.062, 0.056), 0.034)
        return Clay.join(palm, Clay.rod(q, V(-0.024, -0.030, 0.046), V(-0.030, 0.020, 0.054), 0.021, 0.020), 0.012)
    }
    private static func sleeves(_ m: V) -> Float {
        let a = Clay.rod(m, shoulder + V(-0.035, -0.010, 0), elbow, 0.078, 0.069)
        return Clay.join(a, Clay.rod(m, elbow, wrist + reach * 0.004, 0.069, 0.071), 0.03)
    }
    private static func shirt(_ p: V) -> Float {
        let m = Clay.mirror(p)
        let body = Clay.cut(torso(p), p.y - 0.375, 0.05)                                       // a soft hem
        var d = Clay.join(body, Clay.cut(sleeves(m), 0.022 - simd_dot(m - wrist, reach), 0.03), 0.055)
        let r = simd_length(SIMD2(p.x, p.z * 1.05))
        d = Clay.join(d, simd_length(SIMD2(r - 0.094, p.y - 0.872)) - 0.026, 0.03)             // collar
        return d
    }
    private static func trousers(_ p: V) -> Float {
        let m = Clay.mirror(p)
        let leg = Clay.box(m, V(hip.x, 0.255, 0), V(0.073, 0.180, 0.084), 0.046)
        return Clay.join(leg, Clay.box(p, V(0, 0.440, 0), V(0.150, 0.060, 0.106), 0.052), 0.030)
    }
    private static func shoes(_ p: V) -> Float {
        let m = Clay.mirror(p)
        let foot = Clay.box(m, V(0.105, 0.050, 0.034), V(0.071, 0.052, 0.118), 0.040)
        return Clay.join(foot, Clay.box(m, V(0.103, 0.095, -0.006), V(0.078, 0.045, 0.086), 0.036), 0.02)
    }
    private static func whole(_ p: V) -> Float { min(min(min(skull(p), shirt(p)), trousers(p)), shoes(p)) }

    /// A shell of hair with the face left free, for all styles to start from.
    private static func hairline(_ p: V, thick: Float, brow: Float, side: Float) -> Float {
        let c = headAt, r = headSize
        let cap = Clay.ball(p, c + V(0, 0.016, -0.018), r + thick)
        let face = Clay.ball(p, c + V(0, brow - 0.20, 0.185), V(side, 0.205, 0.215))
        let ear = Clay.ball(Clay.mirror(p), c + V(0.235, -0.030, 0.006), V(0.060, 0.062, 0.050))
        return Clay.cut(Clay.cut(cap, face, 0.045), ear, 0.03)
    }

    static func surfaces(_ piece: Piece) -> [Surface] {
        let c = headAt, wide = wrist.x + 0.12, grip = wrist + reach * 0.062, bone = [Bone(id: B.handR, a: grip, b: grip)]
        func head(low: Float = 0.18, high: Float, _ shape: @escaping Clay.Shape) -> Surface {
            Surface(colour: 4, bones: [skullBone], low: c - V(0.31, low, 0.31), high: c + V(0.31, high, 0.31), step: 0.027, shape: shape)
        }
        func handle(_ from: Float, _ to: Float, _ thick: Float = 0.020) -> Surface {
            Surface(colour: 3, bones: bone, low: grip + V(-0.05, -0.05, from - 0.05), high: grip + V(0.05, 0.05, to + 0.05), step: 0.020,
                    shape: { p in Clay.rod(p, grip + V(0, 0, from), grip + V(0, 0, to), thick, thick * 0.9) }, thin: true)
        }
        switch piece {
        case .saw:
            return [Surface(colour: 3, bones: bone, low: grip - V(0.05, 0.09, 0.07), high: grip + V(0.05, 0.08, 0.11), step: 0.018, shape: { p in
                Clay.cut(Clay.box(p, grip + V(0, -0.005, 0.02), V(0.017, 0.062, 0.062), 0.016), Clay.ball(p, grip + V(0, -0.002, 0.012), V(0.06, 0.030, 0.026)), 0.008)
            }, thin: true), Surface(colour: 11, bones: bone, low: grip + V(-0.03, -0.12, 0.05), high: grip + V(0.03, 0.08, 0.50), step: 0.016, shape: { p in
                let q = p - grip - V(0, 0, 0.27), tooth = 0.010 * abs((q.z * 26).truncatingRemainder(dividingBy: 1))
                return max(max(abs(q.x) - 0.009, abs(q.z) - 0.200), max(q.y - 0.030, -q.y - 0.062 + (q.z + 0.2) * 0.12 + tooth)) - 0.004
            }, thin: true)]
        case .pestle:
            // A pestle, and a bowl in the other hand.
            let bowl = other(grip) + V(0, -0.005, 0.085)
            return [Surface(colour: 3, bones: bone, low: grip + V(-0.06, -0.06, -0.10), high: grip + V(0.06, 0.06, 0.24), step: 0.019,
                            shape: { p in Clay.join(Clay.rod(p, grip + V(0, 0, -0.06), grip + V(0, 0, 0.15), 0.018, 0.020), Clay.ball(p, grip + V(0, 0, 0.170), V(0.032, 0.032, 0.040)), 0.02) }),
                    Surface(colour: 3, bones: [Bone(id: B.handL, a: bowl, b: bowl)], low: bowl - V(0.13, 0.13, 0.13), high: bowl + V(0.13, 0.13, 0.13), step: 0.021, shape: { p in
                        // Open towards the sky when the arm is bent.
                        let up = -reach * V(-1, 1, 1), q = p - bowl
                        let hollow = Clay.ball(p, bowl + up * 0.030, V(repeating: 0.064))
                        return Clay.cut(Clay.cut(Clay.ball(p, bowl, V(repeating: 0.100)), 0.030 - simd_dot(q, up), 0.008), hollow, 0.008)
                    }, thin: true)]
        case .mallet:
            return [handle(-0.07, 0.30), Surface(colour: 11, bones: bone, low: grip + V(-0.09, -0.13, 0.22), high: grip + V(0.09, 0.13, 0.42), step: 0.024,
                                                 shape: { p in Clay.box(p, grip + V(0, 0, 0.315), V(0.055, 0.098, 0.062), 0.022) })]
        case .hammer:
            return [handle(-0.08, 0.34), Surface(colour: 11, bones: bone, low: grip + V(-0.08, -0.13, 0.26), high: grip + V(0.08, 0.13, 0.44), step: 0.021, shape: { p in
                Clay.join(Clay.box(p, grip + V(0, -0.030, 0.345), V(0.042, 0.070, 0.042), 0.012), Clay.box(p, grip + V(0, 0.070, 0.345), V(0.016, 0.052, 0.036), 0.012), 0.03)
            })]
        case .staff:
            // Carried upright, with a small lantern on top.
            let top = grip - reach * 0.95
            return [Surface(colour: 3, bones: bone, low: simd_min(top, grip + reach * 0.42) - 0.05, high: simd_max(top, grip + reach * 0.42) + 0.05, step: 0.016,
                            shape: { p in Clay.rod(p, top, grip + reach * 0.40, 0.017, 0.019) }, thin: true),
                    Surface(colour: 6, bones: bone, low: top - 0.10, high: top + 0.10, step: 0.021, shape: { p in Clay.ball(p, top - reach * 0.03, V(repeating: 0.058)) })]
        case .broom:
            return [handle(-0.34, 0.50, 0.017), Surface(colour: 6, bones: bone, low: grip + V(-0.14, -0.08, 0.44), high: grip + V(0.14, 0.08, 0.76), step: 0.024, shape: { p in
                let q = p - grip - V(0, 0, 0.60), t = (q.z + 0.12) / 0.24
                return max(max(abs(q.x) - 0.040 - 0.065 * t, abs(q.y) - 0.030 - 0.012 * t), abs(q.z) - 0.120) - 0.008
            })]
        case .body:
            return [
                Surface(colour: 0, bones: [skullBone, trunk[1]], low: V(-0.28, 0.74, -0.24), high: V(0.28, 1.36, 0.26), step: 0.026, shape: skull, face: true),
                Surface(colour: 0, bones: [Bone(id: B.nose, a: headAt, b: headAt)], low: c + V(-0.06, -0.09, 0.15), high: c + V(0.06, 0.02, 0.27), step: 0.017, shape: nose, face: true),
                Surface(colour: 0, bones: [Bone(id: B.handR, a: wrist, b: wrist + reach * 0.1), Bone(id: B.handL, a: other(wrist), b: other(wrist + reach * 0.1))],
                        low: V(-wide, 0.42, -0.10), high: V(wide, 0.68, 0.13), step: 0.022, shape: hand),
                Surface(colour: 1, bones: trunk + arms, low: V(-wide, 0.34, -0.22), high: V(wide, 0.93, 0.22), step: 0.027, shape: shirt),
                Surface(colour: 2, bones: [trunk[0]] + legs, low: V(-0.22, 0.05, -0.17), high: V(0.22, 0.58, 0.17), step: 0.030, shape: trousers),
                Surface(colour: 3, bones: [Bone(id: B.footR, a: ankle, b: ankle + V(0, -0.05, 0.10)), Bone(id: B.footL, a: other(ankle), b: other(ankle) + V(0, -0.05, 0.10))],
                        low: V(-0.21, -0.02, -0.11), high: V(0.21, 0.22, 0.20), step: 0.025, shape: shoes),
            ]
        case .skirt:
            return [Surface(colour: 1, bones: [Bone(id: B.hips, a: V(0, 0.42, 0), b: V(0, 0.52, 0))] + legs, low: V(-0.30, 0.16, -0.27), high: V(0.30, 0.58, 0.27), step: 0.031, shape: { p in
                let r = simd_length(SIMD2(p.x, p.z * 1.22)), wide = 0.176 + max(0, 0.52 - p.y) * 0.24
                // Soft folds that get deeper towards the hem.
                let fold = cos(atan2(p.x, p.z) * 9) * max(0, 0.46 - p.y) * 0.035
                return Clay.cut(Clay.cut((r - wide - fold) * 0.94, p.y - 0.205, 0.03), 0.545 - p.y, 0.05)
            })]
        case .buzz:
            return [head(high: 0.28) { p in hairline(p, thick: 0.007, brow: 0.090, side: 0.225) }]
        case .parted:
            return [head(high: 0.31) { p in
                var d = hairline(p, thick: 0.020, brow: 0.105, side: 0.225)
                for (a, b, r) in [(V(0.09, 0.205, 0.05), V(-0.06, 0.190, 0.150), Float(0.056)), (V(0.02, 0.215, 0.06), V(-0.17, 0.110, 0.130), 0.056), (V(-0.05, 0.200, 0.02), V(-0.225, 0.030, 0.070), 0.050),
                                  (V(0.11, 0.195, 0.04), V(0.205, 0.080, 0.090), 0.050)] { d = Clay.join(d, Clay.rod(p, c + a, c + b, r, r * 0.45), 0.014) }
                return d
            }]
        case .long:
            return [Surface(colour: 4, bones: [skullBone, trunk[1]], low: c - V(0.31, 0.46, 0.31), high: c + V(0.31, 0.30, 0.28), step: 0.029, shape: { p in
                var d = hairline(p, thick: 0.024, brow: 0.090, side: 0.222)
                d = Clay.join(d, Clay.box(p, c + V(0, -0.150, -0.130), V(0.205, 0.235, 0.080), 0.070), 0.06)
                let m = Clay.mirror(p)
                d = Clay.join(d, Clay.rod(m, c + V(0.205, 0.06, 0.03), c + V(0.196, -0.300, 0.030), 0.050, 0.034), 0.03)
                return Clay.join(d, Clay.rod(p, c + V(0.06, 0.20, 0.08), c + V(-0.16, 0.115, 0.145), 0.055, 0.026), 0.014)
            })]
        case .ponytail:
            return [Surface(colour: 4, bones: [skullBone], low: c - V(0.29, 0.30, 0.42), high: c + V(0.29, 0.30, 0.28), step: 0.028, shape: { p in
                var d = hairline(p, thick: 0.018, brow: 0.095, side: 0.225)
                d = Clay.join(d, Clay.rod(p, c + V(0.07, 0.195, 0.07), c + V(-0.15, 0.125, 0.140), 0.050, 0.024), 0.014)
                let tail = Clay.join(Clay.ball(p, c + V(0, 0.085, -0.255), V(0.045, 0.045, 0.040)), Clay.rod(p, c + V(0, 0.075, -0.300), c + V(0, -0.180, -0.330), 0.066, 0.028), 0.02)
                return Clay.join(d, tail, 0.012)
            })]
        case .spiky:
            let ways: [V] = [V(0, 0.75, 0.70), V(-0.45, 0.75, 0.55), V(0.45, 0.75, 0.55), V(-0.25, 1, 0.15), V(0.25, 1, 0.15), V(-0.72, 0.70, 0.05), V(0.72, 0.70, 0.05),
                             V(0, 0.95, -0.35), V(-0.48, 0.80, -0.40), V(0.48, 0.80, -0.40), V(0, 0.45, -0.90), V(-0.75, 0.25, -0.50), V(0.75, 0.25, -0.50)].map(simd_normalize)
            return [head(high: 0.38) { p in
                var d = hairline(p, thick: 0.012, brow: 0.100, side: 0.225)
                for w in ways { d = Clay.join(d, Clay.rod(p, c + w * 0.185, c + w * 0.330 + V(0, 0.012, 0), 0.068, 0.012), 0.016) }
                return d
            }]
        case .mohawk:
            return [Surface(colour: 4, bones: [skullBone], low: c - V(0.10, 0.20, 0.36), high: c + V(0.10, 0.42, 0.33), step: 0.024, shape: { p in
                let q = p - c, r = simd_length(SIMD2(q.y, q.z)), a = atan2(q.z, q.y)            // up is 0, the front is above
                let crest = max(abs(q.x) - 0.048 * (1.2 - max(0, r - 0.22) * 4), max(r - 0.315 - 0.022 * cos(a * 7), 0.19 - r))
                return Clay.cut(crest, min(1.15 - a, a + 2.1) * 0.24, 0.03) - 0.006
            })]
        case .curly:
            var curls: [(V, Float)] = []
            for i in 0..<34 {                                   // spread evenly over the head, none in the face
                let y = 1 - Float(i) / 33 * 1.35, a = Float(i) * 2.39996, r = (1 - y * y).squareRoot()
                let w = V(r * cos(a), y, r * sin(a))
                if w.z > 0.52, y < 0.42 { continue }
                curls.append((c + w * V(0.225, 0.225, 0.215) + V(0, 0.012, -0.012), 0.070 + 0.010 * sin(Float(i) * 3.1)))
            }
            return [head(low: 0.24, high: 0.34) { p in
                var d = hairline(p, thick: 0.022, brow: 0.095, side: 0.222)
                for (at, r) in curls { d = Clay.join(d, simd_distance(p, at) - r, 0.012) }
                return d
            }]
        case .bun:
            return [head(high: 0.40) { p in
                var d = hairline(p, thick: 0.018, brow: 0.098, side: 0.225)
                d = Clay.join(d, Clay.rod(p, c + V(-0.05, 0.200, 0.06), c + V(0.14, 0.130, 0.140), 0.048, 0.024), 0.014)
                return Clay.join(d, Clay.ball(p, c + V(0, 0.262, -0.080), V(0.092, 0.080, 0.092)), 0.010)
            }]
        case .braids:
            return [Surface(colour: 4, bones: [skullBone, trunk[1]], low: c - V(0.31, 0.46, 0.29), high: c + V(0.31, 0.30, 0.28), step: 0.026, shape: { p in
                var d = hairline(p, thick: 0.018, brow: 0.095, side: 0.225)
                let m = Clay.mirror(p)
                d = Clay.cut(d, Clay.rod(p, c + V(0, 0.26, 0.10), c + V(0, 0.26, -0.20), 0.034, 0.034), 0.012)      // the parting
                for i in 0..<6 {
                    let t = Float(i) / 5
                    d = Clay.join(d, Clay.ball(m, c + V(0.218 - 0.030 * t, -0.090 - 0.300 * t, 0.020 + 0.060 * t), V(0.044, 0.038, 0.042) * (1.05 - 0.25 * t)), 0.010)
                }
                return d
            })]
        case .beard, .longBeard:
            let long = piece == .longBeard
            return [Surface(colour: 4, bones: long ? [skullBone, trunk[1]] : [skullBone], low: c - V(0.26, long ? 0.50 : 0.33, 0.06), high: c + V(0.26, 0.05, 0.30), step: 0.025, shape: { p in
                let q = p - c
                var d = Clay.join(Clay.ball(p, c + V(0, -0.034, 0.024), V(0.240, 0.226, 0.226)), Clay.ball(p, c + V(0, -0.190, 0.105), V(0.125, 0.085, 0.095)), 0.06)
                d = Clay.join(d, Clay.ball(Clay.mirror(p), c + V(0.082, -0.078, 0.095), V(0.114, 0.106, 0.106)), 0.06)      // over the cheeks
                d = Clay.cut(d, -(q.y + 0.070 - abs(q.x) * 0.42), 0.02)                         // up to the ears, below the cheeks
                if long { d = Clay.join(d, Clay.rod(p, c + V(0, -0.230, 0.130), c + V(0, -0.410, 0.165), 0.092, 0.036), 0.05) }
                d = Clay.cut(d, Clay.ball(p, c + V(0, -0.088, 0.235), V(0.074, 0.036, 0.080)), 0.012)   // room for the mouth
                return Clay.cut(d, q.z - 0.030, 0.02)                                          // in front of the ears
            })]
        case .moustache:
            return [Surface(colour: 4, bones: [skullBone], low: c + V(-0.14, -0.13, 0.14), high: c + V(0.14, -0.02, 0.28), step: 0.014, shape: { p in
                let m = Clay.mirror(p)
                return Clay.join(Clay.rod(m, c + V(0.018, -0.064, 0.222), c + V(0.066, -0.078, 0.205), 0.021, 0.019), Clay.rod(m, c + V(0.066, -0.078, 0.205), c + V(0.104, -0.062, 0.178), 0.019, 0.008), 0.01)
            }, thin: true)]
        case .cap:
            // A soft cap with a short peak.
            return [Surface(colour: 6, bones: [skullBone], low: c + V(-0.31, 0.02, -0.32), high: c + V(0.31, 0.30, 0.36), step: 0.028, shape: { p in
                let q = p - c
                let top = Clay.cut(Clay.ball(p, c + V(0, 0.105, -0.012), V(0.278, 0.180, 0.276)), q.y - 0.086 - q.z * 0.12, 0.03)
                let peak = Clay.box(p, c + V(0, 0.118, 0.236), V(0.150, 0.014, 0.078), 0.012)
                return Clay.join(top, max(peak, simd_length(SIMD2(q.x, q.z - 0.10)) - 0.205), 0.02)
            })]
        case .strawHat:
            return [Surface(colour: 6, bones: [skullBone], low: c + V(-0.42, 0.02, -0.42), high: c + V(0.42, 0.33, 0.42), step: 0.030, shape: { p in
                let q = p - c, r = simd_length(SIMD2(q.x, q.z))
                let brim = max(r - 0.375, abs(q.y - 0.118 + r * r * 0.32) - 0.024)
                return Clay.join(brim, Clay.cut(Clay.ball(p, c + V(0, 0.110, -0.010), V(0.248, 0.180, 0.245)), q.y - 0.08, 0.02), 0.03)
            }, thin: true),
            Surface(colour: 5, bones: [skullBone], low: c + V(-0.29, 0.08, -0.29), high: c + V(0.29, 0.20, 0.29), step: 0.022, shape: { p in
                let q = p - c
                return max(Clay.ball(p, c + V(0, 0.110, -0.010), V(0.258, 0.190, 0.255)), abs(q.y - 0.140) - 0.026)
            })]
        case .headscarf:
            return [Surface(colour: 6, bones: [skullBone], low: c - V(0.29, 0.20, 0.36), high: c + V(0.29, 0.30, 0.26), step: 0.027, shape: { p in
                var d = Clay.cut(Clay.ball(p, c + V(0, 0.022, -0.016), headSize + 0.032), (p.y - c.y - 0.070 - (p.z - c.z) * 0.36), 0.02)
                d = Clay.join(d, Clay.ball(p, c + V(0.02, -0.010, -0.262), V(0.040, 0.034, 0.034)), 0.02)
                d = Clay.join(d, Clay.rod(p, c + V(0.02, -0.020, -0.275), c + V(0.085, -0.130, -0.290), 0.022, 0.036), 0.012)
                return Clay.join(d, Clay.rod(p, c + V(0.02, -0.020, -0.275), c + V(-0.050, -0.145, -0.285), 0.022, 0.034), 0.012)
            })]
        case .helmet:
            return [Surface(colour: 11, bones: [skullBone], low: c + V(-0.31, 0.00, -0.31), high: c + V(0.31, 0.34, 0.31), step: 0.027, shape: { p in
                let q = p - c
                let dome = Clay.cut(Clay.ball(p, c + V(0, 0.045, -0.008), V(0.268, 0.240, 0.260)), q.y - 0.066, 0.02)
                return Clay.join(dome, simd_length(SIMD2(simd_length(SIMD2(q.x, (q.z + 0.008) * 1.03)) - 0.266, q.y - 0.074)) - 0.026, 0.02)
            }),
            Surface(colour: 6, bones: [skullBone], low: c + V(-0.07, 0.24, -0.08), high: c + V(0.07, 0.40, 0.06), step: 0.018, shape: { p in
                Clay.join(Clay.ball(p, c + V(0, 0.318, -0.008), V(repeating: 0.036)), Clay.ball(p, c + V(0, 0.284, -0.008), V(0.056, 0.016, 0.056)), 0.012)
            })]
        case .flower:
            let at = c + V(-0.190, 0.120, 0.120), out = simd_normalize(V(-0.75, 0.35, 0.55)), turn = simd_quatf(from: V(0, 0, 1), to: out)
            return [Surface(colour: 6, bones: [skullBone], low: at - 0.10, high: at + 0.10, step: 0.016, shape: { p in
                let q = turn.inverse.act(p - at), r = simd_length(SIMD2(q.x, q.y))
                return max(r - 0.058 - 0.018 * cos(5 * atan2(q.x, q.y)), abs(q.z - 0.02 - r * 0.25) - 0.011) - 0.004
            }, thin: true),
            Surface(colour: 5, bones: [skullBone], low: at - 0.05, high: at + 0.06, step: 0.013, shape: { p in Clay.ball(p, at + out * 0.030, V(repeating: 0.021)) }, thin: true)]
        case .short:
            // A cap with thick locks combed to one side.
            let locks: [(V, V, Float)] = [
                (V(-0.13, 0.135, 0.115), V(0.02, 0.150, 0.180), 0.052), (V(-0.06, 0.165, 0.110), V(0.11, 0.120, 0.165), 0.050),
                (V(0.04, 0.180, 0.080), V(0.18, 0.080, 0.105), 0.048), (V(-0.165, 0.09, 0.08), V(-0.10, 0.125, 0.160), 0.042),
                (V(0.0, 0.21, -0.02), V(0.10, 0.205, 0.09), 0.056), (V(-0.10, 0.19, -0.04), V(-0.03, 0.215, 0.08), 0.054)]
            return [Surface(colour: 4, bones: [skullBone], low: c - V(0.29, 0.17, 0.29), high: c + V(0.29, 0.30, 0.27), step: 0.026, shape: { p in
                var d = hairline(p, thick: 0.020, brow: 0.085, side: 0.235)
                for (a, b, r) in locks { d = Clay.join(d, Clay.rod(p, c + a, c + b, r, r * 0.38), 0.010) }
                return d
            })]
        case .leaf:
            // A leaf behind the ear.
            let turn = simd_quatf(angle: -0.75, axis: V(1, 0, 0)) * simd_quatf(angle: 0.35, axis: V(0, 0, 1))
            return [Surface(colour: 6, bones: [skullBone], low: c + V(0.17, -0.06, -0.14), high: c + V(0.36, 0.24, 0.14), step: 0.013, shape: { p in
                let q = turn.act(p - c - V(0.262, 0.085, 0.010)), side = abs(q.z)
                let blade = simd_length(SIMD2(side + 0.060, q.y)) - 0.108
                return max(blade, abs(q.x - side * 0.25) - 0.008) - 0.004
            }, thin: true)]
        case .axe:
            // In the right hand, blade forward.
            return [
                Surface(colour: 3, bones: bone, low: grip + V(-0.05, -0.05, -0.12), high: grip + V(0.05, 0.05, 0.50), step: 0.020,
                        shape: { p in Clay.rod(p, grip + V(0, 0, -0.075), grip + V(0, 0, 0.44), 0.021, 0.018) }, thin: true),
                Surface(colour: 11, bones: bone, low: grip + V(-0.05, -0.24, 0.24), high: grip + V(0.05, 0.09, 0.58), step: 0.017, shape: { p in
                    // A thick back around the handle that thins out into a wide, bowed edge.
                    let q = p - grip - V(0, 0, 0.405), down = max(0, -q.y)
                    let flat = abs(q.x) - max(0.030 - down * 0.15, 0.008)
                    let side = abs(q.z) - 0.046 - down * down * 3.6
                    let edge = simd_length(SIMD2(q.y - 0.09, q.z * 0.75)) - 0.285
                    return max(max(flat, side), max(edge, q.y - 0.045)) - 0.007
                }),
            ]
        }
    }

    // ---- the model ---------------------------------------------------------

    private let figures: Figures
    private var number: [Piece: Int] = [:]

    init(_ figures: Figures) {
        self.figures = figures
        let all = Piece.allCases, first = figures.add(all.map { Figures.Model(surfaces: People.surfaces($0), whole: People.whole) })
        for (i, p) in all.enumerated() { number[p] = first + i }
        if ProcessInfo.processInfo.environment["BF_PEOPLE_COUNT"] != nil { for p in all { print("PIECE \(p): \(figures.size(number[p]!)) triangles") } }
    }

    /// What a person does right now, in numbers from 0 on.
    struct Doing { var action: Int, role: Int, progress: Float, walk: Float, step: Float, clock: Float, hash: Float, awake: Float = 1 }

    // ---- poses -------------------------------------------------------------

    private static func arm(_ pose: inout Pose, right: Bool, swing: Float, out: Float, bend: Float, wrist: Float = 0) {
        let side: Float = right ? 1 : -1
        pose.turn[right ? B.armR : B.armL] = roll(out * side) * pitch(swing) * roll(-armTilt * side)
        pose.turn[right ? B.foreR : B.foreL] = roll(armTilt * side) * pitch(bend) * roll(-armTilt * side)
        pose.turn[right ? B.handR : B.handL] = roll(armTilt * side) * pitch(wrist) * roll(-armTilt * side)
    }
    private static func leg(_ pose: inout Pose, right: Bool, swing: Float, bend: Float, foot: Float, out: Float = 0) {
        pose.turn[right ? B.legR : B.legL] = roll(right ? out : -out) * pitch(swing)
        pose.turn[right ? B.shinR : B.shinL] = pitch(bend)
        pose.turn[right ? B.footR : B.footL] = pitch(foot)
    }

    static func pose(_ d: Doing, _ who: Person, _ m: Movement, _ stuff: Stuff, _ f: inout Figure) -> Pose {
        var p = moves(d, m, &f)
        if d.role == 7, d.action != 11, d.action != 12 {         // the watch keeps the staff upright
            arm(&p, right: true, swing: -0.30, out: 0.20, bend: -0.55, wrist: 0.85)
        }
        // Their own build. The feet stay on the ground.
        let w = who.body.x * stuff.width, h = who.body.y, deep = who.body.x * stuff.depth
        p.size[B.hips] *= V(w, 1, deep); p.size[B.chest] *= V(w, h, deep)
        for i in [B.legR, B.shinR, B.legL, B.shinL] { p.size[i] = V((1 + w) / 2, h, (1 + deep) / 2) }
        for i in [B.armR, B.foreR, B.armL, B.foreL, B.handR, B.handL] { p.size[i] = V(1, 1, stuff.depth) }
        if d.action != 9, d.action != 12 { p.move[B.hips].y += 0.325 * (h - 1) }
        p.size[B.head] = V(who.head.x, who.head.y, (1 + stuff.depth) / 2) * 0.91 * stuff.head
        p.size[B.nose] = stuff.kind == .paper ? V(repeating: 0.05) : who.nose      // on paper it is drawn
        if who.stoop > 0, d.action != 12 {
            p.turn[B.chest] = pitch(who.stoop) * p.turn[B.chest]; p.turn[B.head] = pitch(-who.stoop * 0.8) * p.turn[B.head]
        }
        return p
    }

    private static func moves(_ d: Doing, _ m: Movement, _ f: inout Figure) -> Pose {
        var p = Pose()
        let slow = d.clock * (0.9 + 0.7 * d.awake) + d.hash * 3, breath = sin(slow)
        // Standing: the weight goes from one leg to the other, the head looks about.
        let sway = sin(d.clock * 0.5 + d.hash * 5)
        let i = m.idle
        p.size[B.chest] = V(1 + breath * 0.007 * i, 1 + breath * (0.004 + 0.02 * m.squash) * i, 1 + breath * 0.014 * i)
        p.turn[B.hips] = roll(sway * (0.022 + 0.05 * m.tilt) * i)
        p.turn[B.chest] = roll(-sway * 0.030 * i) * pitch(breath * 0.012 * i)
        p.turn[B.head] = yaw(sin(d.clock * 0.37 + d.hash * 7) * 0.16) * roll(sway * 0.03) * pitch(-breath * 0.012)
        arm(&p, right: true, swing: 0.05 + breath * 0.02, out: 0.13, bend: -0.24)
        arm(&p, right: false, swing: 0.02 - breath * 0.02, out: 0.13, bend: -0.28)
        leg(&p, right: true, swing: 0, bend: 0, foot: 0, out: 0.03); leg(&p, right: false, swing: 0, bend: 0, foot: 0, out: 0.03)

        if d.awake < 0.99 {                                     // in the Grey: they doze on their feet
            let z = 1 - d.awake
            p.turn[B.head] = simd_slerp(p.turn[B.head], roll(0.07 * sway) * pitch(0.20 + breath * 0.02), z)
            p.turn[B.chest] = p.turn[B.chest] * pitch(0.06 * z)
            f.gaze.z = min(f.gaze.z, 1 - 0.50 * z); f.gaze.x *= d.awake; f.mouth.y *= 1 - 0.65 * z; f.mouth.x *= 1 - 0.25 * z; f.brow.x += 0.02 * z
        }
        let k = 0.5 - 0.5 * cos(d.progress * .pi * 6), s = sin(d.progress * .pi * 6)
        switch d.action {
        case 3 where d.role == 2:                                // sawing: long strokes, the other hand holds the wood
            let u = s * 0.5
            p.turn[B.hips] = pitch(0.06); p.turn[B.chest] = pitch(0.18) * yaw(-u * 0.22)
            arm(&p, right: true, swing: -0.62 + u * 0.55, out: 0.06, bend: -0.75 - u * 0.75, wrist: 0.55 + u * 0.10)
            arm(&p, right: false, swing: -0.95, out: 0.04, bend: -0.30)
            p.turn[B.head] = pitch(0.10); leg(&p, right: true, swing: 0.22, bend: 0.12, foot: -0.28, out: 0.08); leg(&p, right: false, swing: -0.28, bend: 0.24, foot: 0.04, out: 0.08)
            f.brow.y = -0.010
        case 3 where d.role == 3:                                // stirring a bowl
            arm(&p, right: true, swing: -0.62 + s * 0.06, out: -0.22 + k * 0.10, bend: -1.05 + k * 0.12, wrist: 1.30)
            arm(&p, right: false, swing: -0.42, out: -0.05, bend: -1.12)
            p.turn[B.chest] = pitch(0.08) * roll(s * 0.015); p.turn[B.head] = pitch(0.24) * roll(s * 0.04)
        case 3 where d.role == 5 || d.role == 6:                 // tapping stone, or a big swing at the anvil
            let up = 1 - k * k, big: Float = d.role == 6 ? 1 : 0.62
            p.turn[B.hips] = pitch(0.08); p.turn[B.chest] = yaw(0.16 - up * 0.30 * big) * pitch(0.26 - up * 0.24 * big)
            arm(&p, right: true, swing: -0.75 - up * 1.55 * big, out: 0.12 + up * 0.45 * big, bend: -0.45 - up * 0.45, wrist: 1.05 - up * 0.45)
            arm(&p, right: false, swing: -0.85, out: 0.02, bend: -0.50)
            p.turn[B.head] = pitch(0.14) * yaw(up * 0.08); leg(&p, right: true, swing: 0.18, bend: 0.08, foot: -0.22, out: 0.10); leg(&p, right: false, swing: -0.22, bend: 0.18, foot: 0.04, out: 0.10)
            f.brow.y = -0.012
        case 10:                                                 // sweeping from side to side
            p.turn[B.hips] = pitch(0.06); p.turn[B.chest] = yaw(s * 0.26) * pitch(0.16)
            arm(&p, right: true, swing: -0.62, out: 0.02 + s * 0.08, bend: -0.45, wrist: 1.02)
            arm(&p, right: false, swing: -0.80, out: -0.22 - s * 0.08, bend: -0.75)
            p.turn[B.head] = pitch(0.16) * yaw(-s * 0.12)
        case 11 where d.role == 7:                               // the watch wards something off
            let w = sin(d.progress * .pi)
            p.turn[B.chest] = yaw(-0.25 + w * 0.35) * pitch(0.05 + w * 0.10)
            arm(&p, right: true, swing: -1.05 - w * 0.35, out: 0.10, bend: -0.55 + w * 0.35, wrist: 0.75)
            arm(&p, right: false, swing: -0.70, out: 0.10, bend: -0.90)
            leg(&p, right: true, swing: 0.26, bend: 0.10, foot: -0.30, out: 0.10); leg(&p, right: false, swing: -0.36 - w * 0.12, bend: 0.30, foot: 0.06, out: 0.10)
            f.brow = SIMD4(f.brow.x - 0.02, -0.022, f.brow.z, f.brow.w)
        case 11:                                                 // the player reaches out: back a little, then forward and home again
            let t = d.progress, back = t < 0.28 ? sin(.pi * t / 0.28) : 0, out = t >= 0.20 ? sin(.pi * (t - 0.20) / 0.80) : 0
            p.turn[B.chest] = yaw(-back * 0.30 + out * 0.34) * pitch(out * 0.14 - back * 0.05)
            arm(&p, right: true, swing: -0.20 - back * 1.30 - out * 1.15, out: 0.14 + back * 0.20, bend: -0.35 - back * 0.95 + out * 0.15)
            arm(&p, right: false, swing: 0.05 + out * 0.45, out: 0.16, bend: -0.45)
        case 3 where d.role == 4:                                // a blow: up over the shoulder, then down hard
            let up = 1 - k * k * k
            p.turn[B.hips] = pitch(0.10 - up * 0.08); p.move[B.hips].y = -0.022 + up * 0.014
            p.turn[B.chest] = yaw(0.34 - up * 0.62) * pitch(0.34 - up * 0.46)
            arm(&p, right: true, swing: -0.80 - up * 1.75, out: 0.14 + up * 0.80, bend: -0.25 - up * 0.05, wrist: 1.25 - up * 0.50)
            arm(&p, right: false, swing: -0.95 + up * 0.45, out: -0.16 + up * 0.55, bend: -0.35 - up * 0.10)
            p.turn[B.head] = yaw(-0.10 + up * 0.30) * pitch(0.12 + up * 0.05)
            leg(&p, right: true, swing: 0.26, bend: 0.10, foot: -0.30, out: 0.10); leg(&p, right: false, swing: -0.34, bend: 0.28, foot: 0.06, out: 0.10)
            f.brow.y = -0.012; f.brow.x -= 0.012; f.mouth = SIMD4(0.13, 0.05, 0.0, f.mouth.w)
        case 5:                                                  // looking around
            p.turn[B.head] = yaw(sin(d.progress * .pi * 2) * 0.75) * pitch(-0.06)
            p.turn[B.chest] = yaw(sin(d.progress * .pi * 2) * 0.18) * p.turn[B.chest]
            f.brow.x += 0.03
        case 6:                                                  // showing the way
            arm(&p, right: true, swing: -1.45, out: 0.25 + s * 0.05, bend: -0.10)
            arm(&p, right: false, swing: 0.05, out: 0.45, bend: -1.15)
            f.mouth.z = 0.08 + 0.05 * abs(s)
        case 7:                                                  // waving, with the whole body in it
            let w = sin(d.clock * 7.5)
            p.turn[B.armR] = roll(2.55 + w * 0.10) * pitch(-0.18) * roll(-armTilt)
            p.turn[B.foreR] = roll(armTilt) * roll(0.28 + w * 0.42) * roll(-armTilt)
            p.turn[B.handR] = roll(w * 0.22)
            arm(&p, right: false, swing: 0.06, out: 0.24 + w * 0.02, bend: -0.32)
            p.turn[B.hips] = roll(-0.03 + w * 0.012); p.turn[B.chest] = roll(-0.06 - w * 0.020) * pitch(-0.05)
            p.turn[B.head] = roll(0.11 + w * 0.03) * pitch(-0.05)
            f.mouth.z = 0.17; f.mouth.x *= 0.92; f.brow.x += 0.035
        case 8:                                                  // chatting
            let talk = max(0, sin(d.clock * 9 + d.hash * 9)) * (sin(d.clock * 1.7 + d.hash * 4) > -0.2 ? 1 : 0)
            arm(&p, right: true, swing: -0.55 - s * 0.14, out: 0.20, bend: -1.05 - s * 0.20)
            arm(&p, right: false, swing: -0.35 + s * 0.14, out: 0.18, bend: -0.95 + s * 0.20)
            p.turn[B.head] = p.turn[B.head] * pitch(sin(d.progress * .pi * 4) * 0.08)
            f.mouth.z = 0.02 + talk * 0.13; f.mouth.y *= 0.8
        case 9:                                                  // on a bench: thighs forward, hands on the knees
            leg(&p, right: true, swing: -1.42, bend: 1.28, foot: 0.14, out: 0.10); leg(&p, right: false, swing: -1.42, bend: 1.32, foot: 0, out: 0.10)
            arm(&p, right: true, swing: -0.62, out: 0.10, bend: -0.55); arm(&p, right: false, swing: -0.62, out: 0.10, bend: -0.55)
            p.move[B.hips].y = -0.17
        case 12:                                                 // asleep on the back, breathing slowly
            let z = sin(d.clock * 0.9 + d.hash)
            p.size[B.chest] = V(1, 1, 1 + z * 0.03)
            p.turn[B.hips] = yaw(.pi) * pitch(-.pi / 2); p.turn[B.chest] = pitch(0)     // the head is where they look
            p.move[B.hips] = V(0, -0.43 + 0.158, -0.22)
            p.turn[B.head] = roll(0.12) * pitch(0.24)
            arm(&p, right: true, swing: -0.22, out: 0.30, bend: 0)      // one hand on the belly
            p.turn[B.foreR] = roll(armTilt) * roll(-1.35) * pitch(-0.42) * roll(-armTilt)
            arm(&p, right: false, swing: -0.05, out: 0.22, bend: -0.25)
            leg(&p, right: true, swing: -0.10, bend: 0.22, foot: 0.4, out: 0.07); leg(&p, right: false, swing: 0, bend: 0, foot: 0.4, out: 0.07)
            f.gaze.z = 0; f.mouth = SIMD4(0.10, 0.06, 0.02 + max(0, z) * 0.03, f.mouth.w)
        default: break
        }
        guard d.walk > 0.01, d.action != 9, d.action != 12 else { return p }

        // Walking: heel first, the knee folds on the way forward, arms and chest go against the legs.
        var w = Pose()
        let a = sin(d.step), c = cos(d.step), stride: Float = 0.62 * m.stride
        // Soft things come late: the arms a little, the head a little more.
        let armA = sin(d.step - m.softness * 0.75), headC = cos(d.step - m.softness * 1.1), headA = sin(d.step - m.softness * 1.1)
        func side(_ right: Bool, _ a: Float, _ c: Float, _ arm_: Float) {
            let fold = max(0, c), lift = fold * fold * (3 - 2 * fold) * m.bend
            leg(&w, right: right, swing: -a * stride - lift * 0.20 * max(1, m.bounce * 0.7), bend: 0.10 * m.bend + lift * 0.95, foot: a * stride * 0.45 - lift * 0.35 - max(0, a) * 0.18, out: 0.01)
            arm(&w, right: right, swing: arm_ * 0.62 * m.arms, out: 0.12 + 0.10 * max(0, m.arms - 1), bend: (-0.45 - max(0, -arm_) * 0.40) * m.bend, wrist: arm_ * 0.12)
        }
        side(true, a, c, armA); side(false, -a, -c, -armA)
        // Up in the middle of a step, down when both feet are on the ground, and round like a ball if the pack says so.
        let up = abs(c), press = (0.5 - up) * m.squash
        w.move[B.hips].y = up * 0.030 * m.bounce - 0.026 - 0.010 * max(0, m.bounce - 1)
        w.size[B.hips] = V(1 + press * 0.16, 1 - press * 0.16, 1 + press * 0.16); w.size[B.chest] = V(1 + press * 0.14, 1 - press * 0.18, 1 + press * 0.14)
        w.turn[B.hips] = yaw(a * 0.10) * roll(c * 0.035 + c * 0.17 * m.tilt) * pitch(0.05 * m.lean)
        w.turn[B.chest] = yaw(-a * 0.20) * roll(-c * 0.050) * pitch(0.03 * m.lean)
        w.turn[B.head] = yaw(headA * 0.10) * roll(headC * (0.03 + 0.12 * m.softness)) * pitch(-0.05 * m.lean + abs(headA) * (0.03 + 0.06 * m.softness))
        for i in 0..<Figure.boneCount {
            p.turn[i] = simd_slerp(p.turn[i], w.turn[i], d.walk); p.move[i] = simd_mix(p.move[i], w.move[i], V(repeating: d.walk)); p.size[i] = simd_mix(p.size[i], w.size[i], V(repeating: d.walk))
        }
        return p
    }

    /// In a pack that moves like a flip book everybody holds a pose for a moment. They still travel smoothly.
    private var held: [UInt64: (tick: Int, pose: Pose, gaze: SIMD4<Float>, mouth: SIMD4<Float>, brow: SIMD4<Float>)] = [:]

    func show(_ d: Doing, _ who: Person, in pack: Pack, id: UInt64, world: simd_float4x4, at: SIMD4<Float>, away: Float) {
        var f = Figure()
        f.at = at
        f.head = SIMD4(People.headAt, People.headSize.x)
        // A blink is over in a moment, so nobody is seen with half an eye open.
        let shut = max(0, min(1, (abs(sin(d.clock * 0.55 + d.hash)) - 0.9960) / 0.0025))
        f.eyes = who.eyes; f.gaze = SIMD4(sin(d.clock * 0.61 + d.hash * 2) * 0.5, 0, who.lid * (1 - shut), 1)
        f.mouth = who.mouth; f.brow = who.brow; f.coat = who.weave; f.wear = who.wear; f.more = who.more
        f.dress(pack.stuff)
        f.paint([0: who.skin, 1: who.shirt, 2: who.trousers, 3: who.shoes, 4: who.hair, 5: who.over, 6: who.extra, 7: who.iris,
                 8: V(0.45, 0.16, 0.16) * (0.55 + 0.5 * who.skin.x), 9: simd_mix(who.skin, V(0.95, 0.42, 0.36), V(repeating: 0.42)), 10: who.ink, 11: who.metal])
        if !who.isPlayer { pack.stuff.dress(&f, trade: d.role) }
        let pose: Pose, m = pack.movement
        if m.pictures > 0, id != 0 {
            // Everybody at a moment of their own, or a crowd would twitch as one.
            let tick = Int((d.clock * m.pictures + d.hash * 7).rounded(.down))
            if let h = held[id], h.tick == tick { (pose, f.gaze, f.mouth, f.brow) = (h.pose, h.gaze, h.mouth, h.brow) } else {
                pose = People.pose(d, who, m, pack.stuff, &f)
                if held.count > 400 { held.removeAll() }
                held[id] = (tick, pose, f.gaze, f.mouth, f.brow)
            }
        } else { pose = People.pose(d, who, m, pack.stuff, &f) }
        var wears = who.wears
        if let tool = who.tool, d.action == 3 || tool == .staff && d.action != 9 && d.action != 10 && d.action != 12 { wears.append(tool) }
        if d.action == 10 { wears.append(.broom) }
        let bones = pose.bones(People.joints, People.order, in: world), middle = bones[B.head] * SIMD4(People.headAt, 1), front = bones[B.head] * SIMD4(0, 0, 1, 0)
        f.middle = SIMD4(middle.x, middle.y, middle.z, 1)
        f.front = SIMD4(simd_normalize(V(front.x, front.y, front.z)), f.front.w)
        figures.show(f, bones: bones, models: wears.map { number[$0]! }, away: away)
    }
}
