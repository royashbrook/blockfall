// The meter of the flash check (#362), the same as in LookStudy.swift on the branch for the
// looks. When that is merged, keep that one and delete this file.
import Metal
import simd

/// How often a picture flashes, after the rule for television and the web: a flash is a jump in
/// brightness of a tenth and back again. Counted for 40 by 25 places of the picture.
struct FlashMeter {
    static let across = 40, down = 25
    private var turn = [Float](repeating: -1, count: across * down), up = [Int8](repeating: 0, count: across * down)
    private var jumps = [[Double]](repeating: [], count: across * down)
    private(set) var worst: Float = 0       // the largest part of the picture that flashed more than 3 times in one second
    private(set) var most = 0               // jumps in one second at the busiest place

    /// `light` is how bright each place is, 0 to 1, as light and not as the numbers in the picture.
    mutating func add(_ light: [Float], at time: Double) {
        var flashing = 0
        for i in light.indices {
            let l = light[i]
            if turn[i] < 0 { turn[i] = l }
            // `turn` follows the way the light is going. A jump is a step of a tenth the other way.
            if up[i] >= 0, l > turn[i] { if up[i] == 0, l - turn[i] >= 0.1 { up[i] = 1; jumps[i].append(time); turn[i] = l } else if up[i] == 1 { turn[i] = l } }
            else if up[i] <= 0, l < turn[i] { if up[i] == 0, turn[i] - l >= 0.1 { up[i] = -1; jumps[i].append(time); turn[i] = l } else if up[i] == -1 { turn[i] = l } }
            else if up[i] == 1, turn[i] - l >= 0.1, l < 0.8 { up[i] = -1; jumps[i].append(time); turn[i] = l }
            else if up[i] == -1, l - turn[i] >= 0.1, turn[i] < 0.8 { up[i] = 1; jumps[i].append(time); turn[i] = l }
            jumps[i].removeAll { time - $0 >= 1 }
            most = max(most, jumps[i].count)
            if jumps[i].count > 6 { flashing += 1 }        // there and back is one flash
        }
        worst = max(worst, Float(flashing) / Float(light.count))
    }

    static func light(_ t: MTLTexture) -> [Float] {
        var raw = [UInt8](repeating: 0, count: t.width * t.height * 4)
        t.getBytes(&raw, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
        return (0..<across * down).map { i in
            let x0 = i % across * t.width / across, y0 = i / across * t.height / down
            var sum: Float = 0
            for k in 0..<16 {
                let p = ((y0 + (k / 4 * 2 + 1) * t.height / down / 8) * t.width + x0 + (k % 4 * 2 + 1) * t.width / across / 8) * 4
                let c = SIMD3(Float(raw[p + 2]), Float(raw[p + 1]), Float(raw[p])) / 255
                sum += simd_dot(c * c * (c * 0.3 + 0.7), SIMD3(0.2126, 0.7152, 0.0722))        // about the screen's curve
            }
            return sum / 16
        }
    }
}
