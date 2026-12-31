// ============================================================================
// Blockfall - LookStudy (#362)
// Headless pictures of the same places in every look, made by the game's own renderer in a
// window that is never shown. The world stands still while the looks take turns, so nothing
// but the look can differ between the pictures.
//
//   Blockfall --looks <folder>          every view: one picture per look, one sheet per view
//   BF_LOOK_VIEW=village,forest,grey    only these views
//   BF_LOOK_LIST=fresh-morning,classic  only these looks
//   BF_LOOK_BENCH=<rounds>              also time each look against Classic, once the load is below 20
//   BF_LOOK_SCREEN=mac|ipad             the size and view distance of an M1 MacBook Air or an 11 inch M1 iPad Pro
//   BF_LOOK_MOVE=1                      also turn, walk, wait and let a day pass, and compare
//                                       each frame with the ones beside it
// Only the hand is left out, and there is no HUD.
// ============================================================================
import AppKit
import CBlockcore
import MetalKit
import simd

private struct LookView {
    var name: String
    var title: String
    var seed: UInt64
    var pose: SIMD4<Float>   // x, y, z, yaw
    var pitch: Float
    var time: Float          // engine phase: 0.25 is noon, about 0.53 is sunset
    var awake = true         // in full colour, as after waking the village
    var weather: Float = 0.45   // cloud cover, plus 1 for rain or 2 for snow
    var inCave = false          // the pose is only a start, stand near the closest lamp underground
}

private let lookViews: [LookView] = [
    LookView(name: "village", title: "A village by day", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498], pitch: -0.08, time: 0.36),
    LookView(name: "forest", title: "A forest at sunset", seed: 24,
             pose: [934.5, 10.0, -383.5, 2.450], pitch: -0.06, time: 0.525),
    LookView(name: "grey", title: "The grey village", seed: 10,
             pose: [92.9, 12.5, -111.9, 5.498], pitch: -0.08, time: 0.36, awake: false),
    LookView(name: "horizon", title: "Extra: far away, from high up", seed: 24,
             pose: [980, 38, -330, 2.0], pitch: -0.10, time: 0.36),
    LookView(name: "night", title: "Extra: the village at night", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498], pitch: 0.02, time: 0.68),
    LookView(name: "rain", title: "Extra: rain", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498], pitch: -0.02, time: 0.36, weather: 1.9),
    LookView(name: "snow", title: "Extra: snow", seed: 16,
             pose: [-1096.8, 13.5, 1115.8, 5.498], pitch: -0.02, time: 0.36, weather: 2.9),
    LookView(name: "underwater", title: "Extra: under water", seed: 24,
             pose: [1031, 6.4, -301, 0.8], pitch: 0.02, time: 0.36),
    LookView(name: "cave", title: "Extra: a cave with a lamp", seed: 24,
             pose: [1031, -14, -301, 0.8], pitch: 0, time: 0.36, inCave: true),
    LookView(name: "leaves", title: "Extra: leaves up close", seed: 24,
             pose: [934.5, 13.0, -383.5, 2.450], pitch: 0.35, time: 0.36),
    LookView(name: "grey-night", title: "Extra: the grey village at night", seed: 10,
             pose: [92.9, 12.5, -111.9, 5.498], pitch: -0.05, time: 0.75, awake: false),
    LookView(name: "very-high", title: "Extra: from 160 blocks up", seed: 24,
             pose: [980, 160, -330, 2.0], pitch: -0.45, time: 0.36),
    LookView(name: "moon", title: "Extra: the moon", seed: 24,
             pose: [980, 38, -330, 0], pitch: 0.68, time: 0.75, weather: 0.1),
]

/// One world and the real renderer, playing to nobody.
private final class Stage {
    let game: GameView
    let renderer: Renderer
    var view: LookView
    var actors: ((inout bf_render_frame) -> Void)?      // puts other people on the stage
    private let device: MTLDevice
    private let save: String
    private var last: (MTLCommandBuffer, MTLTexture)?
    /// The scene itself is never wider than 1280, on any screen.
    static let screen = ProcessInfo.processInfo.environment["BF_LOOK_SCREEN"]
    static let size = screen == "mac" ? CGSize(width: 2880, height: 1800)
        : screen == "ipad" ? CGSize(width: 2388, height: 1668) : CGSize(width: 2560, height: 1600)

    init(_ device: MTLDevice, _ view: LookView) {
        self.device = device
        self.view = view
        let saves = ProcessInfo.processInfo.environment["BF_LOOK_SAVES"] ?? NSTemporaryDirectory()
        save = (saves as NSString).appendingPathComponent("bf_looks_\(UUID().uuidString)")
        GameView.movesCursor = false
        game = GameView(frame: NSRect(x: 0, y: 0, width: 1280, height: 800), device: device)
        game.colorPixelFormat = .bgra8Unorm
        game.isPaused = true
        game.enableSetNeedsDisplay = false
        renderer = Renderer(view: game, device: device, saveDir: save, audio: nil, fresh: true, seed: view.seed)
        game.autoResizeDrawable = false
        game.drawableSize = Stage.size
        if Stage.screen == "ipad" { renderer.setRenderDistance(16) }     // what the iPad starts with
        bf_set_difficulty(renderer.engine, 0)
        renderer.showsHand = false
        renderer.changesCalmly = false      // one picture after the other, not a film
        renderer.adjustFrame = { [unowned self] in adjust(&$0) }
        renderer.frameDrawn = { [unowned self] cmd, texture in keep(cmd, texture) }
    }

    func close() {
        renderer.shutdown()
        try? FileManager.default.removeItem(atPath: save)
    }

    private func adjust(_ f: inout bf_render_frame) {
        let a = view.time * 2 * .pi
        f.camera.time_of_day = view.time
        f.camera.sun_dir = bf_vec3(x: cos(a) * 0.6, y: -sin(a) - 0.25, z: 0.90)
        let kind = view.weather.rounded(.down)
        f.camera.weather = kind + (view.weather - kind) * 0.98
        defer { actors?(&f) }
        guard view.awake else { return }
        f.camera.local_sat = 1
        let draws = UnsafeMutablePointer(mutating: f.draws)
        for i in 0..<Int(f.draw_count) {
            draws?[i].dim_saturation = 1; draws?[i].dim_sat_px = 1; draws?[i].dim_sat_pz = 1; draws?[i].dim_sat_pxz = 1
        }
        let props = UnsafeMutablePointer(mutating: f.prop_instances)
        for i in 0..<Int(f.prop_instance_count) { props?[i].sat = 1 }
        let people = UnsafeMutablePointer(mutating: f.entities)
        for i in 0..<Int(f.entity_count) { people?[i].sat = 1 }
    }

    private func keep(_ cmd: MTLCommandBuffer, _ shown: MTLTexture) {
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: shown.width,
                                                         height: shown.height, mipmapped: false)
        d.storageMode = .shared
        guard wantsPicture, let copy = device.makeTexture(descriptor: d), let blit = cmd.makeBlitCommandEncoder()
        else { last = (cmd, shown); return }
        blit.copy(from: shown, to: copy); blit.endEncoding()
        last = (cmd, copy)
    }
    private var wantsPicture = false

    /// One frame of the game with the camera where the view wants it.
    @discardableResult
    func frame(picture: Bool = false) -> (cmd: MTLCommandBuffer, picture: MTLTexture)? {
        autoreleasepool {
            // The world is a ring of 32768 blocks, and the shadow grid only knows places counted from 0.
            func wrapped(_ v: Float) -> Float { v < 0 ? v + 32768 : v }
            bf_debug_set_camera(renderer.engine, wrapped(view.pose.x), view.pose.y, wrapped(view.pose.z),
                                view.pose.w, view.pitch)
            if game.drawableSize != Stage.size { game.drawableSize = Stage.size }
            (game.layer as? CAMetalLayer)?.drawableSize = Stage.size
            wantsPicture = picture
            last = nil
            renderer.draw(in: game)
            if picture { last?.0.waitUntilCompleted() }
            RunLoop.main.run(until: Date())
            return last.map { ($0.0, $0.1) }
        }
    }

    /// Find open air below the ground with lamp light in it, a few blocks from the lamp, and face the lamp.
    func standInCave(_ dx: Int32, _ dz: Int32) -> Bool {
        let xz = Int(BF_LIGHT_BOX_XZ), h = Int(BF_LIGHT_BOX_Y)
        var bytes = [UInt8](repeating: 0, count: Int(BF_LIGHT_BOX_BYTES))
        let from = bf_ivec3(x: Int32(view.pose.x) - 32 + dx, y: Int32(view.pose.y) - 16,
                            z: Int32(view.pose.z) - 32 + dz)
        guard bf_light_box(renderer.engine, from, &bytes, UInt32(bytes.count)) == BF_OK else { return false }
        func at(_ p: SIMD3<Int>) -> (sky: UInt8, lamp: UInt8) {
            let i = ((p.z * h + p.y) * xz + p.x) * 2
            return (bytes[i], bytes[i + 1])
        }
        var best = (light: 0, spot: SIMD3<Int>(), yaw: Float(0))
        for z in 6..<(xz - 6) { for y in 2..<(h - 2) { for x in 6..<(xz - 6) {
            let p = SIMD3(x, y, z), here = at(p)
            guard here.sky == 0, (120...170).contains(here.lamp),
                  at(p &+ SIMD3(0, 1, 0)).lamp > 100, at(p &- SIMD3(0, 1, 0)).lamp > 100 else { continue }
            for turn in 0..<8 {
                let yaw = Float(turn) * .pi / 4
                let light = (1...5).map { d -> Int in
                    Int(at(p &+ SIMD3(Int((sin(yaw) * Float(d)).rounded()), 0, Int((cos(yaw) * Float(d)).rounded()))).lamp)
                }
                guard light.allSatisfy({ $0 >= Int(here.lamp) - 20 }) else { continue }
                if light.reduce(0, +) > best.light { best = (light.reduce(0, +), p, yaw) }
            }
        } } }
        guard best.light > 0 else { return false }
        view.pose = SIMD4(Float(Int(from.x) + best.spot.x) + 0.5, Float(Int(from.y) + best.spot.y) + 0.6,
                          Float(Int(from.z) + best.spot.z) + 0.5, best.yaw)
        return true
    }

    func picture() -> CGImage? { frame(picture: true).flatMap { cgImageFromTexture($0.picture) } }

    /// Let the land, its light and its people arrive, then stop the world.
    func settle(_ least: Double) -> Bool {
        game.setPaused(false)
        let start = CACurrentMediaTime()
        var active: Int32 = 0, target: Int32 = 0, backlog: UInt32 = .max
        repeat {
            frame()
            _ = bf_debug_stream_status(renderer.engine, &active, &target, &backlog)
        } while CACurrentMediaTime() - start < least
            || ((active != target || backlog > 16) && CACurrentMediaTime() - start < 300)
        game.setPaused(true)
        frame()
        return active == target && backlog <= 16
    }
}

func loadAverage() -> Double {
    var l = [Double](repeating: 0, count: 1)
    return getloadavg(&l, 1) == 1 ? l[0] : -1
}

func runLookStudy(folder: String) -> Bool {
    let env = ProcessInfo.processInfo.environment
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    let ids = env["BF_LOOK_LIST"]?.split(separator: ",").map(String.init)
    let looks = Look.choices.filter { ids?.contains($0.id) ?? true }
    let wanted = env["BF_LOOK_VIEW"]?.split(separator: ",").map(String.init)
    var views = lookViews.filter { wanted?.contains($0.name) ?? true }
    // To look for a place: BF_LOOK_POSES="name:x,y,z,yaw,pitch;..." borrows the rest from the first view.
    if let spec = env["BF_LOOK_POSES"], let base = views.first {
        views = spec.split(separator: ";").compactMap { item in
            let p = item.split(separator: ":"), v = (p.last ?? "").split(separator: ",").compactMap { Float($0) }
            guard p.count == 2, v.count == 5 else { return nil }
            var view = base
            view.name = String(p[0]); view.pose = [v[0], v[1], v[2], v[3]]; view.pitch = v[4]
            view.seed = env["BF_LOOK_SEED"].flatMap { UInt64($0) } ?? base.seed
            return view
        }
    }
    guard !views.isEmpty, !looks.isEmpty else { print("FAIL: no such view or look"); return false }
    try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)

    var ok = true
    for (_, group) in Dictionary(grouping: views, by: \.seed).sorted(by: { $0.key < $1.key }) {
        let stage = Stage(device, group[0])
        defer { stage.close() }
        for view in group {
            stage.view = view
            guard stage.settle(Double(env["BF_LOOK_SETTLE"] ?? "") ?? 40) else {
                print("FAIL: \(view.name) never finished loading"); return false
            }
            if view.inCave {
                var found = false
                for i in 0..<25 where !found {      // the start itself first, then around it
                    let k = (i + 12) % 25
                    found = stage.standInCave(Int32(k % 5 - 2) * 48, Int32(k / 5 - 2) * 48)
                }
                guard found, stage.settle(8) else { print("FAIL: no cave with a lamp"); return false }
            }
            var images: [(name: String, image: CGImage)] = []
            for look in looks {
                stage.renderer.look = look.look       // the very switch the settings use
                guard let image = stage.picture() else { print("FAIL: no picture"); return false }
                let path = "\(folder)/\(view.name)-\(look.id).png"
                guard writeCGImagePNG(image, to: path) else { print("FAIL: \(path)"); return false }
                images.append((look.name, image))
            }
            if looks.count > 1 {
                guard let sheet = lookSheet(view.title, images),
                      writeCGImagePNG(sheet, to: "\(folder)/sheet-\(view.name).png") else { print("FAIL: sheet"); return false }
            }
            print("\(view.name): \(looks.count) looks")
            if let rounds = env["BF_LOOK_BENCH"].flatMap({ Int($0) }) {
                let who = (looks.filter { $0.look == nil } + looks.filter { $0.look != nil })
                    .map { look in (name: look.name, use: { stage.renderer.look = look.look }) }
                ok = time(stage, who, rounds) && ok
            }
            if env["BF_LOOK_MOVE"] == "1" { move(stage, looks, folder) }
        }
    }
    return ok
}

/// How long the graphics chip works on a frame. In every round each contestant draws the same
/// frame once, one after the other and in a new order, and is compared with the first contestant
/// of that same round. Whatever else the Mac is doing then hits all of them alike.
private func time(_ stage: Stage, _ who: [(name: String, use: () -> Void)], _ rounds: Int) -> Bool {
    let asked = CACurrentMediaTime()
    while loadAverage() >= 20 && CACurrentMediaTime() - asked < 1200 { sleep(5) }
    let before = loadAverage()
    guard before < 20 else { print("FAIL: too busy to time, load \(before)"); return false }
    var ms = [[Double]](repeating: [], count: who.count), work = ms      // graphics chip, main thread
    for round in -8..<rounds {
        for i in who.indices.shuffled() {
            who[i].use()
            let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            guard let cmd = stage.frame()?.cmd else { print("FAIL: no frame"); return false }
            let end = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            cmd.waitUntilCompleted()
            if round >= 0 {
                ms[i].append((cmd.gpuEndTime - cmd.gpuStartTime) * 1000)
                work[i].append(Double(end - start) / 1e6)
            }
        }
    }
    func at(_ v: [Double], _ p: Double) -> Double { let s = v.sorted(); return s[min(s.count - 1, Int(Double(s.count) * p))] }
    print(String(format: "LOOKTIME %@: %d rounds, load %.1f to %.1f, %@ takes %.2f ms, processor %.2f ms", stage.view.name, rounds,
                 before, loadAverage(), who[0].name, at(ms[0], 0.5), at(work[0], 0.5)))
    for i in who.indices.dropFirst() {
        let more = zip(ms[i], ms[0]).map { $0 - $1 }, share = zip(ms[i], ms[0]).map { ($0 / $1 - 1) * 100 }
        print(String(format: "LOOKTIME   %@ %+5.2f ms, %+4.0f%%, half of the rounds between %+4.0f%% and %+4.0f%%, processor %+.2f ms",
                     who[i].name.padding(toLength: 26, withPad: " ", startingAt: 0), at(more, 0.5), at(share, 0.5), at(share, 0.25), at(share, 0.75), at(zip(work[i], work[0]).map { $0 - $1 }, 0.5)))
    }
    return true
}

/// Brightness of a picture in small tiles and in single pixels, for comparing frames.
private struct Light {
    let w: Int, h: Int
    var pixels: [Float]
    init(_ t: MTLTexture) {
        w = t.width / 2; h = t.height / 2          // the scene has half the pixels each way
        var raw = [UInt8](repeating: 0, count: t.width * t.height * 4)
        t.getBytes(&raw, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
        pixels = [Float](repeating: 0, count: w * h)
        for y in 0..<h { for x in 0..<w {
            let i = (y * 2 * t.width + x * 2) * 4
            pixels[y * w + x] = (0.114 * Float(raw[i]) + 0.587 * Float(raw[i + 1]) + 0.299 * Float(raw[i + 2])) / 255
        } }
    }
    /// The mean of every 16 by 16 tile.
    var tiles: [Float] {
        var out = [Float](repeating: 0, count: (w / 16) * (h / 16))
        for y in 0..<(h / 16 * 16) { for x in 0..<(w / 16 * 16) { out[y / 16 * (w / 16) + x / 16] += pixels[y * w + x] / 256 } }
        return out
    }
}

/// Flicker is what goes there and back again: a pixel that differs from the mean of the frame
/// before and the frame after. A pop is a whole tile that changes between two frames.
private func move(_ stage: Stage, _ looks: [(id: String, name: String, look: Look?)], _ folder: String) {
    let home = stage.view
    func run(_ name: String, _ steps: Int, running: Bool = false, _ step: (inout LookView, Int) -> Void) {
        for look in looks {
            stage.view = home
            stage.renderer.look = look.look
            var flicker = 0.0, worst: Float = 0
            func compare(_ a: [Float], _ b: [Float], _ c: [Float]) {
                var sum = 0.0, big = 0
                for p in b.indices {
                    let d = abs(b[p] - (a[p] + c[p]) / 2)
                    sum += Double(d); if d > 0.08 { big += 1 }
                }
                flicker += sum / Double(b.count) / Double(steps - 2)
                worst = max(worst, Float(big) / Float(b.count) * 100)
            }
            stage.game.setPaused(!running)
            for _ in 0..<4 { stage.frame() }
            var lights: [Light] = [], pictures: [CGImage] = [], before: MTLTexture?, popPair: [CGImage] = []
            var pop: Float = 0, popAt = 0
            for i in 0..<steps {
                step(&stage.view, i)
                guard let t = stage.frame(picture: true)?.picture else { return }
                lights.append(Light(t))
                if i > 0, let old = before {
                    let jumps = zip(lights[i - 1].tiles, lights[i].tiles).map { abs($0 - $1) }
                    let worst = jumps.indices.max { jumps[$0] < jumps[$1] } ?? 0, across = lights[i].w / 16
                    if jumps[worst] > pop {
                        (pop, popAt) = (jumps[worst], i)
                        let spot = CGRect(x: worst % across * 32 - 144, y: worst / across * 32 - 144, width: 320, height: 320)
                        popPair = [old, t].compactMap { cgImageFromTexture($0)?.cropping(to: spot) }
                    }
                }
                before = t
                if i >= 3 { lights[i - 3].pixels = [] }
                if i >= 2 { compare(lights[i - 2].pixels, lights[i - 1].pixels, lights[i].pixels) }
                if name == "day" ? i % (steps / 24) == 0 : (i >= steps / 2 && i < steps / 2 + 3), let c = cgImageFromTexture(t) {
                    pictures.append(c)
                }
            }
            print(String(format: "LOOKMOVE %@ %@ %@: flicker %.3f%%, strong in %.2f%% of pixels, biggest tile jump %.1f%% at step %d",
                         home.name, name, look.id, flicker * 100, worst, pop * 100, popAt))
            for (i, c) in popPair.enumerated() { _ = writeCGImagePNG(c, to: "\(folder)/pop-\(home.name)-\(name)-\(look.id)-\(i).png") }
            for (i, c) in pictures.enumerated() { _ = writeCGImagePNG(c, to: "\(folder)/\(home.name)-\(name)-\(look.id)-\(i).png") }
        }
        stage.view = home
        stage.game.setPaused(true)
    }
    run("turn", 30) { v, _ in v.pose.w += 0.0026 }
    run("walk", 30) { v, _ in v.pose.x += sin(v.pose.w) * 0.07; v.pose.z += cos(v.pose.w) * 0.07 }
    run("wait", 30, running: true) { _, _ in }
    run("day", 240) { v, i in v.time = (0.40 + Float(i) / 240 * 0.70).truncatingRemainder(dividingBy: 1) }
}

/// People must never be drawn inside out, whatever was drawn before them (#362). Leaves close by
/// show their other side, so a villager in front of them has to look the same as with the leaves
/// taken away. Character Shadows are off: with them on, their blobs come in between and hide the fault.
/// The clock stands still, so the same scene gives the same picture however slow the Mac is.
func runInsideOutTest() -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var view = lookViews.first { $0.name == "forest" }!
    view.time = 0.36
    let stage = Stage(device, view)
    defer { stage.close() }
    // The few trees around him are enough, and nothing needs drawing until they are there. In a
    // debug build the whole forest takes minutes.
    stage.renderer.setRenderDistance(8)
    stage.view.awake = false
    stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
    guard stage.settle(5) else { print("FAIL: the forest never finished loading"); return false }
    stage.view.awake = true
    stage.renderer.gfxCharShadows = false
    stage.renderer.stoppedAt = 100

    let p = view.pose
    var someone = bf_entity_draw()
    someone.kind = 20; someone.scale = 1; someone.sat = 1; someone.yaw = p.w + .pi
    someone.color = bf_vec3(x: 0.55, y: 0.78, z: 0.76)
    someone.position = bf_vec3(x: p.x + sin(p.w) * 2.4, y: p.y - 1.1, z: p.z + cos(p.w) * 2.4 + 32768)
    var present = false, leaves = false, closeLeaves = 0
    withUnsafeMutablePointer(to: &someone) { one in
        stage.actors = { f in
            f.entities = UnsafePointer(one); f.entity_count = present ? 1 : 0
            // In the first place of the list he would walk or work like the creature that had it.
            var doing = bf_entity_role_action_view()
            if bf_entity_role_actions(stage.renderer.engine, &doing) == BF_OK, doing.count > 0 {
                UnsafeMutablePointer(mutating: doing.entries)?[0] = bf_entity_role_action()
            }
            guard leaves else { f.prop_instance_count = 0; return }
            closeLeaves = (0..<Int(f.prop_instance_count)).filter { i in
                guard let leaf = f.prop_instances?[i], leaf.type == 5 || leaf.type == 27 else { return false }
                let x = remainder(leaf.position.x - p.x, 32768), z = remainder(leaf.position.z - p.z, 32768)
                let ahead = x * sin(p.w) + z * cos(p.w)
                return ahead > 4 && ahead < 20 && abs(x * cos(p.w) - z * sin(p.w)) < ahead * 0.4
            }.count
        }
    }
    func shot(_ someoneThere: Bool, _ withLeaves: Bool, _ name: String) -> [UInt8]? {
        present = someoneThere; leaves = withLeaves
        guard let t = stage.frame(picture: true)?.picture else { return nil }
        if let folder = ProcessInfo.processInfo.environment["BF_INSIDEOUT_SHOTS"], let c = cgImageFromTexture(t) {
            _ = writeCGImagePNG(c, to: "\(folder)/\(name).png")
        }
        var raw = [UInt8](repeating: 0, count: t.width * t.height * 4)
        t.getBytes(&raw, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
        return raw
    }
    func same(_ a: [UInt8], _ b: [UInt8]) -> Bool { a.count == b.count && memcmp(a, b, a.count) == 0 }
    var ok = true
    for look in Look.choices where look.look != nil {
        stage.renderer.look = look.look
        // The last bits of land may still arrive. Go on when nothing changes any more.
        var before = shot(true, true, "\(look.id)-leaves"), quiet = 0, tries = 0
        while quiet < 3, tries < 200 {
            guard let now = shot(true, true, "\(look.id)-leaves"), let old = before else { print("FAIL: no picture"); return false }
            quiet = same(now, old) ? quiet + 1 : 0; tries += 1; before = now
        }
        guard quiet == 3 else { print("FAIL \(look.name): the same scene never gave the same picture twice"); return false }
        guard let empty = shot(false, false, "\(look.id)-empty"), let right = shot(true, false, "\(look.id)-right"),
              let now = shot(true, true, "\(look.id)-leaves"), let again = shot(true, false, "\(look.id)-again") else { print("FAIL: no picture"); return false }
        // One pixel in 16 is enough: where he is, and where he looks different.
        let (body, changed) = empty.withUnsafeBufferPointer { e in right.withUnsafeBufferPointer { r in now.withUnsafeBufferPointer { n in
            var body = 0, changed = 0
            let row = Int(Stage.size.width) * 4
            for y in stride(from: 0, to: r.count, by: row * 4) { for i in stride(from: y, to: y + row, by: 16) {
                func far(_ a: UInt8, _ b: UInt8) -> Bool { a > b ? a - b > 12 : b - a > 12 }
                guard far(e[i], r[i]) || far(e[i + 1], r[i + 1]) || far(e[i + 2], r[i + 2]) else { continue }
                body += 1
                if far(n[i], r[i]) || far(n[i + 1], r[i + 1]) || far(n[i + 2], r[i + 2]) { changed += 1 }
            } }
            return (body, changed)
        } } }
        let wrong = Float(changed) / Float(max(body, 1))
        let still = same(right, again) && before.map { same($0, now) } == true
        let fine = body > 5_000 && closeLeaves > 0 && still && wrong < 0.03
        print(String(format: "%@ %@: %.2f%% of a villager changes when leaves are drawn first (%d pixels, %d leaves close by, the same scene twice is %@)",
                     fine ? "ok  " : "FAIL", look.name, wrong * 100, body, closeLeaves, still ? "the same picture" : "NOT the same picture"))
        ok = ok && fine
    }
    return ok
}

extension Stage {
    /// The bytes of a picture, and whether two of them are the same.
    func bytes() -> [UInt8]? {
        guard let t = frame(picture: true)?.picture else { return nil }
        var raw = [UInt8](repeating: 0, count: t.width * t.height * 4)
        t.getBytes(&raw, bytesPerRow: t.width * 4, from: MTLRegionMake2D(0, 0, t.width, t.height), mipmapLevel: 0)
        return raw
    }
    /// The mean colour of a part of the picture, in shares of its height.
    static func mean(_ p: [UInt8], from: Float, to: Float) -> SIMD3<Float> {
        let row = Int(size.width) * 4, rows = p.count / row
        var sum = SIMD3<Float>.zero, n: Float = 0
        for y in stride(from: Int(Float(rows) * from), to: Int(Float(rows) * to), by: 8) { for i in stride(from: y * row, to: (y + 1) * row, by: 32) {
            sum += SIMD3(Float(p[i + 2]), Float(p[i + 1]), Float(p[i])) / 255; n += 1
        } }
        return sum / max(n, 1)
    }
}
private func same(_ a: [UInt8], _ b: [UInt8]) -> Bool { a.count == b.count && memcmp(a, b, a.count) == 0 }

/// Shared corners, and leaving out plants behind your back, must not change one pixel (#362). Each
/// plant is put close to the edge of the picture, where leaving it out too early would show.
func runPlantTest() -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var seed: UInt64 = 362
    func random(_ a: Float, _ b: Float) -> Float {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return a + (b - a) * Float(seed >> 40) / Float(1 << 24)
    }
    var ok = true, all = Set<UInt32>()
    for (name, world, pose) in [("forest", UInt64(24), SIMD4<Float>(934.5, 13, -383.5, 2.45)), ("dry land", 99, SIMD4<Float>(-2000, 24, 700, 0))] {
        let stage = Stage(device, LookView(name: name, title: name, seed: world, pose: pose, pitch: -0.2, time: 0.36, awake: false))
        defer { stage.close() }
        stage.renderer.setRenderDistance(8)
        stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
        guard stage.settle(5) else { print("FAIL: the \(name) never finished loading"); return false }
        var plants: [(kind: UInt32, at: SIMD3<Float>)] = []
        stage.actors = { f in
            f.entity_count = 0
            guard plants.isEmpty, let p = f.prop_instances else { return }
            plants = (0..<Int(f.prop_instance_count)).map { (p[$0].type, SIMD3(p[$0].position.x, p[$0].position.y, p[$0].position.z)) }
        }
        stage.renderer.stoppedAt = 100
        for _ in 0..<3 { stage.frame() }
        let kinds = Set(plants.map(\.kind)).sorted(); all.formUnion(kinds)
        var compared = 0, different = 0
        for i in 0..<max(24, kinds.count * 2) where !kinds.isEmpty {
            let kind = kinds[i % kinds.count], some = plants.filter { $0.kind == kind }, p = some[Int(random(0, Float(some.count) - 0.01))].at
            // From 2 to 9 blocks away, with the plant itself just outside the picture, to the side or below.
            let way = random(0, 6.28), far = random(2, 9), side: Float = i % 2 == 0 ? 1 : -1
            stage.view.pose = [p.x - sin(way) * far, p.y + random(-1, 3), p.z - cos(way) * far, way + side * (i % 3 == 2 ? random(0, 0.4) : random(0.78, 1.15))]
            stage.view.pitch = i % 3 == 2 ? random(0.5, 1.0) : random(-0.4, 0.4)
            stage.renderer.look = i % 4 == 3 ? Look.all[i / 4 % Look.all.count] : nil
            for _ in 0..<4 {
                stage.renderer.plantsAsBefore = false; stage.frame()
                guard let a = stage.bytes() else { print("FAIL: no picture"); return false }
                stage.renderer.plantsAsBefore = true
                guard let b = stage.bytes() else { return false }
                stage.renderer.plantsAsBefore = false
                guard let c = stage.bytes() else { return false }
                guard same(a, c) else { continue }          // land still arrives, once more
                compared += 1
                if !same(a, b) { different += 1; print("  plant kind \(kind), \(Look.id(of: stage.renderer.look)), at \(stage.view.pose), pitch \(stage.view.pitch)") }
                break
            }
        }
        let fine = different == 0 && compared >= 20
        print("\(fine ? "ok  " : "FAIL") \(name): \(compared) pictures of \(plants.count) plants, \(different) differ from the same plants drawn the old way")
        ok = ok && fine
    }
    print("     kinds of plants seen: \(all.sorted().map(String.init).joined(separator: ", "))")
    return ok
}

/// From the choice to the picture (#362): the land, the sky, the light of lamps, and what is loaded for it.
func runLookWireTest() -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    var ok = true
    func check(_ fine: Bool, _ what: String) { print("\(fine ? "ok  " : "FAIL") \(what)"); ok = ok && fine }
    func far(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> Float { simd_reduce_max(simd_abs(a - b)) }

    for (choice, want) in [("fresh-morning", "fresh-morning"), ("honey-light", "honey-light"), ("picture-book", "picture-book"), ("classic", "classic"), ("gone-tomorrow", "fresh-morning"), ("", "fresh-morning")] {
        setenv("BF_LOOK", choice, 1)
        check(Look.id(of: Look.saved()) == want, "\"\(choice)\" gives \(Look.id(of: Look.saved()))")
    }
    // The land from above, and the sky, without anything else.
    setenv("BF_LOOK", "classic", 1)
    var view = lookViews.first { $0.name == "village" }!
    view.pose.y += 6
    let stage = Stage(device, view)
    check(stage.renderer.loaded == (true, false), "starting in Classic loads only Classic's shaders")
    stage.renderer.setRenderDistance(8)
    stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
    stage.view.awake = false
    guard stage.settle(5) else { print("FAIL: the village never finished loading"); return false }
    stage.view.awake = true
    stage.renderer.stoppedAt = 100
    var land: [(String, SIMD3<Float>)] = [], sky: [(String, SIMD3<Float>)] = []
    for choice in Look.choices {
        stage.renderer.look = choice.look
        stage.view.pitch = -1.2; stage.frame()
        guard let down = stage.bytes() else { print("FAIL: no picture"); return false }
        stage.view.pitch = 0.9; stage.frame()
        guard let up = stage.bytes() else { return false }
        let l = Stage.mean(down, from: 0.1, to: 0.9), k = Stage.mean(up, from: 0, to: 0.6)
        check(far(l, k) > 0.08, String(format: "%@: the sky does not cover the land, they are %.2f apart", choice.name, far(l, k)))
        for (n, other) in land { check(far(l, other) > 0.02, String(format: "%@ and %@ have different land, %.3f apart", choice.name, n, far(l, other))) }
        for (n, other) in sky { check(far(k, other) > 0.02, String(format: "%@ and %@ have a different sky, %.3f apart", choice.name, n, far(k, other))) }
        land.append((choice.name, l)); sky.append((choice.name, k))
    }
    // The Grey by night has no stripes (they belong in the shade of a day): how much the ground changes from one point to the next.
    stage.view.awake = false; stage.view.pitch = -0.6
    func stripes(_ time: Float) -> Float {
        stage.view.time = time; stage.frame()
        guard let p = stage.bytes() else { return 1 }
        let row = Int(Stage.size.width) * 4, rows = p.count / row
        var sum: Float = 0, n: Float = 0
        for y in stride(from: rows * 6 / 10, to: rows * 9 / 10, by: 12) { for i in stride(from: y * row + row / 4, to: y * row + row * 3 / 4, by: 48) { sum += abs(Float(p[i + 1]) - Float(p[i + 1 + 32])); n += 1 } }
        return sum / max(n, 1)
    }
    stage.actors = { f in
        f.prop_instance_count = 0; f.entity_count = 0; f.camera.local_sat = 0
        let draws = UnsafeMutablePointer(mutating: f.draws)
        for i in 0..<Int(f.draw_count) { draws?[i].dim_saturation = 0; draws?[i].dim_sat_px = 0; draws?[i].dim_sat_pz = 0; draws?[i].dim_sat_pxz = 0 }
    }
    for look in Look.all { stage.renderer.look = look; let s = stripes(0.75); check(s < 1.2, String(format: "%@: no stripes in the Grey at night, %.2f from one point to the next", look.name, s)) }
    // While playing nothing waits: the choice shows as soon as the shaders are there.
    stage.close()
    setenv("BF_LOOK", "fresh-morning", 1)
    let play = Stage(device, view)
    check(play.renderer.loaded == (false, true), "starting in Fresh Morning loads only the looks' shaders")
    play.renderer.changesCalmly = true
    for _ in 0..<3 { play.frame() }
    play.renderer.look = nil
    let asked = CACurrentMediaTime(), waited = play.renderer.waits
    while !play.renderer.loaded.classic, CACurrentMediaTime() - asked < 120 { play.frame() }
    check(play.renderer.loaded.classic, "Classic comes after it is chosen")
    check(play.renderer.waits == waited, "choosing another look does not stop the game")
    play.close()

    // Someone beside a lamp under the ground is lit by it.
    unsetenv("BF_LOOK")
    let cave = Stage(device, LookView(name: "cave", title: "", seed: 24, pose: [1031, -14, -301, 0.8], pitch: 0, time: 0.72, inCave: true))
    defer { cave.close() }
    cave.renderer.setRenderDistance(8)
    cave.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
    guard cave.settle(8) else { print("FAIL: the cave never finished loading"); return false }
    var found = false
    for i in 0..<25 where !found { let k = (i + 12) % 25; found = cave.standInCave(Int32(k % 5 - 2) * 48, Int32(k / 5 - 2) * 48) }
    guard found, cave.settle(3) else { print("FAIL: no cave with a lamp"); return false }
    cave.renderer.stoppedAt = 200
    var someone = bf_entity_draw()
    let p = cave.view.pose
    someone.kind = 20; someone.scale = 1; someone.sat = 1; someone.yaw = p.w + .pi; someone.color = bf_vec3(x: 0.7, y: 0.7, z: 0.7)
    someone.position = bf_vec3(x: p.x + sin(p.w) * 2.2 + (p.x < 0 ? 32768 : 0), y: p.y - 1.1, z: p.z + cos(p.w) * 2.2 + (p.z < 0 ? 32768 : 0))
    withUnsafePointer(to: &someone) { one in
        for look in Look.all {
            cave.renderer.look = look
            cave.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
            cave.frame()
            guard let empty = cave.bytes() else { ok = false; return }
            cave.actors = { f in f.prop_instance_count = 0; f.entities = one; f.entity_count = 1 }
            cave.frame()
            guard let with = cave.bytes() else { ok = false; return }
            var sum = SIMD3<Float>.zero, n: Float = 0
            for i in stride(from: 0, to: with.count, by: 64) where abs(Int(with[i + 1]) - Int(empty[i + 1])) > 8 {
                sum += SIMD3(Float(with[i + 2]), Float(with[i + 1]), Float(with[i])) / 255; n += 1
            }
            let c = sum / max(n, 1)
            check(n > 500 && c.x > c.z * 1.25 && c.x > 0.25, String(format: "%@: lamp light reaches someone in a cave, red %.2f and blue %.2f", look.name, c.x, c.z))
        }
    }
    return ok
}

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

/// Nothing may flash (#362, docs/VISUAL_STYLE_GUIDE.md). The clock moves in steps, so a slow Mac
/// sees the same film. Everything that changes the whole picture goes back and forth in every
/// frame, far faster than any player can. To add something, write one more line with `film`: it
/// gets every frame of the engine before it is drawn, and can change whatever it likes.
func runFlashTest() -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    // First the meter itself: it has to see 15 flashes a second, and be fine with one.
    var fast = FlashMeter(), slow = FlashMeter()
    for i in 0..<90 {
        fast.add([Float](repeating: i % 4 < 2 ? 0.2 : 0.5, count: FlashMeter.across * FlashMeter.down), at: Double(i) / 30)
        slow.add([Float](repeating: i % 30 < 15 ? 0.2 : 0.5, count: FlashMeter.across * FlashMeter.down), at: Double(i) / 30)
    }
    guard fast.worst > 0.99, slow.worst == 0 else { print("FAIL: the meter does not see a flash"); return false }

    var view = lookViews.first { $0.name == "village" }!
    view.awake = false
    let stage = Stage(device, view)
    defer { stage.close() }
    stage.renderer.setRenderDistance(8)
    stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0 }
    guard stage.settle(5) else { print("FAIL: the village never finished loading"); return false }
    stage.renderer.changesCalmly = ProcessInfo.processInfo.environment["BF_FLASH_UNGUARDED"] == nil      // to see it fail
    var clock = 100.0, ok = true
    stage.renderer.stoppedAt = clock
    @discardableResult
    func film(_ name: String, seconds: Double, _ step: @escaping (Int, inout bf_render_frame) -> Void, _ each: (Int) -> Void = { _ in }) -> Int {
        var meter = FlashMeter()
        for i in 0..<Int(seconds * 30) {
            clock += 1.0 / 30; stage.renderer.stoppedAt = clock
            each(i)
            stage.actors = { f in f.prop_instance_count = 0; f.entity_count = 0; f.camera.local_sat = 1; f.camera.time_of_day = 0.36; step(i, &f) }
            guard let t = stage.frame(picture: true)?.picture else { print("FAIL: no picture"); ok = false; return 0 }
            meter.add(FlashMeter.light(t), at: clock)
        }
        let fine = meter.worst < 0.1
        print(String(format: "%@ %@: %.0f%% of the picture flashes more than 3 times in a second (at most %d jumps at one place)", fine ? "ok  " : "FAIL", name, meter.worst * 100, meter.most))
        ok = ok && fine
        return meter.most
    }
    func sun(_ f: inout bf_render_frame, _ time: Float) {
        let a = time * 2 * .pi
        f.camera.time_of_day = time; f.camera.sun_dir = bf_vec3(x: cos(a) * 0.6, y: -sin(a) - 0.25, z: 0.90)
    }
    let looks = Look.choices.map(\.look)
    film("the look changes in every frame", seconds: 4, { _, _ in }) { stage.renderer.look = looks[$0 % looks.count] }
    for look in Look.choices {
        stage.renderer.look = look.look
        film("\(look.name), in and out of the water in every frame", seconds: 2.5) { i, f in f.camera.underwater = i % 2 == 0 ? 1 : 0 }
        film("\(look.name), in and out of the Grey in every frame", seconds: 2.5) { i, f in f.camera.local_sat = i % 2 == 0 ? 1 : 0 }
        film("\(look.name), day and night by turns in every frame", seconds: 2.5) { i, f in sun(&f, i % 2 == 0 ? 0.25 : 0.75) }
        film("\(look.name), rain, snow and clear sky by turns in every frame", seconds: 2.5) { i, f in f.camera.weather = [0.2, 1.98, 2.98, 0.98][i % 4] }
    }
    // Time runs away: every frame is some other moment, as with a day that lasts a microsecond.
    stage.renderer.look = Look.all[0]
    film("time runs a billion times faster", seconds: 4) { i, f in sun(&f, (Float(i) * 0.6180339).truncatingRemainder(dividingBy: 1)) }
    film("a day takes a third of a second", seconds: 4) { i, f in sun(&f, (Float(i) * 0.1).truncatingRemainder(dividingBy: 1)) }
    film("everything at once, each in its own rhythm", seconds: 5, { i, f in
        f.camera.underwater = i % 5 < 2 ? 1 : 0; f.camera.local_sat = i % 7 < 3 ? 1 : 0; f.camera.weather = i % 11 < 5 ? 0.3 : 1.9
        sun(&f, (Float(i) * 0.37).truncatingRemainder(dividingBy: 1))
    }) { stage.renderer.look = looks[$0 / 3 % looks.count] }
    // Lightning comes every 45 seconds, and only in Classic. The sky fills this picture.
    stage.renderer.look = nil; stage.view.weather = 1.98; stage.view.pitch = 0.6
    stage.game.setPaused(false)
    clock += 45 - clock.truncatingRemainder(dividingBy: 45) + 42; stage.renderer.stoppedAt = clock
    stage.frame()
    let lit = film("lightning", seconds: 4.5) { _, _ in }
    if lit == 0 { print("FAIL: there was no lightning to look at"); ok = false }
    return ok
}

/// The looks side by side with their names.
private func lookSheet(_ title: String, _ images: [(name: String, image: CGImage)]) -> CGImage? {
    let w = 1280, h = 800, gap = 16, top = 84
    let W = images.count * w + (images.count + 1) * gap, H = top + h + gap
    guard let ctx = CGContext(data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: 0,
                              space: CGColorSpace(name: CGColorSpace.sRGB)!,
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    ctx.setFillColor(CGColor(red: 0.13, green: 0.14, blue: 0.17, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    ctx.interpolationQuality = .high
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
    for (i, item) in images.enumerated() {
        let x = gap + i * (w + gap)
        ctx.draw(item.image, in: CGRect(x: x, y: gap, width: w, height: h))
        ("\(item.name)" + (i == 0 ? "   (\(title.lowercased()))" : "") as NSString).draw(
            at: NSPoint(x: x + 4, y: gap + h + 18),
            withAttributes: [.font: NSFont.systemFont(ofSize: 40, weight: .bold), .foregroundColor: NSColor.white])
    }
    return ctx.makeImage()
}
