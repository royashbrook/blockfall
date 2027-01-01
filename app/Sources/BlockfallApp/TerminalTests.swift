// ============================================================================
// Blockfall - headless checks of the terminal (#368)
//
//   Blockfall --terminalflashtest [folder]   nothing flashes, whatever the numbers are: the game's
//                                            own renderer paints a world gone wild, and FlashMeter
//                                            (#362) looks at the frames. BF_FLASH_UNGUARDED=1 shows
//                                            what it would be like without the brake.
//   Blockfall --terminalwild <seconds> <picture.png> "<lines>"   what a game goes through that gets these
//                                            lines: frame times, and a picture at the end. Run it with
//                                            something that stops it when it takes too much.
//   --uitest works the terminal like a player, see UITests.swift.
// ============================================================================
import AppKit
import AVFoundation
import CBlockcore
import MetalKit
import simd

/// One world and the real renderer, playing to nobody.
private final class Room {
    let game: GameView, renderer: Renderer, save: String
    static let size = CGSize(width: 960, height: 600)
    private let device: MTLDevice
    private var last: (MTLCommandBuffer, MTLTexture)?

    init(_ device: MTLDevice) {
        self.device = device
        GameView.movesCursor = false
        save = (NSTemporaryDirectory() as NSString).appendingPathComponent("bf_flash_\(UUID().uuidString)")
        game = GameView(frame: NSRect(origin: .zero, size: Room.size), device: device)
        game.colorPixelFormat = .bgra8Unorm
        game.framebufferOnly = false       // so the test can look at what a player would see
        game.isPaused = true
        game.enableSetNeedsDisplay = false
        renderer = Renderer(view: game, device: device, saveDir: save, audio: nil, fresh: true, seed: 24)
        game.autoResizeDrawable = false
        game.drawableSize = Room.size
        renderer.setRenderDistance(8)
        renderer.pictureBrake?.changesCalmly = ProcessInfo.processInfo.environment["BF_FLASH_UNGUARDED"] == nil
        renderer.pictureBrake?.frameDrawn = { [unowned self] cmd, shown in
            let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: shown.width, height: shown.height, mipmapped: false)
            d.storageMode = .shared
            guard let copy = device.makeTexture(descriptor: d), let blit = cmd.makeBlitCommandEncoder() else { return }
            blit.copy(from: shown, to: copy); blit.endEncoding()
            last = (cmd, copy)
        }
    }

    func close() {
        renderer.shutdown()
        try? FileManager.default.removeItem(atPath: save)
    }

    /// What is on the screen after one more frame.
    func frame() -> MTLTexture? {
        autoreleasepool {
            if game.drawableSize != Room.size { game.drawableSize = Room.size }
            (game.layer as? CAMetalLayer)?.drawableSize = Room.size
            last = nil
            renderer.draw(in: game)
            last?.0.waitUntilCompleted()
            RunLoop.main.run(until: Date())
            return last?.1
        }
    }

    func settle() {
        var active: Int32 = 0, target: Int32 = 0, backlog: UInt32 = .max
        let start = CACurrentMediaTime()
        repeat {
            _ = frame()
            _ = bf_debug_stream_status(renderer.engine, &active, &target, &backlog)
        } while CACurrentMediaTime() - start < 2 || ((active != target || backlog > 16) && CACurrentMediaTime() - start < 60)
    }

    func type(_ line: String) { renderer.terminal?.type(line) }

    /// Hold W.
    func walk() {
        NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                         characters: "w", charactersIgnoringModifiers: "w", isARepeat: false, keyCode: 13).map(game.keyDown)
    }
}

func runTerminalFlashTest(folder: String?) -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    guard theBrakeItself(device), thePanelItself(device, folder) else { return false }
    if ProcessInfo.processInfo.environment["BF_FLASH_PANEL_ONLY"] != nil { return true }

    // Each one as long as it takes to see it at its worst, and the lines that make it so.
    let wild: [(String, [String], String?)] = [
        ("a day in a second", ["set time.speed 1440"], nil),
        ("three days in a second", ["set time.speed 4320"], nil),
        ("a day in every other frame", ["set time.speed 43200"], nil),
        ("a billion times faster", ["set time.speed 1 billion"], nil),
        ("a trillion times backwards", ["set time.speed -1000000000000"], nil),
        ("everything a thousand times faster", ["set game.speed 1000; set time.speed 100"], nil),
        ("day and night in every frame", [], "time noon|time midnight"),
        ("rain and sun in every frame", [], "weather rain|weather clear"),
        ("weather a million times faster", ["set weather.speed 1000000"], nil),
        ("color on and off in every frame", [], "color off 9|color on 9"),
        ("the Grey as bright as can be, on and off", ["color off 9"], "set grey.color 1|set grey.color 0"),
        ("into the ground and out again in every frame", ["set gravity 0"], "tp ~ 3 ~|tp ~ 40 ~"),
        ("to another place in every frame", ["set gravity 0"], "tp rand 0 32000 rand 5 40 rand 0 32000"),
        ("a list that starts itself", ["a = time noon; color on 5; after 0.1s b", "b = time midnight; color off 5; after 0.1s a", "a"], nil),
        ("around the world in every frame", ["fly on; set fly.speed 1000000000"], "MOVE"),
        ("the ground there and gone in every frame", [], "fill ~-30 ~-12 ~-30 ~30 ~-3 ~30 snow_layer|undo"),
        ("a view like a telescope and back", [], "set view.zoom 100|set view.zoom 0.5"),
        ("a hundred giants, hit again and again", ["set creature.size 12; spawn 100 snow_bunny; set hit.hand 0; set hit.reach 1000; set hit.push 0"], "HIT"),
        ("hurt in every frame", ["set hurt.pause 0; set monster.every 0; set hurt 0.001; set monster.reach 100; spawn 60 slime"], nil),
        ("a view that shakes", ["set view.bob 50; set walk.speed 1; set game.speed 20"], "MOVE"),
    ]
    var ok = true
    for (n, (name, first, loop)) in wild.enumerated() {
        let room = Room(device)
        room.type("tp up; set sun.waits 0; time noon")
        room.settle()
        first.forEach(room.type)
        let steps = loop.map { $0.split(separator: "|").map(String.init) } ?? []
        var meter = FlashMeter(), frames = 0, braked = 0
        let start = CACurrentMediaTime()
        // A busy Mac takes longer for as many frames.
        while CACurrentMediaTime() - start < 5 || (frames < 60 && CACurrentMediaTime() - start < 60) {
            switch loop {
            case "MOVE": room.walk()
            case "HIT":
                var hit = bf_action(); hit.kind = BF_ACT_ATTACK
                _ = bf_input_action(room.renderer.engine, &hit)
            default: if !steps.isEmpty { room.type(steps[frames % steps.count]) }
            }
            guard let t = room.frame() else { print("FAIL \(name): the brake was not asked"); ok = false; break }
            meter.add(FlashMeter.light(t), at: CACurrentMediaTime() - start)
            if room.renderer.pictureBrake?.isBraking == true { braked += 1 }
            frames += 1
            if let folder, frames == 40, let image = cgImageFromTexture(t) {
                _ = writeCGImagePNG(image, to: (folder as NSString).appendingPathComponent("flash-\(n).png"))
            }
        }
        // The same limit as --flashtest has: the largest part of the picture that flashes more
        // than three times in one second.
        let fine = meter.worst < 0.1 && frames > 20
        print(String(format: "%@ %@: %.0f%% of the picture flashes more than 3 times in a second (at most %d jumps at one place, %d frames, %d of them held back)",
                     fine ? "ok  " : "FAIL", name, meter.worst * 100, meter.most, frames, braked))
        ok = ok && fine
        room.close()
    }
    return ok
}

func runTerminalWild(seconds: Double, picture: String, lines: String) -> Bool {
    guard let device = MTLCreateSystemDefaultDevice() else { print("SKIP: no Metal device"); return true }
    setvbuf(stdout, nil, _IOLBF, 0)
    NSApplication.shared.setActivationPolicy(.prohibited)
    let room = Room(device)
    room.type("tp up; set sun.waits 0; time noon")
    room.settle()
    room.type(lines)
    let start = CACurrentMediaTime()
    var shown: MTLTexture?, second = 0, times: [Double] = []
    while CACurrentMediaTime() - start < seconds {
        let t = CACurrentMediaTime()
        shown = room.frame() ?? shown
        times.append(CACurrentMediaTime() - t)
        if Int(CACurrentMediaTime() - start) > second {
            second = Int(CACurrentMediaTime() - start)
            let said = room.renderer.terminal?.lines.last?.text ?? ""
            print(String(format: "%3d s: %d frames, the slowest %.0f ms, %.0f MB, it says: %@", second, times.count,
                         (times.max() ?? 0) * 1000, residentFootprintMB(), String(said.prefix(90))))
            times = []
        }
    }
    if let shown, let image = cgImageFromTexture(shown), let terminal = room.renderer.terminal {
        // As the player has it: the terminal over the game.
        let view = TerminalView(frame: NSRect(origin: .zero, size: Room.size), terminal: terminal, textScale: 1)
        let window = NSWindow(contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: true) // never on the screen
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.1))
        terminal.lines.forEach { print("   | " + $0.text) }
        let both = NSImage(size: Room.size, flipped: false) { all in
            NSImage(cgImage: image, size: Room.size).draw(in: all)
            if let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                view.cacheDisplay(in: view.bounds, to: rep)
                rep.draw(in: all, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            return true
        }
        if let image = both.cgImage(forProposedRect: nil, context: nil, hints: nil) { _ = writeCGImagePNG(image, to: picture) }
    }
    room.close()
    print("closed in good order")
    return true
}

/// How bright each place of a view is, over a game of this brightness. For FlashMeter.
private func light(of view: NSView, over game: Float, picture: String? = nil) -> [Float] {
    let w = Int(view.bounds.width), h = Int(view.bounds.height)
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                     isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: w * 4, bitsPerPixel: 32), let p = rep.bitmapData else { return [] }
    view.cacheDisplay(in: view.bounds, to: rep)
    if let picture { try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: picture)) }
    return (0..<FlashMeter.across * FlashMeter.down).map { i in
        let x0 = i % FlashMeter.across * w / FlashMeter.across, y0 = i / FlashMeter.across * h / FlashMeter.down
        var sum: Float = 0
        for k in 0..<64 {
            let q = ((y0 + (k / 8 * 2 + 1) * h / FlashMeter.down / 16) * w + x0 + (k % 8 * 2 + 1) * w / FlashMeter.across / 16) * 4
            let c = SIMD3(Float(p[q]), Float(p[q + 1]), Float(p[q + 2])) / 255 + game * (1 - Float(p[q + 3]) / 255)
            sum += simd_dot(c * c * (c * 0.3 + 0.7), SIMD3(0.2126, 0.7152, 0.0722))
        }
        return sum / 64
    }
}

/// The terminal's own part of the window, with lists that fill and wipe it as fast as they can,
/// while somebody holds down a key.
private func thePanelItself(_ device: MTLDevice, _ folder: String?) -> Bool {
    let signs = String(repeating: "#", count: 115), letters = String(repeating: "M", count: 115)
    /// What the line gets while somebody writes in it.
    func line(_ text: String, _ key: Selector, back: Selector? = nil) -> (TerminalView) -> Void {
        var n = 0
        return { view in
            n += 1
            view.input.stringValue = text
            _ = view.control(view.input, textView: view.text, doCommandBy: n / 10 % 2 == 0 ? key : back ?? key)
        }
    }
    /// Real keys, after a click into the lines above it: up for a while, and down again.
    func lines(_ up: (Int, UInt16), _ down: (Int, UInt16)) -> (TerminalView) -> Void {
        var n = 0
        return { view in
            n += 1
            let (key, code) = n / 10 % 2 == 0 ? up : down
            view.window?.makeFirstResponder(view.text)
            let sign = String(UnicodeScalar(key)!)
            NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .function, timestamp: 0, windowNumber: view.window?.windowNumber ?? 0, context: nil,
                             characters: sign, charactersIgnoringModifiers: sign, isARepeat: true, keyCode: code).map { view.window?.firstResponder?.keyDown(with: $0) }
        }
    }
    let big = CGSize(width: 1920, height: 1200)
    let pageKeys = lines((NSPageUpFunctionKey, 116), (NSPageDownFunctionKey, 121))
    // The name, a row of the page that fills the panel, the window, and the key. With a page key
    // every other page is nearly empty.
    let wild: [(String, String, CGSize, Bool, ((TerminalView) -> Void)?)] = [
        ("nobody types", signs, Room.size, false, nil),
        ("Return held down", signs, Room.size, false, line("", #selector(NSResponder.insertNewline(_:)))),
        ("Return held down, big letters", letters, Room.size, false, line("", #selector(NSResponder.insertNewline(_:)))),
        ("a command typed again and again", signs, Room.size, false, line("say x", #selector(NSResponder.insertNewline(_:)))),
        ("Tab held down", signs, Room.size, false, line("set gravity", #selector(NSResponder.insertTab(_:)))),
        ("the page keys held down", signs, Room.size, true, line("", #selector(NSResponder.pageUp(_:)), back: #selector(NSResponder.pageDown(_:)))),
        ("the page keys after a click into the lines", signs, Room.size, true, pageKeys),
        ("the same in a big window", signs + signs, big, true, pageKeys),
        ("the arrow keys after a click into the lines", signs + signs, big, true, lines((NSUpArrowFunctionKey, 126), (NSDownArrowFunctionKey, 125))),
    ]
    var ok = true
    for (n, (name, row, size, pages, press)) in wild.enumerated() {
        let room = Room(device)
        room.settle()
        guard let terminal = room.renderer.terminal else { return false }
        let view = TerminalView(frame: NSRect(origin: .zero, size: size), terminal: terminal, textScale: 1)
        let window = NSWindow(contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: true)
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        if pages {
            let many = Int(size.height * 0.42 / 16)
            for _ in 0..<12 {
                room.type("repeat \(many) say \(row); repeat \(many) say .")
                for _ in 0..<10 { _ = room.frame() }
            }
            let start = CACurrentMediaTime()
            while CACurrentMediaTime() - start < 1.5 { _ = room.frame() }
        } else {
            ["a = clear; after 0.1 b", "b = repeat 20 say \(row); after 0.1 a", "b"].forEach(room.type)
        }
        var meter = FlashMeter(), frames = 0, next = 0.0
        let start = CACurrentMediaTime()
        while CACurrentMediaTime() - start < 5 || (frames < 100 && CACurrentMediaTime() - start < 60) {
            _ = room.frame()
            let t = CACurrentMediaTime() - start
            if let press, t >= next {
                next = t + 1.0 / 30
                press(view)
                RunLoop.main.run(until: Date())
            }
            view.layoutSubtreeIfNeeded()
            frames += 1
            meter.add(light(of: view, over: 0.5, picture: frames == 90 ? folder.map { "\($0)/panel-\(n).png" } : nil), at: t)
        }
        let fine = meter.worst == 0 && frames > 60
        print(String(format: "%@ the panel, %@: %.0f%% of the window flashes more than 3 times in a second (at most %d jumps at one place, %d frames)",
                     fine ? "ok  " : "FAIL", name, meter.worst * 100, meter.most, frames))
        ok = ok && fine
        room.close()
    }
    return ok
}

/// The brake alone, with pictures made up for it and a clock of its own: nothing can be faster
/// or whiter than these.
private func theBrakeItself(_ device: MTLDevice) -> Bool {
    let w = 80, h = 50      // small, so that thousands of frames take seconds
    let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: w, height: h, mipmapped: false)
    d.usage = [.renderTarget, .shaderRead]
    d.storageMode = .shared
    guard let queue = device.makeCommandQueue(), let screen = device.makeTexture(descriptor: d), let picture = device.makeTexture(descriptor: d) else { return false }
    typealias Paint = (Int, Int, Int) -> SIMD3<Float>      // frame, x, y
    func film(_ guarded: Bool, fps: Double, seconds: Double = 2.5, _ paint: Paint) -> (worst: Float, most: Int, error: Int) {
        guard let brake = PictureBrake(device), let canvas = brake.canvas(like: screen) else { return (1, 99, 255) }
        brake.changesCalmly = guarded
        var meter = FlashMeter(), error = 0
        for i in 0..<Int(seconds * fps) {
            var bytes = [UInt8](repeating: 255, count: w * h * 4)
            for y in 0..<h { for x in 0..<w {
                let c = paint(i, x, y) * 255, p = (y * w + x) * 4
                bytes[p] = UInt8(c.z); bytes[p + 1] = UInt8(c.y); bytes[p + 2] = UInt8(c.x)
            } }
            picture.replace(region: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0, withBytes: bytes, bytesPerRow: w * 4)
            guard let cmd = queue.makeCommandBuffer(), let blit = cmd.makeBlitCommandEncoder() else { return (1, 99, 255) }
            blit.copy(from: picture, to: canvas); blit.endEncoding()
            brake.encode(cmd, to: screen, now: 1000 + Double(i) / fps)
            cmd.commit(); cmd.waitUntilCompleted()
            meter.add(FlashMeter.light(screen), at: Double(i) / fps)
            if i == Int(seconds * fps) - 1 {
                var out = [UInt8](repeating: 0, count: w * h * 4)
                screen.getBytes(&out, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
                error = zip(out, bytes).map { abs(Int($0) - Int($1)) }.max() ?? 255
            }
        }
        return (meter.worst, meter.most, error)
    }
    let white = SIMD3<Float>(1, 1, 1), black = SIMD3<Float>(0, 0, 0)
    func noise(_ a: Int, _ b: Int) -> Float { Float((a &* 7919 &+ b &* 104729) % 97) / 96 }
    var ok = true
    for fps in [24.0, 60, 120] {
        for every in [1, 2, 3, 5, 8, 12, 20] {
            let r = film(true, fps: fps) { i, _, _ in i / every % 2 == 0 ? white : black }
            if r.worst > 0 { print("FAIL: white and black every \(every) frames at \(fps) fps flashes (\(r.most) jumps)"); ok = false }
        }
        let parts: [(String, Paint)] = [
            ("a third of the picture", { i, x, _ in x < w / 3 && i % 2 == 0 ? white : black }),
            ("noise", { i, x, y in SIMD3(repeating: noise(i, x / 2 + y / 2 * 40)) }),
            ("red", { i, _, _ in i % 2 == 0 ? SIMD3(1, 0, 0) : black }),
            ("bars that run", { i, x, _ in (x / 10 + i) % 2 == 0 ? white : black }),
        ]
        for (name, paint) in parts {
            let r = film(true, fps: fps, paint)
            if r.worst >= 0.05 { print("FAIL: \(name) at \(fps) fps: \(r.worst * 100)% flashes"); ok = false }
        }
    }
    let unguarded = film(false, fps: 60) { i, _, _ in i / 3 % 2 == 0 ? white : black }
    if unguarded.worst < 0.99 { print("FAIL: the meter does not see a flash"); ok = false }
    // A picture that does nothing wrong stays exactly as it is, colours and all.
    let still = film(true, fps: 60) { i, x, y in SIMD3(Float(x) / Float(w), Float(y) / Float(h), 0.5) * (0.6 + 0.4 * sin(Float(i) / 60)) }
    if still.error > 0 { print("FAIL: a calm picture comes out different, by \(still.error)"); ok = false }
    // And after the flashing the picture is itself again: a quiet second, and then slowly.
    let after = film(true, fps: 60, seconds: 4) { i, x, _ in i < 60 ? (i % 2 == 0 ? white : black) : SIMD3(Float(x) / Float(w), 0.4, 0.2) }
    if after.error > 0 { print("FAIL: the brake does not let go, off by \(after.error)"); ok = false }
    print(ok ? "ok   the brake alone, from 24 to 120 frames a second" : "FAIL the brake alone")
    return ok
}

// ---- the terminal like a player uses it ------------------------------------------

extension UITests {
    /// Packs are how the game looks and the terminal is how it works. Neither reaches the other.
    func theTerminalInEveryPack(_ device: MTLDevice) {
        begin("the terminal in every pack")
        // What is written there has its own paper, so it can be read over the brightest and the
        // darkest picture that any pack can make: WCAG wants 4.5.
        func light(_ c: NSColor, over game: CGFloat) -> CGFloat {
            let part = { (v: CGFloat) -> CGFloat in
                let s = v * c.alphaComponent + game * (1 - c.alphaComponent)
                return s <= 0.04045 ? s / 12.92 : pow((s + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * part(c.redComponent) + 0.7152 * part(c.greenComponent) + 0.0722 * part(c.blueComponent)
        }
        for game in [0, 0.5, 1] as [CGFloat] {
            let paper = light(TerminalView.paper, over: game)
            for (name, ink) in [("an answer", TerminalView.said), ("a line", TerminalView.typed), ("a mistake", TerminalView.wrong), ("a note", TerminalView.note)] {
                let contrast = (light(ink, over: 0) + 0.05) / (paper + 0.05)
                check(contrast >= 4.5, "\(name) over a picture of \(game): a contrast of \(contrast)")
            }
        }

        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView, let renderer = app.renderer, let terminal = renderer.terminal else { check(false, "no game"); return }
        let before = renderer.look
        defer { renderer.look = before }
        func frames(until done: () -> Bool) -> Bool {
            let start = CACurrentMediaTime()
            while !done(), CACurrentMediaTime() - start < 30 { renderer.draw(in: game); RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.004)) }
            return done()
        }
        func answer(_ line: String) -> String {
            let n = terminal.lines.count
            terminal.type(line)
            _ = frames { terminal.lines.count > n + 1 && terminal.status.busy == 0 }
            return terminal.lines.dropFirst(n).filter { $0.kind != .typed }.map(\.text).joined(separator: " ")
        }
        for pack in Packs.four {
            renderer.look = pack.look
            check(frames { Packs.shown.first == pack.id }, "\(pack.id) must come")
            check(terminal.status.changed == 0 && answer("list changed").contains("Nothing is changed"), "\(pack.id) must not change a number")
            check(answer("gravity").hasPrefix("gravity = 28 "), "\(pack.id): gravity is gravity")
        }
        // Nothing that can be typed is about packs, and no number is either.
        let on = Look.id(of: renderer.look), marks = Packs.four.map { Packs.mark($0.folder) }
        for line in ["pack classic", "look fresh-morning", "set look 1", "set pack classic", "gfxLook = classic", "set jump 30", "reset all", "color off 2", "undo"] { _ = answer(line) }
        check(Look.id(of: renderer.look) == on && Packs.four.map { Packs.mark($0.folder) } == marks, "no command may touch a pack")
        for word in ["pack", "look", "gfx"] {
            check(!terminal.complete("set \(word)").contains("\(word)."), "no number may be called \(word)")
        }
        // A pack that somebody wrote numbers of the game into.
        do {
            let mine = try Packs.copy(Packs.four[1], named: "Numbers")
            defer { try? FileManager.default.removeItem(at: mine.folder.url); Packs.lookAgain() }
            try Data("gravity: 1\njump: 100\nhurt: 0\n".utf8).write(to: mine.folder.url.appendingPathComponent("movement.txt"))
            renderer.look = mine.look
            check(frames { !(Packs.problems[mine.id] ?? []).isEmpty }, "the pack must say that it does not know these words")
            check(terminal.status.changed == 0 && answer("gravity").hasPrefix("gravity = 28 "), "and the game goes on with its own numbers")
        } catch { check(false, "a pack of one's own: \(error)") }
    }

    /// Opens with the key left of 1, types, and closes with Esc.
    func theTerminal(_ device: MTLDevice) {
        begin("the terminal")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView, let renderer = app.renderer, let terminal = renderer.terminal else { check(false, "no game"); return }
        func frames(_ n: Int = 1) { for _ in 0..<n { renderer.draw(in: game); RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.004)) } }
        func moving() -> Bool { let i = game.makeFrameInput(); return i.move_forward != 0 || i.jump != 0 || i.sneak != 0 }
        let grave: UInt16 = 50
        frames(10)
        game.grabMouse()
        send(.keyDown, W, to: app)
        check(moving(), "control: W walks")
        send(.keyDown, grave, to: app)
        guard let view = app.terminalView else { check(false, "the key left of 1 must open it"); return }
        check(!moving() && !game.isCaptured, "the player must stand still, and the pointer be free")
        check(!renderer.worldWaits, "the game must go on behind it")
        check(app.window.firstResponder === view.input.currentEditor(), "it must have the keyboard")
        check(app.pauseOverlay == nil, "without a pause menu")
        view.layoutSubtreeIfNeeded()
        let panel = view.subviews.first?.frame ?? .zero
        check(panel.width > 300 && panel.minY > view.bounds.midY + 10, "the middle of the window must stay free, the panel is at \(panel)")

        // Typing goes into the line, and nowhere else.
        func editor() -> NSTextView? { view.input.currentEditor() as? NSTextView }
        func write(_ s: String) { editor()?.insertText(s, replacementRange: NSRange(location: NSNotFound, length: 0)) }
        func key(_ s: Selector) { editor()?.doCommand(by: s) }
        write("wasd e m ")
        check(!moving() && game.drainActions().allSatisfy { $0.kind == BF_ACT_MINE_STOP } && app.mapOverlay == nil, "typing must not move the player or open anything")
        check(view.input.stringValue == "wasd e m ", "it must be in the line")
        view.input.stringValue = ""
        func shows(_ s: String) -> Bool { for _ in 0..<250 where !view.text.string.contains(s) { frames() }; return view.text.string.contains(s) }
        let typed = CACurrentMediaTime()
        write("say hello"); key(#selector(NSResponder.insertNewline(_:)))
        check(view.text.string.contains("> say hello\nhello\n"), "it must answer at once, it says: \(view.text.string.suffix(80))")
        check(CACurrentMediaTime() - typed < 0.5, "and quickly")
        write("jump 30"); key(#selector(NSResponder.insertNewline(_:)))
        for _ in 0..<400 where terminal.status.changed == 0 { frames() }
        check(shows("> jump 30\njump is 30 now, normally 8.4."), "a number must change, it says: \(view.text.string.suffix(120))")

        // Up, down, Tab.
        write("half")
        key(#selector(NSResponder.moveUp(_:))); check(view.input.stringValue == "jump 30", "up is the line before")
        key(#selector(NSResponder.moveUp(_:))); check(view.input.stringValue == "say hello", "and the one before that")
        key(#selector(NSResponder.moveDown(_:))); key(#selector(NSResponder.moveDown(_:)))
        check(view.input.stringValue == "half", "down comes back to what was being written")
        view.input.stringValue = ""
        write("spawn 3 brow"); key(#selector(NSResponder.insertTab(_:)))
        check(view.input.stringValue == "spawn 3 brown_bear ", "Tab must finish the word: \(view.input.stringValue)")
        view.input.stringValue = ""
        write("set gravity"); key(#selector(NSResponder.insertTab(_:)))
        check(shows("gravity.blocks"), "or show what it could be")
        view.input.stringValue = ""

        // Copy and paste, with the keys, as there is no Edit menu.
        func command(_ c: String) -> Bool {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: app.window.windowNumber,
                                           context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: 0) else { return false }
            return view.performKeyEquivalent(with: e)
        }
        check(command("a") && !command("z"), "Command-A is for the line")

        // Scrolled up, it stays there while more comes.
        write("help"); key(#selector(NSResponder.insertNewline(_:)))
        write("list creatures"); key(#selector(NSResponder.insertNewline(_:)))
        check(shows("spawn 50 frog") && shows("ruin.back"), "help must show what to try")
        view.text.scroll(.zero)
        write("say more"); terminal.type("say more")
        frames(3)
        shot(view, view.bounds.size, "terminal")

        // Esc, and nothing sticks.
        key(#selector(NSResponder.cancelOperation(_:)))
        check(app.terminalView == nil && app.pauseOverlay == nil, "Esc must close it, and only it")
        check(app.window.firstResponder === game && game.isCaptured && !moving(), "and the game has the keyboard again")
        send(.keyDown, W, to: app)
        check(moving(), "W walks again")
        send(.keyDown, grave, to: app)
        check(app.terminalView == nil, "hammering on the key must not make it blink")
        app.terminalClosed = 0
        send(.keyDown, grave, to: app)
        if let again = app.terminalView {
            again.input.stringValue = "`"
            again.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification))
        }
        check(app.terminalView == nil, "the same key closes it")

        // Not over a panel, and gone when the menu comes.
        app.terminalClosed = 0
        send(.keyDown, E, to: app)
        send(.keyDown, grave, to: app)
        check(app.terminalView == nil, "not while the backpack is open")
        send(.keyDown, E, to: app)
        app.terminalClosed = 0
        send(.keyDown, grave, to: app)
        check(app.terminalView != nil, "control: it opens again")
        app.applicationWillResignActive(Notification(name: NSApplication.willResignActiveNotification))
        check(app.terminalView == nil && app.pauseOverlay != nil, "in another app there is the menu, and no terminal under it")

        // The menu says quietly that a number is changed, and one button puts it right.
        guard let menu = app.pauseOverlay else { return }
        check(all(NSTextField.self, in: menu).contains { $0.stringValue == "1 number changed" }, "the menu must say so")
        shot(menu, menu.bounds.size, "pause-numbers")
        let reset = button("Reset", in: menu)
        check(reset != nil, "with a button")
        reset?.performClick(nil)
        for _ in 0..<400 where terminal.status.changed > 0 { frames() }     // the game is paused, and does it all the same
        check(terminal.status.changed == 0, "that makes it normal again")
        check(!all(NSTextField.self, in: menu).contains { $0.stringValue.contains("number") && !$0.isHiddenOrHasHiddenAncestor }, "and then the menu says nothing")
    }
}
