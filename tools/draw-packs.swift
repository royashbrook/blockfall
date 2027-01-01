// Draws the pictures of the packs that come with the game (#369). Original drawings, made of shapes and
// chance with fixed seeds, so the same tool always gives the same pictures.
//
//   swift tools/draw-packs.swift packs [name of a picture]
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

struct Dice {
    var seed: UInt64
    mutating func next() -> CGFloat { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return CGFloat(seed >> 40) / CGFloat(1 << 24) }
    mutating func roll(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * next() }
}
typealias RGB = (CGFloat, CGFloat, CGFloat)
func mix(_ a: RGB, _ b: RGB, _ t: CGFloat) -> RGB { (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t) }
func lit(_ c: RGB, _ k: CGFloat) -> RGB { (min(1, c.0 * k), min(1, c.1 * k), min(1, c.2 * k)) }

/// A square of paper whose left edge continues at the right, and whose top continues at the bottom.
final class Sheet {
    static let side = 128, big = 4          // drawn four times as large, then brought down, for clean edges
    let c: CGContext
    var dice: Dice
    init(_ base: RGB, seed: UInt64) {
        let n = Sheet.side * Sheet.big
        c = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.scaleBy(x: CGFloat(Sheet.big), y: CGFloat(Sheet.big))
        dice = Dice(seed: seed)
        ink(base); c.fill(CGRect(x: 0, y: 0, width: 128, height: 128))
    }
    /// Draws with dice of its own, so that it comes out the same in every variant: what crosses an edge has to fit its neighbour.
    func same(_ seed: UInt64, _ draw: () -> Void) { let mine = dice; dice = Dice(seed: seed); draw(); dice = mine }
    /// A place away from the edges.
    func inside(_ rim: CGFloat) -> CGPoint { CGPoint(x: dice.roll(rim, 128 - rim), y: dice.roll(rim, 128 - rim)) }
    func ink(_ k: RGB, _ a: CGFloat = 1) { let q = CGColor(srgbRed: k.0, green: k.1, blue: k.2, alpha: a); c.setFillColor(q); c.setStrokeColor(q) }
    /// Whatever hangs over an edge comes back at the other one. `side`: only left and right, for the side of a block.
    func around(_ side: Bool = false, _ draw: () -> Void) {
        for dx in [CGFloat(-128), 0, 128] { for dy in side ? [CGFloat(0)] : [CGFloat(-128), 0, 128] { c.saveGState(); c.translateBy(x: dx, y: dy); draw(); c.restoreGState() } }
    }
    func blob(_ x: CGFloat, _ y: CGFloat, _ rx: CGFloat, _ ry: CGFloat, turn: CGFloat = 0) {
        c.saveGState(); c.translateBy(x: x, y: y); c.rotate(by: turn); c.fillEllipse(in: CGRect(x: -rx, y: -ry, width: rx * 2, height: ry * 2)); c.restoreGState()
    }
    /// A closed shape through points, soft or torn.
    func shape(_ p: [CGPoint], soft: Bool) {
        c.beginPath()
        if soft {
            func mid(_ a: CGPoint, _ b: CGPoint) -> CGPoint { CGPoint(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2) }
            c.move(to: mid(p.last!, p[0]))
            for i in p.indices { c.addQuadCurve(to: mid(p[i], p[(i + 1) % p.count]), control: p[i]) }
        } else { c.addLines(between: p) }
        c.closePath(); c.fillPath()
    }
    /// A ring of points with an uneven edge.
    func ring(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ n: Int, uneven: CGFloat) -> [CGPoint] {
        (0..<n).map { i in let a = CGFloat(i) / CGFloat(n) * 2 * .pi, q = r * (1 + dice.roll(-uneven, uneven)); return CGPoint(x: x + cos(a) * q, y: y + sin(a) * q) }
    }
    func line(_ p: [CGPoint], _ width: CGFloat) {
        c.setLineWidth(width); c.setLineCap(.round); c.setLineJoin(.round); c.beginPath(); c.move(to: p[0])
        if p.count == 3 { c.addQuadCurve(to: p[2], control: p[1]) } else { p.dropFirst().forEach { c.addLine(to: $0) } }
        c.strokePath()
    }
    func save(_ url: URL) {
        let n = Sheet.side
        let small = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        small.interpolationQuality = .high
        small.draw(c.makeImage()!, in: CGRect(x: 0, y: 0, width: n, height: n))
        let out = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(out, small.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(out), "could not write \(url.path)")
    }

    // ---- the three hands ----
    /// Felt: short fibres in all directions.
    func fibres(_ base: RGB, _ many: Int = 2600) {
        for _ in 0..<many {
            let x = dice.roll(0, 128), y = dice.roll(0, 128), a = dice.roll(0, 6.28), l = dice.roll(3, 9), b = dice.roll(-0.9, 0.9)
            ink(lit(base, dice.next() < 0.5 ? dice.roll(1.10, 1.45) : dice.roll(0.62, 0.88)), dice.roll(0.18, 0.45))
            let p = [CGPoint(x: x, y: y), CGPoint(x: x + cos(a + b) * l * 0.5, y: y + sin(a + b) * l * 0.5), CGPoint(x: x + cos(a) * l, y: y + sin(a) * l)]
            around { line(p, 0.55) }
        }
    }
    func stitches(_ p: [CGPoint], _ thread: RGB, long: CGFloat = 5, gap: CGFloat = 3.6, width: CGFloat = 1.7, side: Bool = false) {
        around(side) {
            c.setLineCap(.round); c.setLineWidth(width)
            for (k, shade) in [(CGFloat(-0.9), CGFloat(0.35)), (0, 1)] {     // a little shadow, then the thread
                if shade < 1 { ink((0.1, 0.06, 0.04), 0.35) } else { ink(thread) }
                c.saveGState(); c.translateBy(x: 0, y: k); c.setLineDash(phase: 0, lengths: [long, gap]); c.beginPath(); c.addLines(between: p); c.strokePath(); c.restoreGState()
            }
            c.setLineDash(phase: 0, lengths: [])
        }
    }
    /// Paint on paper: broad, half dry strokes that all go about the same way, and the grain of the sheet.
    func brush(_ colours: [RGB], way: CGFloat, many: Int = 26, side: Bool = false) {
        for _ in 0..<many {
            let k = colours[min(colours.count - 1, Int(dice.next() * CGFloat(colours.count)))], x = dice.roll(0, 128), y = dice.roll(0, 128), a = way + dice.roll(-0.22, 0.22), l = dice.roll(34, 78), w = dice.roll(6, 15)
            let hairs = (0..<Int(w * 1.5)).map { _ in (dice.roll(-w / 2, w / 2), dice.roll(0, 0.25), dice.roll(0.65, 1), dice.roll(0.10, 0.42)) }
            around(side) { for (o, from, to, alpha) in hairs {
                ink(k, alpha)
                let sx = x - sin(a) * o, sy = y + cos(a) * o
                line([CGPoint(x: sx + cos(a) * l * from, y: sy + sin(a) * l * from), CGPoint(x: sx + cos(a) * l * to, y: sy + sin(a) * l * to)], 0.9)
            } }
        }
    }
    func grain(_ much: CGFloat = 0.10) {
        for _ in 0..<5200 { ink(dice.next() < 0.5 ? (1, 1, 1) : (0.15, 0.10, 0.15), dice.roll(0.02, much)); blob(dice.roll(0, 128), dice.roll(0, 128), dice.roll(0.3, 0.8), dice.roll(0.3, 0.8)) }
    }
    /// A piece of torn paper: the white inside shows along the edge, and it throws a little shadow.
    func torn(_ p: [CGPoint], _ k: RGB, side: Bool = false) {
        around(side) {
            c.saveGState(); c.translateBy(x: 1.0, y: -1.6); ink((0.10, 0.08, 0.20), 0.28); shape(p, soft: false); c.restoreGState()
            ink((1.0, 0.99, 0.95)); shape(p, soft: false); c.setLineWidth(2.2); c.beginPath(); c.addLines(between: p + [p[0]]); c.strokePath()
            ink(k); shape(p, soft: false)
        }
    }
}

extension Sheet {
    func slab(_ r: CGRect, _ round: CGFloat) { c.addPath(CGPath(roundedRect: r, cornerWidth: min(round, r.width / 2, r.height / 2), cornerHeight: min(round, r.width / 2, r.height / 2), transform: nil)); c.fillPath() }
    /// Rows of stones that go on over the edges: the rows share the height, every second one is shifted.
    func rows(_ many: Int, _ across: Int, joint: CGFloat, uneven: CGFloat, _ draw: (CGRect, Int) -> Void) {
        let h = 128 / CGFloat(many); var n = 0
        for y in 0..<many {
            let shift = (y % 2 == 0 ? 0 : 64 / CGFloat(across)) + CGFloat(y % 3) * uneven * 0.5
            var cuts = (0..<across).map { CGFloat($0) * 128 / CGFloat(across) + shift + dice.roll(-uneven, uneven) }
            cuts.append(cuts[0] + 128)
            for x in 0..<across { draw(CGRect(x: cuts[x] + joint / 2, y: CGFloat(y) * h + joint / 2, width: cuts[x + 1] - cuts[x] - joint, height: h - joint), n); n += 1 }
        }
    }
    func torn(_ r: CGRect, _ k: RGB, rough: CGFloat = 1.6) {
        var p: [CGPoint] = []
        func side(_ a: CGPoint, _ b: CGPoint) { let n = max(2, Int(hypot(b.x - a.x, b.y - a.y) / 7)); for i in 0..<n { let t = CGFloat(i) / CGFloat(n); p.append(CGPoint(x: a.x + (b.x - a.x) * t + dice.roll(-rough, rough), y: a.y + (b.y - a.y) * t + dice.roll(-rough, rough))) } }
        let a = CGPoint(x: r.minX, y: r.minY), b = CGPoint(x: r.maxX, y: r.minY), e = CGPoint(x: r.maxX, y: r.maxY), d = CGPoint(x: r.minX, y: r.maxY)
        side(a, b); side(b, e); side(e, d); side(d, a)
        torn(p, k)
    }
}

let args = CommandLine.arguments
guard args.count > 1 else { print("draw-packs.swift <packs folder> [picture]"); exit(2) }
let home = URL(fileURLWithPath: args[1]), only = args.count > 2 ? args[2] : nil
func picture(_ pack: String, _ name: String, _ base: RGB, seed: UInt64, _ draw: (Sheet) -> Void) {
    if let only, only != name { return }
    let s = Sheet(base, seed: seed); draw(s)
    s.save(home.appendingPathComponent("\(pack)/blocks/\(name).png"))
    print("\(pack)/\(name)")
}

// ============ Fresh Morning: big, clean, soft shapes, as if just washed ============
do {
    let green: RGB = (0.37, 0.70, 0.36), young: RGB = (0.55, 0.82, 0.42), deep: RGB = (0.27, 0.59, 0.36), earth: RGB = (0.78, 0.60, 0.44)
    func tuft(_ s: Sheet, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ k: RGB) {
        s.around { for (turn, long) in [(-0.62, 0.86), (0, 1.12), (0.62, 0.86)] as [(CGFloat, CGFloat)] {
            s.c.saveGState(); s.c.translateBy(x: x, y: y); s.c.rotate(by: turn); s.ink(k); s.blob(0, size * long * 0.55, size * 0.20, size * long * 0.55); s.c.restoreGState()
        } }
    }
    func daisy(_ s: Sheet, _ x: CGFloat, _ y: CGFloat, _ r: CGFloat) {
        s.around {
            s.ink((1, 1, 0.98)); for i in 0..<6 { let a = CGFloat(i) / 6 * 2 * .pi; s.blob(x + cos(a) * r * 0.62, y + sin(a) * r * 0.62, r * 0.42, r * 0.42) }
            s.ink((1, 0.80, 0.25)); s.blob(x, y, r * 0.36, r * 0.36)
        }
    }
    func meadow(_ s: Sheet, flowers: Bool) {
        s.same(5) { for i in 0..<7 { let x = s.dice.roll(0, 128), y = s.dice.roll(0, 128), r = s.dice.roll(16, 30); s.around { s.ink(i % 2 == 0 ? young : deep, 0.15); s.blob(x, y, r * 1.3, r) } } }
        for i in 0..<6 { let p = s.inside(18); tuft(s, p.x, p.y - 8, s.dice.roll(9, 14), i % 3 == 0 ? deep : young) }
        if flowers { for _ in 0..<3 { let p = s.inside(12); daisy(s, p.x, p.y, s.dice.roll(4.5, 6)) } }
    }
    for (n, seed, flowers) in [("grass-top", 11, false), ("grass-top-2", 23, true), ("grass-top-3", 37, false), ("grass-top-4", 38, false), ("grass-top-5", 39, true), ("grass-top-6", 44, false)] as [(String, UInt64, Bool)] {
        picture("fresh-morning", n, green, seed: seed) { meadow($0, flowers: flowers) }
    }
    func ground(_ s: Sheet, side: Bool) {
        for i in 0..<8 { let x = s.dice.roll(0, 128), y = s.dice.roll(0, side ? 92 : 128), r = s.dice.roll(10, 22); s.around(side) { s.ink(lit(earth, i % 2 == 0 ? 1.10 : 0.88), 0.45); s.blob(x, y, r * 1.3, r * 0.8) } }
        for _ in 0..<6 {
            let x = s.dice.roll(0, 128), y = s.dice.roll(8, side ? 78 : 120), r = s.dice.roll(4, 8), k = lit(earth, s.dice.roll(1.14, 1.26)), a = s.dice.roll(0, 3)
            s.around(side) { s.ink(lit(earth, 0.74)); s.blob(x, y - 1.6, r * 1.25, r, turn: a); s.ink(k); s.blob(x, y, r * 1.2, r * 0.95, turn: a); s.ink((1, 1, 1), 0.28); s.blob(x - r * 0.3, y + r * 0.35, r * 0.4, r * 0.22, turn: a) }
        }
    }
    picture("fresh-morning", "dirt", earth, seed: 41) { ground($0, side: false) }
    picture("fresh-morning", "grass-side", earth, seed: 43) { s in
        ground(s, side: true)
        let drops = (0..<8).map { i in (CGFloat(i) * 16 + s.dice.roll(-2, 2), s.dice.roll(88, 97), s.dice.roll(10, 13)) }
        s.around(true) { s.ink(lit(earth, 0.62), 0.55); for (x, y, r) in drops { s.blob(x + 1, y - 5, r, r) } }
        s.around(true) { s.ink(green); s.c.fill(CGRect(x: 0, y: 96, width: 128, height: 32)); for (x, y, r) in drops { s.blob(x, y, r, r * 1.12) } }
        s.around(true) { s.ink(young, 0.85); s.c.fill(CGRect(x: 0, y: 116, width: 128, height: 12)); for (x, _, r) in drops { s.blob(x + 6, 116, r * 0.7, 6) } }
    }
}

// ============ Honey Light: felt, wool and thread ============
do {
    let green: RGB = (0.45, 0.58, 0.27), olive: RGB = (0.57, 0.63, 0.28), pine: RGB = (0.29, 0.44, 0.27), brown: RGB = (0.60, 0.40, 0.26), cream: RGB = (0.97, 0.90, 0.72), mustard: RGB = (0.93, 0.70, 0.25)
    func patch(_ s: Sheet, _ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ k: RGB, side: Bool = false) {
        let p = s.ring(x, y, r, 9, uneven: 0.10)
        s.around(side) { s.ink((0.08, 0.05, 0.03), 0.30); s.c.saveGState(); s.c.translateBy(x: 0.8, y: -1.8); s.shape(p, soft: true); s.c.restoreGState(); s.ink(k); s.shape(p, soft: true) }
        let inside = (0...40).map { i -> CGPoint in let a = CGFloat(i) / 40 * 2 * .pi; return CGPoint(x: x + cos(a) * r * 0.76, y: y + sin(a) * r * 0.76) }
        s.stitches(inside, cream, side: side)
    }
    func flower(_ s: Sheet, _ x: CGFloat, _ y: CGFloat, _ r: CGFloat) {
        s.around { s.c.setLineCap(.round); s.c.setLineWidth(2.6); for i in 0..<7 { let a = CGFloat(i) / 7 * 2 * .pi; s.ink(mustard); s.c.beginPath(); s.c.move(to: CGPoint(x: x + cos(a) * r * 0.32, y: y + sin(a) * r * 0.32)); s.c.addLine(to: CGPoint(x: x + cos(a) * r, y: y + sin(a) * r)); s.c.strokePath() }
            s.ink((0.62, 0.30, 0.18)); s.blob(x, y, r * 0.26, r * 0.26) }
    }
    func sewn(_ name: String, _ seed: UInt64, _ draw: @escaping (Sheet) -> Void) { picture("honey-light", name, green, seed: seed) { s in draw(s); s.same(7) { s.fibres(green) } } }
    sewn("grass-top", 51) { _ in }
    sewn("grass-top-2", 52) { s in patch(s, 84, 52, 27, pine) }
    sewn("grass-top-3", 53) { _ in }
    sewn("grass-top-4", 54) { s in patch(s, 34, 88, 19, olive) }
    sewn("grass-top-5", 55) { _ in }
    sewn("grass-top-6", 56) { s in patch(s, 92, 96, 14, olive); patch(s, 32, 30, 16, lit(green, 1.18)) }
    sewn("grass-top-7", 57) { _ in }
    sewn("grass-top-8", 58) { _ in }
    // Flowers and loose threads lie on top of the fibres.
    for (n, seed, spots) in [("grass-top-3", 53, [(88, 34, 9)]), ("grass-top-5", 55, [(28, 100, 8), (44, 88, 6)]), ("grass-top-8", 58, [])] as [(String, UInt64, [(CGFloat, CGFloat, CGFloat)])] {
        picture("honey-light", n, green, seed: seed) { s in s.same(7) { s.fibres(green) }; for q in spots { flower(s, q.0, q.1, q.2) }
            if spots.isEmpty { s.stitches((0...10).map { CGPoint(x: 26 + CGFloat($0) * 7.5, y: 60 + sin(CGFloat($0) / 10 * 5) * 12) }, cream) } }
    }
    picture("honey-light", "dirt", brown, seed: 71) { s in patch(s, 88, 88, 24, lit(brown, 1.22)); patch(s, 30, 36, 18, lit(brown, 0.74)); s.fibres(brown) }
    picture("honey-light", "grass-side", brown, seed: 73) { s in
        patch(s, 96, 36, 19, lit(brown, 1.24), side: true); patch(s, 34, 26, 14, lit(brown, 0.76), side: true)
        // A flap of green felt hangs over the edge, cut in waves and sewn on.
        let edge = (0...32).map { CGPoint(x: CGFloat($0) * 4, y: 88 + abs(sin(CGFloat($0) / 32 * 4 * .pi)) * -9 + 6) }
        let flap = edge + [CGPoint(x: 128, y: 130), CGPoint(x: 0, y: 130)]
        s.ink((0.06, 0.04, 0.02), 0.38); s.c.saveGState(); s.c.translateBy(x: 0, y: -3); s.shape(flap, soft: false); s.c.restoreGState(); s.ink(green); s.shape(flap, soft: false)
        s.fibres(mix(brown, green, 0.5))
        // The edge is rolled up into a thick hem that can be seen from far away.
        for (w, up, k) in (0..<9).map({ i in let t = CGFloat(i) / 8; return (21 - 18 * t, 1 + 5.5 * t, lit(green, 0.60 + 0.88 * t)) }) as [(CGFloat, CGFloat, RGB)] { s.around(true) { s.ink(k); s.c.setLineCap(.butt); s.c.setLineWidth(w); s.c.beginPath(); s.c.addLines(between: edge.map { CGPoint(x: $0.x, y: $0.y + up) }); s.c.strokePath() } }
        s.stitches(edge.map { CGPoint(x: $0.x, y: $0.y + 17) }, cream, side: true)
    }
}

// ============ Picture Book: torn paper, a wet brush and ink ============
do {
    let green: RGB = (0.33, 0.66, 0.52), light: RGB = (0.56, 0.80, 0.56), deep: RGB = (0.16, 0.47, 0.45), earth: RGB = (0.80, 0.56, 0.48), rose: RGB = (0.90, 0.70, 0.58), plum: RGB = (0.55, 0.34, 0.40), ink: RGB = (0.13, 0.12, 0.25)
    func blades(_ s: Sheet, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat) {
        let lean = (0..<3).map { _ in s.dice.roll(-0.15, 0.15) }
        s.around { s.ink(ink, 0.88); for (i, a) in [-0.55, 0.02, 0.6].enumerated() { let t = CGFloat(a) + lean[i], l = size * (i == 1 ? 1.15 : 0.85); s.line([CGPoint(x: x + CGFloat(i - 1) * 1.6, y: y), CGPoint(x: x + sin(t) * l * 0.35, y: y + l * 0.6), CGPoint(x: x + sin(t) * l, y: y + cos(t) * l)], 1.7) } }
    }
    func painted(_ name: String, _ seed: UInt64, _ draw: @escaping (Sheet) -> Void) { picture("picture-book", name, green, seed: seed) { s in s.same(6) { s.brush([light, deep, green], way: 0.5, many: 30) }; draw(s); s.grain() } }
    painted("grass-top", 81) { s in blades(s, 46, 58, 14) }
    painted("grass-top-2", 82) { s in s.torn(s.ring(82, 80, 25, 17, uneven: 0.18), deep); blades(s, 26, 26, 12) }
    painted("grass-top-3", 83) { _ in }
    painted("grass-top-4", 84) { s in blades(s, 92, 40, 15); blades(s, 34, 92, 11) }
    painted("grass-top-5", 85) { s in s.torn(s.ring(38, 44, 17, 13, uneven: 0.2), light); blades(s, 37, 38, 10) }
    painted("grass-top-6", 86) { s in blades(s, 74, 96, 12) }
    painted("grass-top-7", 87) { s in for (x, y) in [(40, 40), (52, 47), (45, 55)] as [(CGFloat, CGFloat)] { s.ink((1, 0.99, 0.95)); s.blob(x, y, 5.4, 5.4); s.ink((0.95, 0.55, 0.42)); s.blob(x, y, 4, 4) } }
    painted("grass-top-8", 88) { _ in }
    func soil(_ s: Sheet, side: Bool) {
        s.brush([rose, plum, earth], way: 0.08, many: 22, side: side)
        s.torn(s.ring(94, side ? 30 : 92, 17, 13, uneven: 0.18), rose, side: side)
        s.around(side) { s.ink(ink, 0.80); for i in 0..<5 { s.line([CGPoint(x: 22 + CGFloat(i) * 5, y: 28), CGPoint(x: 30 + CGFloat(i) * 5, y: 42)], 1.4) } }
    }
    picture("picture-book", "dirt", earth, seed: 97) { s in soil(s, side: false); s.grain() }
    picture("picture-book", "grass-side", earth, seed: 101) { s in
        soil(s, side: true)
        // A strip of green paper, torn along its lower edge.
        var edge = (0..<22).map { i in CGPoint(x: CGFloat(i) * 128 / 21, y: 92 + s.dice.roll(-7, 6)) }; edge[21].y = edge[0].y
        s.c.saveGState(); s.c.translateBy(x: 0, y: -3.2); s.ink((0.10, 0.08, 0.20), 0.30); s.shape(edge + [CGPoint(x: 128, y: 134), CGPoint(x: 0, y: 134)], soft: false); s.c.restoreGState()
        s.ink((1, 0.99, 0.95)); s.shape(edge.map { CGPoint(x: $0.x, y: $0.y - 7 + CGFloat(Int($0.x * 7) % 5) * 0.8) } + [CGPoint(x: 128, y: 134), CGPoint(x: 0, y: 134)], soft: false)
        s.ink(green); s.shape(edge.map { CGPoint(x: $0.x, y: $0.y + 5) } + [CGPoint(x: 128, y: 134), CGPoint(x: 0, y: 134)], soft: false)
        s.around(true) { for (x, k) in [(12, light), (52, deep), (90, light)] as [(CGFloat, RGB)] { s.ink(k, 0.40); for j in 0..<9 { s.line([CGPoint(x: x + CGFloat(j) * 0.8, y: 102 + CGFloat(j) * 1.9), CGPoint(x: x + 28 + CGFloat(j % 3) * 4, y: 104 + CGFloat(j) * 1.9)], 1.3) } } }
        s.grain()
    }
}

// ============ stone, brick, wood and bark, for houses and trees, in the same three hands ============
struct Tones { let stone, brick, cobble, clay, oak, birch, oakBark, birchBark, pineBark, moss, sand, gravel, snow: RGB }

// ---- Fresh Morning ----
do {
    let p = "fresh-morning"
    let t = Tones(stone: (0.70, 0.74, 0.82), brick: (0.77, 0.80, 0.87), cobble: (0.62, 0.67, 0.76), clay: (0.92, 0.52, 0.42), oak: (0.88, 0.68, 0.44), birch: (0.96, 0.88, 0.70), oakBark: (0.62, 0.45, 0.32), birchBark: (0.96, 0.95, 0.90), pineBark: (0.52, 0.36, 0.30), moss: (0.50, 0.76, 0.40), sand: (0.98, 0.89, 0.66), gravel: (0.74, 0.72, 0.72), snow: (0.97, 0.99, 1.0))
    func stones(_ name: String, _ k: RGB, _ rows: Int, _ across: Int, _ round: CGFloat, seed: UInt64, _ after: (Sheet) -> Void = { _ in }) {
        picture(p, name, lit(k, rows < 3 ? 0.74 : rows < 5 ? 0.78 : 0.82), seed: seed) { s in     // soft joints: a wall must not be stripes
            s.rows(rows, across, joint: rows < 3 ? 6 : 4.5, uneven: rows > 3 ? 1 : 3) { r, n in
                let c = lit(k, [1.0, 1.07, 0.94, 1.03, 0.97][n % 5])
                s.around { s.ink(lit(c, 0.84)); s.slab(r, round); s.ink(c); s.slab(CGRect(x: r.minX, y: r.minY + 3, width: r.width, height: r.height - 3), round)
                    s.ink((1, 1, 1), 0.34); s.slab(CGRect(x: r.minX + 5, y: r.maxY - 6.5, width: r.width * 0.44, height: 2.8), 1.4) }
            }
            after(s)
        }
    }
    stones("stone-brick", t.brick, 3, 2, 6, seed: 201); stones("cobblestone", t.cobble, 2, 2, 20, seed: 203); stones("clay-brick", t.clay, 5, 2, 4, seed: 205)
    func rock(_ s: Sheet, _ k: RGB) {
        s.same(9) { for i in 0..<7 { let x = s.dice.roll(0, 128), y = s.dice.roll(0, 128), r = s.dice.roll(18, 32), ring = s.ring(x, y, r, 7, uneven: 0.18); s.around { s.ink(lit(k, i % 2 == 0 ? 1.12 : 0.90), 0.45); s.shape(ring, soft: true) } } }
        for _ in 0..<2 { let q = s.inside(26); s.ink(lit(k, 0.66)); s.line([q, CGPoint(x: q.x + 9, y: q.y - 5), CGPoint(x: q.x + 15, y: q.y - 15)], 2.2) }
    }
    for (n, seed) in [("stone", 211), ("stone-2", 213), ("stone-3", 217)] { picture(p, n, t.stone, seed: UInt64(seed)) { rock($0, t.stone) } }
    stones("mossy-stone", t.brick, 3, 2, 6, seed: 201) { s in for _ in 0..<7 { let q = s.inside(4), r = s.dice.roll(8, 15); s.around { s.ink(lit(t.moss, 0.82)); s.blob(q.x, q.y - 2, r * 1.3, r * 0.8); s.ink(t.moss); s.blob(q.x, q.y, r * 1.25, r * 0.78); s.ink((1, 1, 1), 0.22); s.blob(q.x - r * 0.3, q.y + r * 0.25, r * 0.4, r * 0.18) } } }
    func boards(_ name: String, _ k: RGB, seed: UInt64) {
        picture(p, name, lit(k, 0.60), seed: seed) { s in
            s.rows(4, 1, joint: 3.2, uneven: 0) { r, n in
                let c = lit(k, [1.0, 1.07, 0.95, 1.03][n % 4]), x0 = CGFloat([20, 84, 52, 108][n % 4])
                s.around { s.ink(c); s.c.fill(CGRect(x: 0, y: r.minY, width: 128, height: r.height)); s.ink((1, 1, 1), 0.25); s.c.fill(CGRect(x: 0, y: r.maxY - 3.4, width: 128, height: 3.4))
                    s.ink(lit(k, 0.60)); s.c.fill(CGRect(x: x0, y: r.minY, width: 2.8, height: r.height))
                    s.ink(lit(k, 0.80)); for dx in [CGFloat(8), 122] { s.blob(x0 + dx - (dx > 100 ? 128 : 0), r.midY, 2.4, 2.4) }
                    s.ink(lit(k, 0.84)); s.line([CGPoint(x: x0 + 34, y: r.midY - 4), CGPoint(x: x0 + 56, y: r.midY + 2), CGPoint(x: x0 + 84, y: r.midY - 4)], 2.2) }
            }
        }
    }
    boards("oak-planks", t.oak, seed: 221); boards("birch-planks", t.birch, seed: 223)
    func bark(_ name: String, _ k: RGB, _ line: RGB, seed: UInt64, flat: Bool = false) {
        picture(p, "\(name)-side", k, seed: seed) { s in
            for i in 0..<5 { let x = CGFloat(i) * 25.6 + 6; s.around { s.ink(lit(k, i % 2 == 0 ? 0.88 : 1.10), 0.7); s.slab(CGRect(x: x, y: -10, width: 13, height: 150), 6) } }
            for i in 0..<(flat ? 7 : 5) { let x = s.dice.roll(6, 108), y = CGFloat(i) * (flat ? 18 : 25) + 8; s.around { s.ink(line, 0.9); if flat { s.slab(CGRect(x: x, y: y, width: s.dice.roll(12, 24), height: 4), 2) } else { s.slab(CGRect(x: x, y: y, width: 4, height: 17), 2) } } }
        }
        picture(p, "\(name)-end", line, seed: seed + 1) { s in for (r, q) in [(58, 1.0), (47, 1.12), (35, 0.98), (23, 1.12), (11, 0.92)] as [(CGFloat, CGFloat)] { s.ink(lit(mix(t.oak, k, 0.25), q)); s.blob(64, 64, r, r) } }
    }
    bark("oak-log", t.oakBark, lit(t.oakBark, 0.66), seed: 231); bark("birch-log", t.birchBark, (0.36, 0.34, 0.36), seed: 233, flat: true); bark("pine-log", t.pineBark, lit(t.pineBark, 0.64), seed: 237)
    for (n, k, seed) in [("sand", t.sand, 241), ("gravel", t.gravel, 243), ("snow", t.snow, 247)] as [(String, RGB, UInt64)] {
        picture(p, n, k, seed: seed) { s in
            s.same(12) { for i in 0..<6 { let x = s.dice.roll(0, 128), y = s.dice.roll(0, 128), r = s.dice.roll(16, 30); s.around { s.ink(lit(k, i % 2 == 0 ? 1.05 : 0.94), 0.5); s.blob(x, y, r * 1.4, r * 0.8) } } }
            if n == "gravel" { for _ in 0..<16 { let q = s.inside(3), r = s.dice.roll(4, 9), c = lit(k, s.dice.roll(0.86, 1.18)); s.around { s.ink(lit(k, 0.68)); s.blob(q.x, q.y - 1.8, r * 1.2, r); s.ink(c); s.blob(q.x, q.y, r * 1.15, r * 0.95) } } }
            else { for _ in 0..<7 { let q = s.inside(10); s.ink(lit(k, 0.90)); s.line([q, CGPoint(x: q.x + 8, y: q.y + 3), CGPoint(x: q.x + 16, y: q.y)], 1.8) } }
        }
    }
}

// ---- Honey Light: stones of felt that are sewn together, and wood that somebody carved ----
do {
    let p = "honey-light", cream: RGB = (0.97, 0.90, 0.72)
    let t = Tones(stone: (0.63, 0.60, 0.60), brick: (0.72, 0.67, 0.64), cobble: (0.56, 0.52, 0.53), clay: (0.76, 0.37, 0.24), oak: (0.76, 0.54, 0.32), birch: (0.88, 0.74, 0.52), oakBark: (0.50, 0.33, 0.20), birchBark: (0.92, 0.86, 0.74), pineBark: (0.42, 0.27, 0.19), moss: (0.50, 0.58, 0.26), sand: (0.93, 0.80, 0.54), gravel: (0.62, 0.57, 0.53), snow: (0.97, 0.94, 0.88))
    func felt(_ name: String, _ k: RGB, _ rows: Int, _ across: Int, seed: UInt64, _ after: (Sheet) -> Void = { _ in }) {
        picture(p, name, lit(k, 0.58), seed: seed) { s in
            var seams: [[CGPoint]] = []
            s.rows(rows, across, joint: 2.4, uneven: rows > 3 ? 1 : 3) { r, n in
                let c = [k, lit(k, 1.14), mix(k, t.oak, 0.18), lit(k, 0.88), mix(k, (0.55, 0.50, 0.62), 0.16)][n % 5]
                s.around { s.ink((0.06, 0.04, 0.03), 0.35); s.slab(r.offsetBy(dx: 0.6, dy: -1.8), 5); s.ink(c); s.slab(r, 5) }
                let q = r.insetBy(dx: 4.2, dy: 4.2); seams.append([CGPoint(x: q.minX, y: q.minY), CGPoint(x: q.maxX, y: q.minY), CGPoint(x: q.maxX, y: q.maxY), CGPoint(x: q.minX, y: q.maxY), CGPoint(x: q.minX, y: q.minY)])
            }
            s.fibres(k, 2000); after(s)
            for q in seams { s.stitches(q, cream, long: 4.2, gap: 3.6, width: 1.3) }
        }
    }
    felt("stone-brick", t.brick, 3, 2, seed: 301); felt("cobblestone", t.cobble, 3, 2, seed: 303); felt("clay-brick", t.clay, 4, 2, seed: 305)
    felt("mossy-stone", t.brick, 3, 2, seed: 301) { s in for _ in 0..<5 { let q = s.inside(4), r = s.dice.roll(9, 16), ring = s.ring(q.x, q.y, r, 9, uneven: 0.14); s.around { s.ink((0.06, 0.04, 0.02), 0.3); s.blob(q.x + 0.6, q.y - 1.8, r, r); s.ink(t.moss); s.shape(ring, soft: true) } }; s.fibres(t.moss, 500) }
    for (n, seed) in [("stone", 311), ("stone-2", 313), ("stone-3", 317)] { picture(p, n, t.stone, seed: UInt64(seed)) { s in
        if n != "stone" { let q = s.inside(34), r = s.dice.roll(16, 24), k = n == "stone-2" ? lit(t.stone, 1.18) : lit(t.stone, 0.80), ring = s.ring(q.x, q.y, r, 8, uneven: 0.12)
            s.ink((0.06, 0.04, 0.03), 0.3); s.blob(q.x + 0.6, q.y - 2, r, r); s.ink(k); s.shape(ring, soft: true); s.stitches((0...36).map { let a = CGFloat($0) / 36 * 2 * .pi; return CGPoint(x: q.x + cos(a) * r * 0.74, y: q.y + sin(a) * r * 0.74) }, cream) }
        s.same(14) { s.fibres(t.stone, 3000) }
    } }
    // Wood: long carved lines that flow around a knot.
    func grain(_ s: Sheet, _ k: RGB, _ y0: CGFloat, _ h: CGFloat, knot: CGPoint?) {
        for i in 0..<Int(h / 3.1) {
            let y = y0 + CGFloat(i) * 3.1 + 1, c = lit(k, i % 2 == 0 ? 0.80 : 1.13)
            let line = (0...32).map { j -> CGPoint in let x = CGFloat(j) * 4; var dy = sin(x / 128 * 2 * .pi + y0) * 1.4
                if let knot { let d = CGPoint(x: x - knot.x, y: y - knot.y), near = exp(-(d.x * d.x) / 180 - (d.y * d.y) / 90); dy += (d.y >= 0 ? 1 : -1) * near * 6 }
                return CGPoint(x: x, y: y + dy) }
            s.around(true) { s.ink(c, 0.6); s.line(line, 1.2) }
        }
        if let knot { s.ink(lit(k, 0.55)); s.blob(knot.x, knot.y, 5.5, 3.6); s.ink(lit(k, 0.78)); s.blob(knot.x, knot.y, 3, 1.8) }
    }
    func boards(_ name: String, _ k: RGB, seed: UInt64) {
        picture(p, name, lit(k, 0.66), seed: seed) { s in
            s.rows(3, 1, joint: 3, uneven: 0) { r, n in
                let c = lit(k, [1.0, 1.09, 0.93][n % 3])
                s.ink(c); s.c.fill(CGRect(x: 0, y: r.minY, width: 128, height: r.height))
                s.c.saveGState(); s.c.clip(to: CGRect(x: 0, y: r.minY, width: 128, height: r.height)); grain(s, c, r.minY, r.height, knot: n == 1 ? CGPoint(x: 40, y: r.midY) : n == 2 ? CGPoint(x: 96, y: r.midY + 3) : nil); s.c.restoreGState()
                s.ink((1, 0.95, 0.80), 0.20); s.c.fill(CGRect(x: 0, y: r.maxY - 2.4, width: 128, height: 2.4)); s.ink((0.1, 0.05, 0.02), 0.14); s.c.fill(CGRect(x: 0, y: r.minY, width: 128, height: 2.6))
                let x = CGFloat([14, 74, 114][n % 3]); s.ink(lit(k, 0.42)); s.c.fill(CGRect(x: x, y: r.minY, width: 2.6, height: r.height))
                for dx in [CGFloat(-9), 11] { s.around(true) { s.ink(lit(k, 0.40)); s.blob(x + dx, r.midY - 0.8, 3.4, 3.4); s.ink(lit(k, 1.32)); s.blob(x + dx, r.midY, 2.9, 2.9) } }
            }
        }
    }
    boards("oak-planks", t.oak, seed: 321); boards("birch-planks", t.birch, seed: 323)
    func bark(_ name: String, _ k: RGB, seed: UInt64, spots: Bool = false) {
        picture(p, "\(name)-side", lit(k, 0.84), seed: seed) { s in
            let cuts: [CGFloat] = [0, 15, 42, 58, 90, 104, 128]          // uneven, or a wall of it would be stripes
            for i in 0..<6 { let w = cuts[i + 1] - cuts[i], x = cuts[i]; s.ink(lit(k, [1.0, 0.95, 1.05][i % 3])); s.slab(CGRect(x: x + 1.4, y: -20, width: w - 2.8, height: 170), 7); s.ink(lit(k, 1.16), 0.7); s.slab(CGRect(x: x + 4, y: -20, width: 3.0, height: 170), 1.7)
                for _ in 0..<5 { let y = s.dice.roll(0, 128); s.around { s.ink(lit(k, 0.60), 0.8); s.line([CGPoint(x: x + 5, y: y), CGPoint(x: x + w / 2, y: y - 3), CGPoint(x: x + w - 5, y: y)], 1.4) } } }
            if spots { for _ in 0..<6 { let q = s.inside(8); s.ink((0.30, 0.24, 0.22)); s.slab(CGRect(x: q.x - 9, y: q.y, width: s.dice.roll(12, 22), height: 4.6), 2.3) } }
        }
        picture(p, "\(name)-end", lit(k, 0.7), seed: seed + 1) { s in s.ink(lit(t.birch, 0.94)); s.blob(64, 64, 57, 57); for i in 0..<9 { s.c.setLineWidth(1.8); s.ink(lit(t.oak, 0.74), 0.85); let r = CGFloat(i) * 6 + 5; s.c.strokeEllipse(in: CGRect(x: 64 - r, y: 65 - r * 0.96, width: r * 2, height: r * 1.92)) }; s.ink(lit(t.oak, 0.55)); s.line([CGPoint(x: 66, y: 66), CGPoint(x: 90, y: 74), CGPoint(x: 112, y: 92)], 2.4) }
    }
    bark("oak-log", t.oakBark, seed: 331); bark("birch-log", t.birchBark, seed: 333, spots: true); bark("pine-log", t.pineBark, seed: 337)
    for (n, k, seed) in [("sand", t.sand, 341), ("sand-2", t.sand, 342), ("sand-3", t.sand, 344), ("sand-4", t.sand, 345), ("gravel", t.gravel, 343), ("snow", t.snow, 347), ("snow-2", t.snow, 348)] as [(String, RGB, UInt64)] {
        picture(p, n, k, seed: seed) { s in
            if n == "gravel" { for i in 0..<14 { let q = s.inside(2), r = s.dice.roll(6, 11); s.around { s.ink((0.06, 0.04, 0.03), 0.3); s.blob(q.x + 0.5, q.y - 1.8, r, r); s.ink([lit(k, 1.2), lit(k, 0.8), t.brick][i % 3]); s.blob(q.x, q.y, r, r) } } }
            s.same(18) { s.fibres(k, 2800) }
            if n == "sand-3" { s.stitches((0...9).map { CGPoint(x: 30 + CGFloat($0) * 7, y: 50 + sin(CGFloat($0) / 9 * 5) * 9) }, lit(k, 0.72)) }
            if n == "snow-2" { for _ in 0..<5 { let q = s.inside(12); for i in 0..<3 { let a = CGFloat(i) * .pi / 3; s.ink((0.72, 0.78, 0.88)); s.line([CGPoint(x: q.x - cos(a) * 6, y: q.y - sin(a) * 6), CGPoint(x: q.x + cos(a) * 6, y: q.y + sin(a) * 6)], 1.6) } } }
        }
    }
}

// ---- Picture Book: every stone torn out of paper, wood in one stroke of a wide brush ----
do {
    let p = "picture-book", ink: RGB = (0.13, 0.12, 0.25)
    let t = Tones(stone: (0.66, 0.67, 0.80), brick: (0.78, 0.76, 0.86), cobble: (0.58, 0.58, 0.74), clay: (0.94, 0.48, 0.42), oak: (0.90, 0.64, 0.44), birch: (0.98, 0.85, 0.64), oakBark: (0.56, 0.36, 0.38), birchBark: (0.98, 0.95, 0.88), pineBark: (0.44, 0.28, 0.36), moss: (0.42, 0.70, 0.52), sand: (0.99, 0.87, 0.64), gravel: (0.70, 0.66, 0.74), snow: (0.98, 0.98, 1.0))
    func paper(_ name: String, _ k: RGB, _ rows: Int, _ across: Int, seed: UInt64, _ after: (Sheet) -> Void = { _ in }) {
        picture(p, name, lit(mix(k, ink, 0.45), 0.9), seed: seed) { s in
            s.rows(rows, across, joint: 6, uneven: 4) { r, n in
                let c = [k, lit(k, 1.10), mix(k, (0.52, 0.42, 0.72), 0.22), lit(k, 0.90), mix(k, (0.98, 0.80, 0.62), 0.25)][n % 5]
                s.torn(r, c)
                if n % 3 == 1 { s.around { s.ink(ink, 0.7); for i in 0..<4 { s.line([CGPoint(x: r.minX + 8 + CGFloat(i) * 4, y: r.minY + 5), CGPoint(x: r.minX + 12 + CGFloat(i) * 4, y: r.minY + 13)], 1.2) } } }
            }
            after(s); s.grain()
        }
    }
    paper("stone-brick", t.brick, 3, 2, seed: 401); paper("cobblestone", t.cobble, 3, 2, seed: 403); paper("clay-brick", t.clay, 4, 2, seed: 405)
    paper("mossy-stone", t.brick, 3, 2, seed: 401) { s in for _ in 0..<4 { let q = s.inside(10); s.torn(s.ring(q.x, q.y, s.dice.roll(9, 17), 11, uneven: 0.2), t.moss) } }
    for (n, seed) in [("stone", 411), ("stone-2", 413), ("stone-3", 417)] { picture(p, n, t.stone, seed: UInt64(seed)) { s in
        s.same(15) { s.brush([lit(t.stone, 1.16), lit(t.stone, 0.82), mix(t.stone, (0.60, 0.46, 0.74), 0.3)], way: -0.35, many: 20) }
        if n == "stone-2" { let q = s.inside(34); s.torn(s.ring(q.x, q.y, 22, 13, uneven: 0.2), lit(t.stone, 1.14)) }
        let q = s.inside(28); s.ink(ink, 0.8); s.line([q, CGPoint(x: q.x + 9, y: q.y - 4), CGPoint(x: q.x + 13, y: q.y - 15)], 1.6); s.line([CGPoint(x: q.x + 9, y: q.y - 5), CGPoint(x: q.x + 17, y: q.y - 6)], 1.2); s.grain()
    } }
    func stroke(_ s: Sheet, _ k: RGB, _ r: CGRect, up: Bool = false) {
        // One pull of a wide, half dry brush: hundreds of hairs side by side.
        let n = Int((up ? r.width : r.height) * 1.6)
        for i in 0..<n { let o = CGFloat(i) / CGFloat(n), c = lit(k, s.dice.roll(0.80, 1.20)), a = s.dice.roll(0.3, 0.8), w = s.dice.roll(-1, 1)
            s.around(!up) { s.ink(c, a); if up { s.line([CGPoint(x: r.minX + o * r.width, y: -6), CGPoint(x: r.minX + o * r.width + w, y: 64), CGPoint(x: r.minX + o * r.width, y: 134)], 1.1) } else { s.line([CGPoint(x: r.minX, y: r.minY + o * r.height), CGPoint(x: r.midX, y: r.minY + o * r.height + w), CGPoint(x: r.maxX, y: r.minY + o * r.height)], 1.1) } } }
    }
    func boards(_ name: String, _ k: RGB, seed: UInt64) {
        picture(p, name, k, seed: seed) { s in
            s.rows(4, 1, joint: 0, uneven: 0) { r, n in stroke(s, [k, lit(k, 0.88), lit(k, 1.10), mix(k, (0.80, 0.42, 0.46), 0.25)][n % 4], CGRect(x: 0, y: r.minY, width: 128, height: r.height))
                s.ink(ink, 0.85); let y = r.minY + 0.8; s.line((0...16).map { CGPoint(x: CGFloat($0) * 8, y: y + sin(CGFloat($0) * .pi / 4) * 0.8) }, n % 2 == 0 ? 2.0 : 1.4)
                let x = CGFloat([22, 90, 56, 112][n % 4]); s.line([CGPoint(x: x, y: r.minY + 1), CGPoint(x: x + 1, y: r.maxY)], 1.6); s.blob(x + 7, r.midY, 1.6, 1.6); s.blob(x - 7, r.midY + 1, 1.5, 1.5) }
            s.grain()
        }
    }
    boards("oak-planks", t.oak, seed: 421); boards("birch-planks", t.birch, seed: 423)
    func bark(_ name: String, _ k: RGB, seed: UInt64, flat: Bool = false) {
        picture(p, "\(name)-side", k, seed: seed) { s in
            stroke(s, k, CGRect(x: 0, y: 0, width: 128, height: 128), up: true)
            s.ink(ink, 0.85)
            for i in 0..<9 { let x = s.dice.roll(6, 120), y = CGFloat(i) * 14 + s.dice.roll(0, 6); s.around { if flat { s.line([CGPoint(x: x, y: y), CGPoint(x: x + 9, y: y + 2), CGPoint(x: x + 19, y: y)], 3.2) } else { s.line([CGPoint(x: x, y: y), CGPoint(x: x + 2.5, y: y + 9), CGPoint(x: x, y: y + 20)], 2.0) } } }
            s.grain()
        }
        picture(p, "\(name)-end", lit(k, 0.8), seed: seed + 1) { s in s.torn(s.ring(64, 64, 55, 26, uneven: 0.03), t.birch); s.ink(ink, 0.8); var q: [CGPoint] = []; for i in 0..<120 { let a = CGFloat(i) * 0.22, r = CGFloat(i) * 0.40 + 1; q.append(CGPoint(x: 64 + cos(a) * r, y: 64 + sin(a) * r)) }; s.line(q, 1.7); s.grain() }
    }
    bark("oak-log", t.oakBark, seed: 431); bark("birch-log", t.birchBark, seed: 433, flat: true); bark("pine-log", t.pineBark, seed: 437)
    for (n, k, seed) in [("sand", t.sand, 441), ("gravel", t.gravel, 443), ("snow", t.snow, 447)] as [(String, RGB, UInt64)] {
        picture(p, n, k, seed: seed) { s in
            s.same(16) { s.brush([lit(k, 1.08), lit(k, 0.90), mix(k, (0.80, 0.62, 0.84), n == "snow" ? 0.18 : 0.12)], way: 0.12, many: 18) }
            if n == "gravel" { for i in 0..<9 { let q = s.inside(4); s.torn(s.ring(q.x, q.y, s.dice.roll(6, 12), 9, uneven: 0.2), lit(k, [1.18, 0.82, 1.0][i % 3])) } }
            else { s.ink(n == "snow" ? (0.52, 0.56, 0.80) : ink, 0.55); for _ in 0..<7 { let q = s.inside(8); s.blob(q.x, q.y, 1.4, 1.4) } }
            s.grain()
        }
    }
}

// ============ everything else, one idea for each block and a hand for each pack ============
struct Hand {
    let pack: String
    let ground: (Sheet, RGB) -> Void                        // the whole square
    let piece: (Sheet, [CGPoint], RGB) -> Void              // something that lies on it
    let mark: (Sheet, [CGPoint], RGB, CGFloat) -> Void      // a thin line
    let finish: (Sheet) -> Void
    let stone: RGB, dark: RGB, wood: RGB, bark: RGB, pale: RGB, iron: RGB, red: RGB
}
func box(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, cut: CGFloat = 4) -> [CGPoint] {
    [(x + cut, y), (x + w - cut, y), (x + w, y + cut), (x + w, y + h - cut), (x + w - cut, y + h), (x + cut, y + h), (x, y + h - cut), (x, y + cut)].map { CGPoint(x: $0.0, y: $0.1) }
}
func disc(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ n: Int = 22) -> [CGPoint] { (0..<n).map { let a = CGFloat($0) / CGFloat(n) * 2 * .pi; return CGPoint(x: x + cos(a) * r, y: y + sin(a) * r) } }
func gem(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, turn: CGFloat) -> [CGPoint] {
    [(0, 1), (0.8, 0.35), (0.7, -0.6), (0, -1), (-0.75, -0.5), (-0.8, 0.4)].map { (p: (CGFloat, CGFloat)) in let a = p.0 * w, b = p.1 * h; return CGPoint(x: x + a * cos(turn) - b * sin(turn), y: y + a * sin(turn) + b * cos(turn)) }
}
func curl(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat, turns: CGFloat = 2) -> [CGPoint] { (0...40).map { let t = CGFloat($0) / 40, a = t * turns * 2 * .pi; return CGPoint(x: x + cos(a) * r * t, y: y + sin(a) * r * t) } }

let hands = [
    Hand(pack: "fresh-morning",
         ground: { s, k in for i in 0..<7 { let x = s.dice.roll(0, 128), y = s.dice.roll(0, 128), r = s.dice.roll(16, 30); s.around { s.ink(lit(k, i % 2 == 0 ? 1.10 : 0.91), 0.5); s.blob(x, y, r * 1.3, r * 0.9) } } },
         piece: { s, p, k in
             s.ink(lit(k, 0.68)); s.c.saveGState(); s.c.translateBy(x: 0, y: -2.6); s.shape(p, soft: false); s.c.setLineJoin(.round); s.c.setLineWidth(3); s.c.addLines(between: p + [p[0]]); s.c.strokePath(); s.c.restoreGState()
             s.ink(k); s.shape(p, soft: false); s.c.setLineJoin(.round); s.c.setLineWidth(3); s.c.addLines(between: p + [p[0]]); s.c.strokePath()
             let b = p.reduce(CGRect(origin: p[0], size: .zero)) { $0.union(CGRect(origin: $1, size: .zero)) }
             s.ink((1, 1, 1), 0.36); s.slab(CGRect(x: b.minX + b.width * 0.24, y: b.maxY - b.height * 0.24, width: b.width * 0.34, height: max(2, b.height * 0.07)), 2) },
         mark: { s, p, k, w in s.ink(k); s.line(p, w * 1.3) }, finish: { _ in },
         stone: (0.70, 0.74, 0.82), dark: (0.38, 0.38, 0.52), wood: (0.88, 0.68, 0.44), bark: (0.62, 0.45, 0.32), pale: (0.99, 0.95, 0.84), iron: (0.50, 0.55, 0.66), red: (0.93, 0.36, 0.38)),
    Hand(pack: "honey-light",
         ground: { s, k in s.same(21) { s.fibres(k, 3000) } },
         piece: { s, p, k in
             s.ink((0.06, 0.04, 0.03), 0.34); s.c.saveGState(); s.c.translateBy(x: 0.8, y: -2.2); s.shape(p, soft: false); s.c.restoreGState(); s.ink(k); s.shape(p, soft: false)
             s.c.saveGState(); s.c.addLines(between: p); s.c.closePath(); s.c.clip(); s.fibres(k, 1700); s.c.restoreGState()
             let m = CGPoint(x: p.map(\.x).reduce(0, +) / CGFloat(p.count), y: p.map(\.y).reduce(0, +) / CGFloat(p.count)), far = p.map { hypot($0.x - m.x, $0.y - m.y) }.max()!, t = 1 - 4.5 / max(far, 9)
             if far > 9 { let q = p.map { CGPoint(x: m.x + ($0.x - m.x) * t, y: m.y + ($0.y - m.y) * t) }; s.stitches(q + [q[0]], k.0 + k.1 + k.2 > 2.2 ? (0.66, 0.42, 0.26) : (0.97, 0.90, 0.72), long: 4, gap: 3.4, width: 1.3) } },
         mark: { s, p, k, w in s.stitches(p, k, long: 5, gap: 2.6, width: w) }, finish: { _ in },
         stone: (0.63, 0.60, 0.60), dark: (0.33, 0.28, 0.36), wood: (0.76, 0.54, 0.32), bark: (0.50, 0.33, 0.20), pale: (0.97, 0.90, 0.72), iron: (0.38, 0.36, 0.38), red: (0.76, 0.28, 0.22)),
    Hand(pack: "picture-book",
         ground: { s, k in s.same(22) { s.brush([lit(k, 1.14), lit(k, 0.84), mix(k, (0.66, 0.46, 0.76), 0.18)], way: 0.3, many: 24) } },
         piece: { s, p, k in
             var q: [CGPoint] = []; for i in p.indices { let a = p[i], b = p[(i + 1) % p.count], n = max(1, Int(hypot(b.x - a.x, b.y - a.y) / 7)); for j in 0..<n { let t = CGFloat(j) / CGFloat(n); q.append(CGPoint(x: a.x + (b.x - a.x) * t + s.dice.roll(-1, 1), y: a.y + (b.y - a.y) * t + s.dice.roll(-1, 1))) } }
             s.torn(q, k) },
         mark: { s, p, k, w in s.ink(lit(mix(k, (0.13, 0.12, 0.25), 0.75), 1), 0.9); s.line(p, w * 0.9) }, finish: { $0.grain() },
         stone: (0.66, 0.67, 0.80), dark: (0.36, 0.30, 0.50), wood: (0.90, 0.64, 0.44), bark: (0.56, 0.36, 0.38), pale: (1.0, 0.96, 0.86), iron: (0.34, 0.34, 0.50), red: (0.92, 0.38, 0.42)),
]
for (at, h) in hands.enumerated() {
    func block(_ name: String, _ base: RGB, _ seed: Int, _ draw: @escaping (Sheet) -> Void) { picture(h.pack, name, base, seed: UInt64(600 + at * 100 + seed)) { s in h.ground(s, base); draw(s); h.finish(s) } }
    func upright(_ s: Sheet, _ k: RGB, _ many: Int) {       // boards from top to bottom
        let w = 128 / CGFloat(many)
        for i in 0..<many { let c = lit(k, [1.0, 1.08, 0.93, 1.04][i % 4]); s.ink(c, 0.75); s.c.fill(CGRect(x: CGFloat(i) * w, y: 0, width: w, height: 128)) }
        h.ground(s, k)
        for i in 0..<many { s.ink(lit(k, 0.70)); s.c.fill(CGRect(x: CGFloat(i) * w, y: 0, width: 2.2, height: 128)) }
    }
    // ---- in the ground ----
    let nuggets: [(CGFloat, CGFloat, CGFloat)] = [(36, 88, 15), (88, 94, 11), (92, 42, 16), (40, 34, 11), (64, 64, 8)]
    for (n, name, k) in [(1, "coal-ore", (0.23, 0.22, 0.30)), (2, "copper-ore", (0.95, 0.56, 0.32)), (3, "iron-ore", (0.95, 0.82, 0.70))] as [(Int, String, RGB)] {
        block(name, h.stone, n) { s in for (x, y, r) in nuggets { let w = s.dice.roll(1.0, 1.25); h.piece(s, s.ring(x, y, r, 8, uneven: 0.10).map { CGPoint(x: x + ($0.x - x) * w, y: $0.y) }, k) } }
    }
    block("crystal-ore", h.stone, 4) { s in for (i, q) in nuggets.enumerated() { h.piece(s, gem(q.0, q.1, q.2 * 0.66, q.2 * 1.2, turn: CGFloat(i) * 0.9 - 1.2), i % 2 == 0 ? (0.70, 0.50, 0.95) : (0.84, 0.68, 1.0)) } }
    block("clay", at == 1 ? (0.60, 0.64, 0.66) : (0.66, 0.74, 0.84), 5) { s in for y in [CGFloat(26), 70, 108] { h.mark(s, [CGPoint(x: 30, y: y), CGPoint(x: 62, y: y + 7), CGPoint(x: 96, y: y)], lit(h.stone, 0.78), 1.8) } }
    block("ice", at == 1 ? (0.72, 0.84, 0.88) : (0.66, 0.87, 0.98), 6) { s in
        for (x, y, l) in [(20, 66, 34), (34, 62, 46), (82, 22, 26)] as [(CGFloat, CGFloat, CGFloat)] { s.ink((1, 1, 1), 0.8); s.line([CGPoint(x: x, y: y), CGPoint(x: x + l, y: y + l)], 4.4) }
        h.mark(s, [CGPoint(x: 84, y: 104), CGPoint(x: 96, y: 88), CGPoint(x: 112, y: 84)], (0.42, 0.66, 0.86), 1.5) }
    block("dim-stone", h.dark, 7) { s in h.piece(s, s.ring(82, 78, 21, 8, uneven: 0.12), lit(h.dark, 1.16)); h.mark(s, [CGPoint(x: 26, y: 40), CGPoint(x: 38, y: 34), CGPoint(x: 44, y: 20)], lit(h.dark, 0.6), 2) }
    block("dim-dirt", mix(h.bark, h.dark, 0.55), 8) { s in for (x, y, r) in [(34, 86, 10), (92, 70, 13), (52, 30, 8)] as [(CGFloat, CGFloat, CGFloat)] { h.piece(s, s.ring(x, y, r, 8, uneven: 0.12), lit(mix(h.bark, h.dark, 0.55), 1.24)) } }
    block("trodden-snow", (0.84, 0.88, 0.96), 9) { s in for (x, y, a) in [(34, 84, 0.3), (88, 96, -0.2), (64, 34, 0.1)] as [(CGFloat, CGFloat, CGFloat)] { s.ink((0.60, 0.68, 0.86), 0.55); s.blob(x, y, 11, 18, turn: a); s.ink((0.74, 0.80, 0.93)); s.blob(x + 1, y - 2, 9, 15, turn: a) } }
    // ---- in a house ----
    block("wool", h.pale, 10) { s in for (x, y) in [(32, 32), (96, 30), (64, 66), (30, 98), (98, 98)] as [(CGFloat, CGFloat)] { h.mark(s, curl(x, y, 14), lit(h.pale, 0.80), 2) } }
    block("crafting-table-top", h.wood, 11) { s in      // a plan on a mat, a pencil and a ruler
        h.piece(s, box(8, 8, 112, 112, cut: 7), mix(h.bark, (0.30, 0.56, 0.52), 0.6)); h.piece(s, box(20, 32, 62, 72, cut: 3), h.pale)
        h.mark(s, [CGPoint(x: 32, y: 48), CGPoint(x: 32, y: 74), CGPoint(x: 50, y: 90), CGPoint(x: 69, y: 74), CGPoint(x: 69, y: 48), CGPoint(x: 32, y: 48)], (0.30, 0.46, 0.72), 2)
        h.piece(s, box(92, 24, 14, 84, cut: 2), lit(h.wood, 1.16)); for i in 0..<7 { h.mark(s, [CGPoint(x: 93, y: 34 + CGFloat(i) * 10.5), CGPoint(x: i % 2 == 0 ? 101 : 98, y: 34 + CGFloat(i) * 10.5)], h.bark, 1.4) }
        h.piece(s, [CGPoint(x: 22, y: 17), CGPoint(x: 70, y: 17), CGPoint(x: 82, y: 21), CGPoint(x: 70, y: 25), CGPoint(x: 22, y: 25)], (0.97, 0.72, 0.26)) }
    block("crafting-table-side", h.wood, 12) { s in
        h.piece(s, box(-6, 104, 140, 20, cut: 2), lit(h.wood, 1.05)); for x in [CGFloat(8), 68] { h.piece(s, box(x, 56, 52, 40), lit(h.wood, 0.90)); h.piece(s, disc(x + 26, 76, 5), h.iron) }
        h.piece(s, box(-6, 6, 140, 40, cut: 2), lit(h.wood, 0.95)); h.mark(s, [CGPoint(x: 14, y: 26), CGPoint(x: 64, y: 30), CGPoint(x: 114, y: 26)], h.bark, 1.8) }
    block("chest", h.wood, 13) { s in upright(s, mix(h.wood, (0.90, 0.55, 0.25), 0.25), 5); for y in [CGFloat(40), 92] { h.mark(s, [CGPoint(x: 8, y: y), CGPoint(x: 18, y: y + 3), CGPoint(x: 24, y: y)], h.bark, 1.6) } }
    block("oak-door", h.wood, 14) { s in
        upright(s, lit(h.wood, 0.90), 4); for y in [CGFloat(12), 98] { h.piece(s, box(3, y, 122, 18, cut: 3), lit(h.wood, 1.08)); for x in [CGFloat(16), 64, 112] { h.piece(s, disc(x, y + 9, 3), h.iron) } }
        h.piece(s, gem(64, 64, 20, 22, turn: 0), (0.99, 0.84, 0.46)) }
    block("bed", h.red, 15) { s in
        for (i, q) in [(4, 4), (68, 4), (4, 68), (68, 68)].enumerated() { let k = [h.red, h.pale, mix(h.pale, (0.96, 0.66, 0.26), 0.6), lit(h.red, 0.88)][i]; h.piece(s, box(CGFloat(q.0), CGFloat(q.1), 56, 56), k)
            h.piece(s, gem(CGFloat(q.0) + 28, CGFloat(q.1) + 28, 11, 11, turn: 0), i == 0 || i == 3 ? h.pale : h.red) } }
    block("iron-bars", h.iron, 16) { s in for (x, y) in [(20, 24), (64, 24), (108, 24), (20, 88), (64, 88), (108, 88)] as [(CGFloat, CGFloat)] { h.piece(s, disc(x, y, 5), lit(h.iron, 1.35)) } }
    // ---- lights and wonders ----
    block("glow-block", (0.98, 0.78, 0.40), 17) { s in h.piece(s, disc(64, 64, 42), (1.0, 0.88, 0.56)); h.piece(s, disc(64, 64, 22), (1.0, 0.96, 0.78)) }
    block("beacon", (0.36, 0.76, 0.86), 18) { s in h.piece(s, (0..<10).map { let a = CGFloat($0) * .pi / 5 + .pi / 2, r: CGFloat = $0 % 2 == 0 ? 46 : 22; return CGPoint(x: 64 + cos(a) * r, y: 62 + sin(a) * r) }, (0.84, 0.99, 0.98)) }
    block("crystal-lamp", (0.74, 0.60, 0.92), 19) { s in for (x, y, r, a) in [(64, 64, 32, 0), (28, 30, 15, 0.5), (102, 34, 14, -0.5), (30, 100, 13, -0.4), (100, 100, 15, 0.4)] as [(CGFloat, CGFloat, CGFloat, CGFloat)] { h.piece(s, gem(x, y, r * 0.66, r, turn: a), r > 20 ? (0.93, 0.85, 1.0) : (0.82, 0.70, 0.98)) } }
    block("color-crystal", (0.92, 0.42, 0.74), 20) { s in for (i, q) in [(64, 64, 30), (24, 96, 16), (104, 100, 18), (106, 28, 16), (26, 26, 18)].enumerated() { h.piece(s, gem(CGFloat(q.0), CGFloat(q.1), CGFloat(q.2) * 0.7, CGFloat(q.2), turn: CGFloat(i) * 1.1), ([(1.0, 0.72, 0.88), (0.60, 0.86, 1.0), (1.0, 0.88, 0.50), (0.68, 0.94, 0.66), (0.80, 0.66, 1.0)] as [RGB])[i]) } }
    block("warp-totem", (0.64, 0.50, 0.86), 21) { s in h.piece(s, disc(64, 64, 46), (0.46, 0.34, 0.70)); h.mark(s, curl(64, 64, 36, turns: 2.5), (0.96, 0.88, 1.0), 4); for (x, y) in [(14, 14), (114, 14), (14, 114), (114, 114)] as [(CGFloat, CGFloat)] { h.piece(s, gem(x, y, 8, 8, turn: 0), (0.98, 0.86, 0.50)) } }
}
