// Regular stripes with strong contrast over a large area can trigger seizures, even when nothing
// moves ("Nothing flashes" in docs/VISUAL_STYLE_GUIDE.md):
//   Blockfall --stripetest        looks for them in the real picture and in every picture of a pack
// Needs no window. A picture is cut into tiles. In each one the strongest wave is found, as an ear
// finds a tone: how much of the whole pattern it makes up, and how much lighter and darker it gets.
import Accelerate
import AppKit
import Metal
import simd

private enum Stripes {
    /// Large enough for five stripes and more, or nobody would call them a pattern.
    static let side = 128
    /// A pattern counts when this much of it is one wave, or nearly, and runs one way. A grid of dots does not, nor does one edge.
    static let regular: Float = 0.30, oneWay: Float = 0.50
    static let ownPace: Float = 0.75
    /// And when it gets this much lighter and darker than what is around it. The pencil strokes the Grey once had reach 0.05.
    static let strong: Float = 0.030
    /// The share of the picture that may be striped.
    static let most: Float = 0.12          // today at most 0.05 anywhere, and 0.20 to 0.25 in a cave with those pencil strokes

    private static let setup = vDSP_create_fftsetup(7, FFTRadix(kFFTRadix2))!
    private static let soft = (0..<side).map { 0.5 - 0.5 * cos(2 * Float.pi * (Float($0) + 0.5) / Float(side)) }
    /// Every wave there can be in a tile, once: to the right, or straight down. And how fast each one is.
    struct Spot { let x, y, at: Int, f: Float }
    private static let spots: [Spot] = (1 - side / 2..<side / 2).flatMap { y in (0..<side / 2).compactMap { x in
        let f = Float(x * x + y * y).squareRoot()
        return (x > 0 || y > 0) && f >= 1.5 ? Spot(x: x, y: y, at: ((y + side) % side) * side + x, f: f) : nil
    } }

    /// The strongest wave of a tile: how regular, and how far it swings to each side, as a part of the brightness there.
    static func wave(_ tile: [Float]) -> (regular: Float, oneWay: Float, swing: Float) {
        let n = side, size = vDSP_Length(n * n)
        var mean: Float = 0, re = tile, im = [Float](repeating: 0, count: n * n), power = im
        vDSP_meanv(tile, 1, &mean, size)
        var minus = -mean
        vDSP_vsadd(tile, 1, &minus, &re, 1, size)
        for y in 0..<n { re.withUnsafeMutableBufferPointer { r in
            let row = r.baseAddress! + y * n
            vDSP_vmul(row, 1, soft, 1, row, 1, vDSP_Length(n)); var k = soft[y]; vDSP_vsmul(row, 1, &k, row, 1, vDSP_Length(n))
        } }
        re.withUnsafeMutableBufferPointer { r in im.withUnsafeMutableBufferPointer { i in
            var both = DSPSplitComplex(realp: r.baseAddress!, imagp: i.baseAddress!)
            vDSP_fft2d_zip(setup, &both, 1, 0, 7, 7, FFTDirection(FFT_FORWARD))
            vDSP_zvmags(&both, 1, &power, 1, size)
        } }
        var all: Float = 0, best = spots[0], most: Float = 0
        for s in spots where s.f >= 3.5 {                                     // slower than that is a shape and not a pattern
            let p = power[s.at]; all += p
            if p > most, s.f >= 5, s.f <= 48 { most = p; best = s }
        }
        guard all > 1e-6, mean > 0.02, most > 0 else { return (0, 0, 0) }
        func near(_ cx: Float, _ cy: Float) -> Float {
            var sum: Float = 0
            for y in Int(cy.rounded()) - 3...Int(cy.rounded()) + 3 { for x in max(0, Int(cx.rounded()) - 3)...Int(cx.rounded()) + 3 {
                let dx = Float(x) - cx, dy = Float(y) - cy
                if dx * dx + dy * dy <= 8, x < n / 2, abs(y) < n / 2, x > 0 || y > 0, x * x + y * y > 2 { sum += power[((y + n) % n) * n + x] }
            } }
            return sum
        }
        let bx = Float(best.x), by = Float(best.y), first = near(bx, by)
        // The edge of one thing holds every wave, the slower the stronger. Stripes have a pace of their own, and little at half of it.
        guard near(bx / 2, by / 2) < first * Stripes.ownPace else { return (0, 0, 0) }
        // Thin lines also have waves at twice and three times the pace.
        let own = first + (best.f * 2 < 60 ? near(bx * 2, by * 2) : 0) + (best.f * 3 < 60 ? near(bx * 3, by * 3) : 0)
        var along: Float = 0
        for s in spots where s.f >= 3.5 && abs(Float(s.x) * by - Float(s.y) * bx) <= (2 + 0.22 * s.f) * best.f { along += power[s.at] }
        let swing = 2 * first.squareRoot() / (Float(n * n) * 0.375)
        return (min(1, own / all), along / all, swing / mean)
    }

    /// Which share of a picture is striped.
    static func share(_ pixels: [Float], _ w: Int, _ h: Int) -> Float {
        let nx = w / side, ny = h / side
        var striped = [Bool](repeating: false, count: nx * ny)
        striped.withUnsafeMutableBufferPointer { out in
            nonisolated(unsafe) let out = out
            DispatchQueue.concurrentPerform(iterations: nx * ny) { i in
                var tile = [Float](repeating: 0, count: side * side)
                for y in 0..<side { for x in 0..<side { tile[y * side + x] = pixels[(i / nx * side + y) * w + i % nx * side + x] } }
                let found = wave(tile)
                out[i] = found.regular >= regular && found.oneWay >= oneWay && found.swing >= strong
            }
        }
        return Float(striped.filter { $0 }.count) / Float(max(1, striped.count))
    }
}

func runStripeTest() -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var ok = true
    func check(_ share: Float, _ what: String, _ most: Float = Stripes.most) {
        print(String(format: "STRIPES %3.0f%% %@", share * 100, what))
        if share > most { print("FAIL \(what): regular stripes with strong contrast over a large area are hard on the eyes"); ok = false }
    }
    // The measure itself: it must see stripes, and must not see noise or a soft sky.
    func made(_ f: (Float, Float) -> Float) -> Float { Stripes.share((0..<512 * 512).map { f(Float($0 % 512), Float($0 / 512)) }, 512, 512) }
    var dice: UInt32 = 7
    func roll() -> Float { dice = dice &* 1664525 &+ 1013904223; return Float(dice >> 8) / Float(1 << 24) }
    if made({ x, y in 0.5 + 0.06 * sin((x + y) * 0.45) }) < 0.9 { print("FAIL: the test does not see plain stripes"); ok = false }
    if made({ x, y in abs(((x + y * 0.6) / 11).truncatingRemainder(dividingBy: 1) - 0.5) < 0.14 ? 0.44 : 0.52 }) < 0.9 { print("FAIL: the test does not see pencil strokes"); ok = false }
    if made({ _, _ in 0.4 + 0.2 * roll() }) > 0.02 { print("FAIL: the test takes noise for stripes"); ok = false }
    if made({ x, y in 0.3 + 0.0006 * (x + y) }) > 0.02 { print("FAIL: the test takes a soft sky for stripes"); ok = false }

    // Every picture of every pack as a wall, near by and further off.
    for pack in Packs.all where !pack.isOwn && pack.look != nil {
        var worst: [(Float, String)] = []
        for file in PackPictures.files {
            var none: [PackProblem] = []
            for side in [64, 32, 16] {
                guard let p = pack.folder.picture(file, side: side, sharp: false, &none) else { break }
                let light = (0..<side * side).map { (0.299 * Float(p[$0 * 4]) + 0.587 * Float(p[$0 * 4 + 1]) + 0.114 * Float(p[$0 * 4 + 2])) / 255 }
                var all = [Float](repeating: 0, count: 256 * 256)
                for y in 0..<256 { for x in 0..<256 { all[y * 256 + x] = light[(y % side) * side + x % side] } }
                let found = Stripes.wave((0..<Stripes.side * Stripes.side).map { all[$0 / Stripes.side * 256 + $0 % Stripes.side] })
                if found.regular >= Stripes.regular, found.oneWay >= Stripes.oneWay { worst.append((found.swing, "\(file) at \(side) points")) }
            }
        }
        for w in worst.sorted(by: { $0.0 > $1.0 }).prefix(6) { print(String(format: "STRIPES swing %.3f %@ %@", w.0, pack.info.name, w.1)) }
        // A wall is made to have lines, so they may be stronger than a pattern over everything, but never harsh.
        for w in worst where w.0 > 0.13 { print("FAIL \(pack.info.name) \(w.1): a wall of it is harsh stripes"); ok = false }
    }

    // The real picture, in places where a pattern could cover everything.
    for name in ["grey", "grey-night", "village", "cave", "forest"] {
        let stage = Stage(device, lookViews.first { $0.name == name }!)
        defer { stage.close() }
        guard stage.settle(6) else { print("FAIL: never finished loading"); return false }
        if name == "cave" {
            var found = false
            for i in 0..<25 where !found { let k = (i + 12) % 25; found = stage.standInCave(Int32(k % 5 - 2) * 48, Int32(k / 5 - 2) * 48) }
            guard found else { print("FAIL: no cave with a lamp"); return false }
        }
        for choice in Look.choices {
            stage.renderer.look = choice.look
            for awake in name == "cave" ? [true, false] : [stage.view.awake] {
                stage.view.awake = awake
                for pitch in [stage.view.pitch, -0.7] {
                    let was = stage.view.pitch; stage.view.pitch = pitch
                    for _ in 0..<3 { stage.frame() }
                    guard let t = stage.frame(picture: true)?.picture else { print("FAIL: no picture"); return false }
                    let l = Light(t)
                    // BF_STRIPE_PICTURES=<folder>: what it looked at, for setting the limits.
                    if let folder = ProcessInfo.processInfo.environment["BF_STRIPE_PICTURES"], let image = cgImageFromTexture(t) {
                        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
                        _ = writeCGImagePNG(image, to: "\(folder)/\(name)\(awake ? "" : "-grey")-\(pitch == was ? "ahead" : "down")-\(choice.id).png")
                    }
                    check(Stripes.share(l.pixels, l.w, l.h), "\(name)\(awake ? "" : " in the Grey"), \(pitch == was ? "ahead" : "down"), \(choice.name)")
                    stage.view.pitch = was
                }
            }
        }
    }
    print(ok ? "STRIPETEST OK" : "STRIPETEST FAIL")
    return ok
}
