// Shapes that went wrong once (#369):
//   Blockfall --shapetest
// Crowns that reach so far out of their blocks that an axe misses them, a bowl full of holes, and an
// outline that draws on people instead of around them. Needs no window.
import AppKit
import CBlockcore
import Metal
import simd

func runShapeTest() -> Bool {
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var ok = true
    func check(_ fine: Bool, _ what: @autoclosure () -> String) { if !fine { ok = false; print("FAIL \(what())") } }

    // ---- what people hold and wear: as many parts and holes in every version as the clay itself has ----
    func form(_ s: Surface, _ coarse: Float) -> (parts: Int, holes: Int, open: Int) {
        let m = FigureMesh([s], coarse: coarse)
        var root = Array(0..<m.corners.count), edges: [SIMD2<UInt32>: Int] = [:]
        func top(_ i: Int) -> Int { var i = i; while root[i] != i { root[i] = root[root[i]]; i = root[i] }; return i }
        var used = Set<Int>()
        for t in stride(from: 0, to: m.order.count, by: 3) { for k in 0..<3 {
            let a = m.order[t + k], b = m.order[t + (k + 1) % 3]
            used.insert(Int(a)); edges[SIMD2(min(a, b), max(a, b)), default: 0] += 1
            root[top(Int(a))] = top(Int(b))
        } }
        let parts = Set(used.map(top)).count, round = used.count - edges.count + m.order.count / 3
        return (parts, parts - round / 2, edges.values.filter { $0 != 2 }.count)
    }
    for piece in People.Piece.allCases { for (i, s) in People.surfaces(piece).enumerated() {
        let clay = form(s, 0.6)
        for (v, coarse) in Figures.coarse.enumerated() {
            let made = form(s, coarse)
            if made.parts != clay.parts || made.holes != clay.holes { print("SHAPE \(piece), surface \(i), version \(v): \(made.parts) parts and \(made.holes) holes, modelled \(clay.parts) and \(clay.holes)") }
            check(made.parts > 0, "\(piece), surface \(i), vanishes in version \(v)")
            // Near by everything is whole. One hole more is a lock of hair that touches the head.
            check(v > 0 || (made.parts == clay.parts && abs(made.holes - clay.holes) <= 1), "\(piece), surface \(i), falls apart: \(made) instead of \(clay)")
            check(piece != .pestle || (made.parts == clay.parts && made.holes == clay.holes && clay.holes == 0), "the herbalist's bowl or pestle has holes or falls apart, surface \(i), version \(v)")
        }
    } }

    // ---- crowns, as the shader itself moves the corners ----
    guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue() else { print("SKIP: no Metal device"); return ok }
    do {
        let source = Renderer.shaderSource + """

        kernel void bunchReach(device float* out [[buffer(0)]], constant LkTable& K [[buffer(7)]], uint i [[thread_position_in_grid]]) {
            float3 block = float3(float(i % 16u) + 100.0, float((i / 256u) % 8u) + 20.0, float((i / 16u) % 16u) + 100.0);
            float most = 0.0;
            for (uint a = 0u; a < 400u; ++a) {
                float up = 1.0 - 2.0 * (float(a) + 0.5) / 400.0, round = float(a) * 2.39996;
                float3 way = float3(cos(round) * sqrt(1.0 - up * up), up, sin(round) * sqrt(1.0 - up * up));
                float3 lp = 0.5 + way * float3(0.88, 0.82, 0.88), nm = way, at = block;
                lkBunch(K, block, lp, nm, at);
                float3 d = abs(lp - 0.5);
                most = max(most, max(d.x, max(d.y, d.z)) - 0.5);
            }
            out[i] = most;
        }
        """
        let lib = try device.makeLibrary(source: source, options: Look.options(for: Look.plain)), pipe = try device.makeComputePipelineState(function: lib.makeFunction(name: "bunchReach")!)
        for look in Look.all {
            let out = device.makeBuffer(length: 2048 * 4, options: .storageModeShared)!, cmd = queue.makeCommandBuffer()!, enc = cmd.makeComputeCommandEncoder()!
            enc.setComputePipelineState(pipe); enc.setBuffer(out, offset: 0, index: 0)
            look.table().withUnsafeBytes { enc.setBytes($0.baseAddress!, length: $0.count, index: Look.slot) }
            enc.dispatchThreads(MTLSize(width: 2048, height: 1, depth: 1), threadsPerThreadgroup: MTLSize(width: 32, height: 1, depth: 1))
            enc.endEncoding(); cmd.commit(); cmd.waitUntilCompleted()
            let far = UnsafeBufferPointer(start: out.contents().bindMemory(to: Float.self, capacity: 2048), count: 2048).max()!
            print(String(format: "SHAPE %@: a leaf reaches %.2f blocks out of its block", look.name, far))
            check(far > 0.1 && far <= 0.60, "\(look.name): leaves reach too far out of their blocks, an axe would miss them")
        }
    } catch { check(false, "the crowns could not be measured: \(error)") }

    // ---- the outline goes around somebody and not over them ----
    guard ProcessInfo.processInfo.environment["BF_OWN_PACKS"] != nil else { print("FAIL: this needs BF_OWN_PACKS, so that it never touches anybody's packs"); return false }
    do {
        let drawn = Packs.with("picture-book")!, plain = try Packs.copy(drawn, named: "No Outline")
        defer { try? FileManager.default.removeItem(at: plain.folder.url); Packs.lookAgain() }
        let file = plain.folder.url.appendingPathComponent("people.txt"), words = try String(contentsOf: file, encoding: .utf8)
        try Data(words.split(separator: "\n", omittingEmptySubsequences: false).map { $0.hasPrefix("ink outline:") ? "ink outline: 0%" : $0.hasPrefix("cut edge:") ? "cut edge: 0%" : String($0) }.joined(separator: "\n").utf8).write(to: file)
        var view = lookViews[0]; view.pitch = -0.08
        let stage = Stage(device, view)
        defer { stage.close() }
        stage.renderer.setRenderDistance(8)
        stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
        guard stage.settle(5) else { print("FAIL: never finished loading"); return false }
        stage.renderer.stoppedAt = 50
        for away in [Float(2.2), 4.2, 8] {
            var people: [bf_entity_draw] = []
            for i in 0..<5 {
                let side = (Float(i) - 2) * (0.35 + away * 0.13), p = view.pose
                var e = bf_entity_draw(); e.kind = 20; e.scale = 1; e.sat = 1; e.yaw = p.w + .pi + (Float(i) - 2) * 0.5; e._pad = UInt32(i + 1)
                e.color = bf_vec3(x: 0.48 + Float(i) * 0.06, y: 0.66, z: 0.42)
                var at = SIMD3(p.x + sin(p.w) * away - cos(p.w) * side, p.y - 1.4, p.z + cos(p.w) * away + sin(p.w) * side)
                if at.x < 0 { at.x += 32768 }; if at.z < 0 { at.z += 32768 }
                e.position = bf_vec3(x: at.x, y: at.y, z: at.z); people.append(e)
            }
            stage.renderer.entityRenderer!.cast.parts = Dictionary(uniqueKeysWithValues: (0..<5).map { (UInt32($0 + 1), Cast.Part(role: UInt32([3, 4, 0, 5, 7][$0]), moment: 50)) })
            func shot(_ look: Look?, _ there: Bool) -> Light {
                stage.renderer.look = look
                stage.actors = { f in
                    f.prop_instance_count = 0; f.entity_count = 0
                    if there { people.withUnsafeMutableBufferPointer { f.entities = UnsafePointer($0.baseAddress!); f.entity_count = 5 } }
                }
                for _ in 0..<3 { stage.frame() }
                return Light(stage.frame(picture: true)!.picture)
            }
            let nobody = shot(plain.look, false), bare = shot(plain.look, true), lined = shot(drawn.look, true)
            let w = bare.w, body = bare.pixels.indices.map { abs(bare.pixels[$0] - nobody.pixels[$0]) > 0.02 }
            var inside = 0, over = 0, around = 0
            for y in 3..<bare.h - 3 { for x in 3..<w - 3 {
                let i = y * w + x, other = abs(lined.pixels[i] - bare.pixels[i]) > 0.06
                if !body[i] { if other { around += 1 }; continue }
                guard (-3...3).allSatisfy({ d in body[i + d] && body[i + d * w] }) else { continue }
                inside += 1; if other { over += 1 }
            } }
            let share = Double(over) / Double(max(inside, 1)) * 100
            print(String(format: "SHAPE outline, %.1f blocks away: %.2f%% of the people is drawn over, %d points around them", away, share, around))
            check(inside > 1000 && around > 200, "nobody was drawn, or nothing around them")
            check(share < 0.35, String(format: "%.1f blocks away the outline draws on people and not around them", away))
        }
    } catch { check(false, "the outline: \(error)") }
    print(ok ? "SHAPETEST OK" : "SHAPETEST FAIL")
    return ok
}
