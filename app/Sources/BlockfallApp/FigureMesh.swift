import Foundation
import Metal
import simd

/// People and animals are modelled like clay (#362): soft shapes that melt into each other, given
/// as a distance to their surface, below zero inside. `FigureMesh` lays a skin of triangles over
/// them once, at the start, and ties every corner to the one or two bones closest to it. After
/// that a figure is one body that bends, and never a heap of parts.
enum Clay {
    typealias Shape = (SIMD3<Float>) -> Float

    /// An egg around `c`.
    @inline(__always)
    static func ball(_ p: SIMD3<Float>, _ c: SIMD3<Float>, _ r: SIMD3<Float>) -> Float {
        let q = (p - c) / r, k0 = simd_length(q), k1 = simd_length(q / r)
        return k1 < 1e-6 ? -r.min() : k0 * (k0 - 1) / k1
    }
    /// A rod from `a` to `b` that gets thicker or thinner on the way.
    @inline(__always)
    static func rod(_ p: SIMD3<Float>, _ a: SIMD3<Float>, _ b: SIMD3<Float>, _ ra: Float, _ rb: Float) -> Float {
        let ab = b - a, t = max(0, min(1, simd_dot(p - a, ab) / max(simd_length_squared(ab), 1e-9)))
        return simd_distance(p, a + ab * t) - (ra + (rb - ra) * t)
    }
    /// A box with soft edges.
    @inline(__always)
    static func box(_ p: SIMD3<Float>, _ c: SIMD3<Float>, _ half: SIMD3<Float>, _ round: Float) -> Float {
        let q = simd_abs(p - c) - (half - round)
        return simd_length(simd_max(q, .zero)) + min(q.max(), 0) - round
    }
    /// Two shapes run into each other over a width of `k`.
    @inline(__always)
    static func join(_ a: Float, _ b: Float, _ k: Float) -> Float {
        let h = max(k - abs(a - b), 0) / k
        return min(a, b) - h * h * k * 0.25
    }
    /// The first shape without the second.
    @inline(__always)
    static func cut(_ a: Float, _ b: Float, _ k: Float) -> Float { -join(-a, b, k) }
    /// Left and right are the same.
    @inline(__always)
    static func mirror(_ p: SIMD3<Float>) -> SIMD3<Float> { SIMD3(abs(p.x), p.y, p.z) }
}

/// A bone as a line in the model, for finding out what a corner hangs on.
struct Bone {
    let id: Int
    let a, b: SIMD3<Float>
}

/// One surface of a figure: skin, shirt, a hat. Its colour is a place in the figure's own palette.
struct Surface {
    let colour: Int
    let bones: [Bone]
    let low, high: SIMD3<Float>
    let step: Float
    let shape: Clay.Shape
    var face = false        // the front carries the painted face
    var thin = false        // a stick or a thread, which would fall apart in big triangles
}

struct FigureCorner {
    var place: SIMD3<Float>
    var facing: SIMD3<Float>
    var bones: SIMD4<UInt8>     // first bone, second bone, share of the first, colour + 128 for the face
    var shade: Float            // how open to the sky, 0 to 1
}

struct FigureMesh {
    private(set) var corners: [FigureCorner] = []
    private(set) var order: [UInt32] = []

    /// `whole` is the figure as it stands in the light, for the soft shade between its parts.
    /// `coarse` makes the same figure from fewer, bigger triangles, for seeing it from afar.
    init(_ surfaces: [Surface], whole: Clay.Shape? = nil, coarse: Float = 1) {
        for s in surfaces {
            add(Surface(colour: s.colour, bones: s.bones, low: s.low, high: s.high, step: s.step * (s.thin ? min(coarse, 1.25) : coarse), shape: s.shape, face: s.face), whole)
        }
    }

    /// Surface nets: one corner in every cell the surface runs through, one square for every edge
    /// that crosses it.
    private mutating func add(_ s: Surface, _ whole: Clay.Shape?) {
        let h = s.step
        let n = SIMD3<Int>(Int(((s.high.x - s.low.x) / h).rounded(.up)) + 2,
                           Int(((s.high.y - s.low.y) / h).rounded(.up)) + 2,
                           Int(((s.high.z - s.low.z) / h).rounded(.up)) + 2)
        let from = s.low - SIMD3<Float>(repeating: h)
        func at(_ x: Int, _ y: Int, _ z: Int) -> Int { (z * (n.y + 1) + y) * (n.x + 1) + x }
        func place(_ x: Int, _ y: Int, _ z: Int) -> SIMD3<Float> { from + SIMD3(Float(x), Float(y), Float(z)) * h }

        // Far from the surface one look is enough for a whole block of 4.
        var d = [Float](repeating: 1, count: (n.x + 1) * (n.y + 1) * (n.z + 1))
        for bz in stride(from: 0, through: n.z, by: 4) { for by in stride(from: 0, through: n.y, by: 4) {
            for bx in stride(from: 0, through: n.x, by: 4) {
                let mid = s.shape(place(bx, by, bz) + SIMD3<Float>(repeating: 1.5 * h))
                let far = abs(mid) > 5.5 * h
                for z in bz...min(bz + 3, n.z) { for y in by...min(by + 3, n.y) { for x in bx...min(bx + 3, n.x) {
                    d[at(x, y, z)] = far ? mid : s.shape(place(x, y, z))
                } } }
            }
        } }

        let first = corners.count
        var number = [Int32](repeating: -1, count: d.count)
        let e: Float = h * 0.35
        func slope(_ p: SIMD3<Float>) -> SIMD3<Float> {
            let g = SIMD3(s.shape(p + SIMD3(e, 0, 0)) - s.shape(p - SIMD3(e, 0, 0)),
                          s.shape(p + SIMD3(0, e, 0)) - s.shape(p - SIMD3(0, e, 0)),
                          s.shape(p + SIMD3(0, 0, e)) - s.shape(p - SIMD3(0, 0, e)))
            return simd_length_squared(g) > 1e-14 ? simd_normalize(g) : SIMD3(0, 1, 0)
        }
        for z in 0..<n.z { for y in 0..<n.y { for x in 0..<n.x {
            var sum = SIMD3<Float>.zero, count: Float = 0
            var v = [Float](repeating: 0, count: 8), inside = 0
            for i in 0..<8 {
                v[i] = d[at(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2))]
                if v[i] < 0 { inside += 1 }
            }
            guard inside > 0, inside < 8 else { continue }
            for (a, b) in FigureMesh.edges where (v[a] < 0) != (v[b] < 0) {
                let t = v[a] / (v[a] - v[b])
                let pa = SIMD3(Float(a & 1), Float(a >> 1 & 1), Float(a >> 2)), pb = SIMD3(Float(b & 1), Float(b >> 1 & 1), Float(b >> 2))
                sum += pa + (pb - pa) * t; count += 1
            }
            var p = place(x, y, z) + sum / count * h
            var normal = slope(p)
            p -= normal * max(-h, min(h, s.shape(p)))       // onto the surface itself
            normal = slope(p)
            number[at(x, y, z)] = Int32(corners.count - first)
            corners.append(corner(p, normal, s, whole))
        } } }

        func square(_ a: Int, _ b: Int, _ c: Int, _ e: Int, _ flip: Bool) {
            let q = [number[a], number[b], number[c], number[e]]
            guard !q.contains(-1) else { return }
            let i = q.map { UInt32(first) + UInt32($0) }
            order += flip ? [i[0], i[2], i[1], i[0], i[3], i[2]] : [i[0], i[1], i[2], i[0], i[2], i[3]]
        }
        for z in 1..<n.z { for y in 1..<n.y { for x in 1..<n.x {
            let v = d[at(x, y, z)] < 0
            if v != (d[at(x + 1, y, z)] < 0) {
                square(at(x, y - 1, z - 1), at(x, y, z - 1), at(x, y, z), at(x, y - 1, z), !v)
            }
            if v != (d[at(x, y + 1, z)] < 0) {
                square(at(x - 1, y, z - 1), at(x - 1, y, z), at(x, y, z), at(x, y, z - 1), !v)
            }
            if v != (d[at(x, y, z + 1)] < 0) {
                square(at(x - 1, y - 1, z), at(x, y - 1, z), at(x, y, z), at(x - 1, y, z), !v)
            }
        } } }
    }

    private static let edges = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)]

    private func corner(_ p: SIMD3<Float>, _ normal: SIMD3<Float>, _ s: Surface, _ whole: Clay.Shape?) -> FigureCorner {
        // The two bones that hold this corner, and how much of it is the nearer one's.
        var best = (id: 0, w: Float(0)), next = (id: 0, w: Float(0))
        for b in s.bones {
            let q = max(Clay.rod(p, b.a, b.b, 0, 0), 0.004), w = 1 / (q * q * q * q)
            if w > best.w { if b.id != best.id { next = best }; best = (b.id, w) } else if b.id != best.id, w > next.w { next = (b.id, w) }
        }
        let share = best.w / (best.w + next.w)
        var open: Float = 1
        if let whole {
            for reach in [Float(0.05), 0.11] {
                open -= max(0, reach - whole(p + normal * reach)) / reach * 0.40
            }
        }
        return FigureCorner(place: p, facing: normal,
                            bones: SIMD4(UInt8(best.id), UInt8(next.id), UInt8((share * 255).rounded()), UInt8(s.colour + (s.face ? 128 : 0))),
                            shade: max(0.25, min(1, open)))
    }
}
