#if DEBUG
import GameController
import UIKit
import CBlockcore

/// Checks of the iPad screens (#360), in debug builds only. ci/check-ipad.sh starts the app
/// with `--padcheck` on a simulator of its own; the app checks itself and quits. It makes
/// no sound: a check must never be heard.
@MainActor
enum PadChecks {
    nonisolated static let arguments = ProcessInfo.processInfo.arguments
    nonisolated static let active = arguments.contains { ["--padcheck", "--padshow", "--padtime"].contains($0) }

    private static var failures = 0
    private static var section = ""
    private static var refill: () -> Void = {}
    /// Stands in for a window's own buttons, which only a window on the iPad's desktop has.
    static var windowButtons: CGSize?

    static func start(in window: UIWindow) {
        guard active else { return }
        NetDiscovery.silent = true
        if arguments.contains("--padtime") { window.rootViewController = LookTimer(); return }
        Task {
            if let i = arguments.firstIndex(of: "--padshow") {
                await show(arguments[i + 1], size: arguments[i + 2], in: window)
                return
            }
            maps()
            await layouts(in: window)
            await looks(in: window)
            await damagedWorld(in: window)
            await leavingWithoutASave(in: window)
            await inTheBackground(in: window)
            await readingAndVillagers(in: window)
            await playingTogether(in: window)
            await walkingAndRunning(in: window)
            await theTerminal(in: window)
            print(failures == 0 ? "PADCHECK OK" : "PADCHECK FAIL: \(failures) problem(s)")
            exit(failures == 0 ? 0 : 1)
        }
    }

    private static func begin(_ name: String) { section = name; print("padcheck: \(name)") }

    private static func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        if !ok { failures += 1; print("  FAIL (\(section)): \(what())") }
    }

    // ---- maps --------------------------------------------------------------

    /// North is -z and up, east is +x and right: for the arrow, and for a place on the map.
    private static func maps() {
        begin("maps")
        let cells = 512, period = 32768, middle = Float(period / 2)
        let ways: [(String, Float, Float)] = [("north", 0, -1), ("east", 1, 0), ("south", 0, 1), ("west", -1, 0)]
        for (name, x, z) in ways {
            // One home, 600 blocks that way, and the player looking at it.
            let home = MapView.Marker(x: Int32(middle + x * 600), z: Int32(middle + z * 600),
                                      kind: 0, id: 1, name: "Home")
            let map = IPadWorldMapView(frame: CGRect(x: 0, y: 0, width: 432, height: 432))
            map.snapshot = Renderer.MapSnapshot(
                explored: [UInt8](repeating: 0, count: cells * cells / 8), period: period, cellSize: 64,
                cells: cells, markers: [home], playerX: middle, playerZ: middle, facing: atan2(x, z))
            while map.viewSpan > 2048 { map.zoomIn() }
            while map.viewSpan < 2048 { map.zoomOut() }
            look("the map", at: map, home: 600 * 400 / 2048, name, x, z)

            let mini = IPadMinimapView(frame: CGRect(x: 0, y: 0, width: 150, height: 150))
            mini.show(markers: [home], x: middle, z: middle, facing: atan2(x, z), period: period)
            look("the minimap", at: mini, home: 600 * 65 / 1400, name, x, z)
        }
    }

    private static func look(_ what: String, at view: UIView, home: CGFloat, _ name: String, _ x: Float, _ z: Float) {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let image = UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in view.draw(view.bounds) }
        func colour(_ away: CGFloat, side: CGFloat = 0) -> (r: Int, g: Int, b: Int) {
            let p = CGPoint(x: view.bounds.midX + CGFloat(x) * away + CGFloat(z) * side,
                            y: view.bounds.midY + CGFloat(z) * away + CGFloat(x) * side)
            var pixel = [UInt8](repeating: 0, count: 4)
            let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                    space: CGColorSpaceCreateDeviceRGB(),
                                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            context.translateBy(x: -p.x, y: p.y - view.bounds.height + 1)
            context.draw(image.cgImage!, in: view.bounds)
            return (Int(pixel[0]), Int(pixel[1]), Int(pixel[2]))
        }
        // The arrow is white from its middle to near its tip, and has a notch behind.
        let front = colour(5), back = colour(-7)
        check(front.g > 200, "\(what): looking \(name), the arrow must point \(name), found \(front)")
        check(back.g < 200, "\(what): looking \(name), the arrow points the other way, found \(back)")
        // A place is a red dot, beside whatever sign is drawn on it.
        let dot = colour(home, side: home > 60 ? 10 : 2)
        check(dot.r > 200 && dot.g < 120, "\(what): a home to the \(name) must be drawn to the \(name), found \(dot)")
    }

    // ---- looks -------------------------------------------------------------

    /// Settings that a look does not listen to are not offered. Nothing on the screen starts the
    /// timing of the looks, and the timing shows nothing but its word and its number.
    private static func looks(in window: UIWindow) async {
        begin("looks")
        window.frame = window.screen.bounds
        guard await open("play", .large, in: window) != nil, let root = window.rootViewController as? BlockfallRootViewController,
              let game = root.currentGame, let renderer = game.renderer else { check(false, "no game"); return }
        let before = renderer.look
        defer { renderer.look = before }
        for choice in Look.choices {
            renderer.look = choice.look
            game.showGraphicsSettings()
            await pause(1)
            for title in ["Soft shadows", "Material shine", "Bloom strength"] {
                let label = game.presentedViewController?.view.flatMap { labels(in: $0).first { $0.text?.hasPrefix(title) == true } }
                let shown = label.map { !($0.superview?.isHidden ?? true) }
                check(shown == (choice.look == nil || title == "Bloom strength"), "\(title) in \(choice.name): shown \(String(describing: shown))")
            }
            let held = game.presentedViewController?.view.map { gestures(in: $0).filter { type(of: $0) == UILongPressGestureRecognizer.self } } ?? []
            check(held.isEmpty, "holding a finger on something in the settings must do nothing, found \(held.map { "\($0.name ?? "one without a name") on a \(type(of: $0.view))" })")
            game.presentedViewController?.dismiss(animated: false)
            await pause(0.2)
        }
        // A pack of one's own (#369): copied into the folder that the Files app shows, on at once, and a mistake in it is told.
        do {
            let mine = try Packs.copy(Packs.of(renderer.look), named: "Alex's World")
            check(mine.folder.url.path.contains("/Documents/Packs/") && mine.problems.isEmpty, "the copy must be whole and where Files shows it, it is at \(mine.folder.url.path)")
            game.gameView.isPaused = false          // `open` holds the last frame, and only a game that runs notices a change
            defer { game.gameView.isPaused = true }
            renderer.look = mine.look
            await pause(1)
            try Data("bounce: boing\n".utf8).write(to: mine.folder.url.appendingPathComponent("movement.txt"))
            for _ in 0..<2400 where (Packs.problems[mine.id] ?? []).isEmpty { await pause(0.1) }
            check(!(Packs.problems[mine.id] ?? []).isEmpty, "the game must notice a mistake by itself")
            game.showGraphicsSettings()
            await pause(1)
            let words = game.presentedViewController?.view.map { labels(in: $0).filter { !$0.isHidden }.compactMap(\.text) } ?? []
            check(words.contains { $0.hasPrefix("Alex's World") }, "the settings must show the pack that is on")
            check(words.contains { $0.contains("movement.txt, line 1") }, "the settings must say what is wrong in it, they say \(words)")
            game.presentedViewController?.dismiss(animated: false)
            renderer.look = before
            try FileManager.default.removeItem(at: mine.folder.url)
            Packs.lookAgain()
            await pause(0.5)
        } catch { check(false, "a pack of one's own: \(error)") }
        let settings = UserDefaults.standard.dictionaryRepresentation().filter { $0.key.hasPrefix("gfx") || $0.key == Look.key } as NSDictionary
        let timer = LookTimer(rounds: 2, wholeWorld: false)
        window.rootViewController = timer
        let earlier = failures
        defer { window.rootViewController = root }
        for _ in 0..<2400 where timer.slowest == nil {
            // Whatever is drawn behind it, the screen is one calm colour from edge to edge.
            check(timer.cover.superview === timer.view && timer.view.subviews.last === timer.cover && timer.cover.frame == timer.view.bounds
                  && timer.cover.isOpaque && timer.cover.alpha == 1 && !timer.cover.isHidden, "the cover must hide everything while it measures")
            check(timer.word.text == "Measuring", "it must say what it does, it says \(timer.word.text ?? "nothing")")
            guard failures == earlier else { break }
            await pause(0.1)
        }
        check((timer.slowest ?? 0) > 0, "it must find a number, it drew \(timer.frames) frames")
        check(timer.word.text?.contains("Below 14 is smooth") == true, "it must show the number, it shows \(timer.word.text ?? "nothing")")
        let after = UserDefaults.standard.dictionaryRepresentation().filter { $0.key.hasPrefix("gfx") || $0.key == Look.key } as NSDictionary
        check(settings == after, "timing must leave the settings as they were")
        check(!FileManager.default.fileExists(atPath: timer.world.path), "timing must leave no world behind")
    }

    /// Our own. A switch or a slider has some of its own inside.
    private static func gestures(in view: UIView) -> [UIGestureRecognizer] {
        view is UIControl ? [] : (view.gestureRecognizers ?? []) + view.subviews.flatMap(gestures)
    }

    private static func labels(in view: UIView) -> [UILabel] {
        (view as? UILabel).map { [$0] } ?? view.subviews.flatMap(labels)
    }

    // ---- worlds ------------------------------------------------------------

    /// A world with a damaged map opens, and says what is missing.
    private static func damagedWorld(in window: UIWindow) async {
        begin("a damaged world")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        window.frame = window.screen.bounds
        let world = worlds.appendingPathComponent("Damaged")
        root.showGame(saveDir: world, fresh: true, seed: 24)
        check(root.currentGame?.renderer?.saveWorld() == true, "it must save")
        root.currentGame?.handleSceneDidDisconnect()
        root.showWorldMenu()
        try? Data("BF".utf8).write(to: world.appendingPathComponent("map.dat"))
        root.showGame(saveDir: world, fresh: false, seed: 0)
        await pause(1)
        let game = root.currentGame
        let note = game?.presentedViewController as? UIAlertController
        check(game?.renderer != nil, "it must open")
        check(note?.title == Renderer.lostTitle && note?.message?.contains("• your map\n") == true,
              "it must say what is missing, it said \(note?.message ?? "nothing")")
        check(game?.gameView.worldIsPaused == true, "the game must wait while the player reads")
        picture(of: window, "damaged-world")
        note?.dismiss(animated: false)
        await pause(0.2)
    }

    /// The way back to the worlds, with a folder that can't be written.
    private static func leavingWithoutASave(in window: UIWindow) async {
        begin("leaving when the world can't be saved")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        let world = worlds.appendingPathComponent("Locked")
        root.showGame(saveDir: world, fresh: true, seed: 24)
        await pause(0.2)
        try? FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: world.path)
        root.currentGame?.pauseOverlay.onWorlds?()
        await pause(1)
        let alert = root.currentGame?.presentedViewController as? UIAlertController
        check(alert?.title == Renderer.saveFailureTitle, "it must say the world was not saved")
        check(alert?.actions.map(\.title) == ["Try Again", "Leave Anyway"], "the player must be able to choose")
        check(root.currentGame?.renderer != nil, "the world must stay open until then")
        picture(of: window, "not-saved")
        alert?.dismiss(animated: false)
        await pause(0.2)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: world.path)
        root.currentGame?.pauseOverlay.onWorlds?()
        check(root.currentGame == nil, "after a good save it must go back to the worlds")
    }

    /// The save folder is locked during play only, and a world that changed meanwhile is left alone.
    private static func inTheBackground(in window: UIWindow) async {
        begin("a world in the background")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        let world = worlds.appendingPathComponent("Away"), meta = world.appendingPathComponent("world.meta")
        func locked() -> Bool {
            let folder = Darwin.open(world.path, O_RDONLY)
            defer { close(folder) }
            return flock(folder, LOCK_EX | LOCK_NB) != 0
        }
        root.showGame(saveDir: world, fresh: true, seed: 24)
        await pause(0.2)
        guard let game = root.currentGame else { check(false, "no game"); return }
        func away() { game.handleSceneWillResignActive(); game.handleSceneDidEnterBackground() }
        check(locked(), "the folder must be locked during play")
        away()
        check(!locked(), "no lock may be held in the background")
        game.didReceiveMemoryWarning()
        check(!locked(), "also not after a save there")
        game.handleSceneDidBecomeActive()
        check(locked() && game.presentedViewController == nil, "back in the game it must be locked again")
        away()
        let theirs = Data("another copy wrote this".utf8)
        try? theirs.write(to: meta)
        game.handleSceneDidBecomeActive()
        await pause(1)
        let alert = game.presentedViewController as? UIAlertController
        check(alert?.message == Renderer.takenNote, "it must say that the world changed")
        check(game.gameView.worldIsPaused, "the game must stand still")
        picture(of: window, "changed-meanwhile")
        away()
        check((try? Data(contentsOf: meta)) == theirs, "it must never save over the change")
        alert?.dismiss(animated: false)
        await pause(0.2)
        root.showWorldMenu()
    }

    private static func button(_ title: String, in view: UIView) -> UIButton? {
        for v in view.subviews where !v.isHidden {
            if let b = v as? UIButton, b.configuration?.title == title { return b }
            if let b = button(title, in: v) { return b }
        }
        return nil
    }

    private static func says(_ text: String, in view: UIView) -> Bool {
        view.subviews.contains { !$0.isHidden && (($0 as? UILabel)?.text?.contains(text) == true || says(text, in: $0)) }
    }

    /// The backpack, a barrel and a villager stop the clock, and villagers give their quests (#364).
    private static func readingAndVillagers(in window: UIWindow) async {
        begin("reading, and villagers")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        window.frame = window.screen.bounds
        root.showGame(saveDir: worlds.appendingPathComponent("Reading"), fresh: true, seed: 24)
        guard let game = root.currentGame, let renderer = game.renderer, let view = game.gameView else { check(false, "no game"); return }
        check(!renderer.worldWaits, "control: the clock runs during play")
        view.toggleInventory(open: true)
        check(renderer.worldWaits, "it must wait while the backpack is open")
        view.toggleInventory(open: false)
        view.setChestPanel(open: true)
        check(renderer.worldWaits, "and while a barrel is open")
        view.setChestPanel(open: false)
        check(!renderer.worldWaits, "and go on after that")
        for _ in 0..<50 where game.presentedViewController != nil { await pause(0.1) }   // an earlier message going away
        renderer.onDialogue?(3)
        await pause(1)
        let lena = game.presentedViewController as? UIAlertController
        check(renderer.worldWaits, "and while a villager talks")
        check(lena?.message?.contains("I love plants") == true, "she must say her own words, she says \(lena?.message ?? "nothing")")
        check(lena?.actions.contains { $0.title == "What are you cooking?" } == true, "and the player can ask about her quest")
        picture(of: window, "villager")
        lena?.dismiss(animated: false)
        await pause(0.3)
        root.showWorldMenu()
    }

    /// From the pause screen into a friend's world, and what the screen says on the way.
    private static func playingTogether(in window: UIWindow) async {
        begin("playing together")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        window.frame = window.screen.bounds
        // The friend is another engine in this app, reached over the iPad's own network.
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("friend")
        var cfg = bf_engine_config(), error = BF_OK, port: UInt16 = 41_000
        cfg.abi_version = BF_ABI_VERSION
        cfg.start_mode = BF_MODE_CREATIVE
        cfg.render_distance_chunks = 4
        cfg.content_dir = persistentCString(Bundle.main.resourcePath! + "/content")
        cfg.save_dir = persistentCString(folder.path)
        cfg.player_name = persistentCString("friend")
        guard let friend = bf_engine_create(&cfg, &error) else { check(false, "no friend"); return }
        defer { bf_engine_destroy(friend) }
        _ = bf_world_new(friend, 99)
        while bf_net_host_start(friend, port) != BF_OK { port += 1 }

        root.showGame(saveDir: worlds.appendingPathComponent("Together"), fresh: true, seed: 24)
        guard let game = root.currentGame, let renderer = game.renderer else { check(false, "no game"); return }
        game.handleSceneDidBecomeActive()
        let ownHome = home(renderer)
        func wait(_ until: () -> Bool) async -> Bool {
            for _ in 0..<300 where !until() {
                var input = bf_frame_input()
                _ = bf_frame_begin(friend, &input, 0.02)
                await pause(0.02)
            }
            return until()
        }
        func press(_ title: String) {
            guard let b = button(title, in: game.view) else { check(false, "no \"\(title)\" button"); return }
            b.sendActions(for: .touchUpInside)
        }
        game.setPaused(true)
        press("Play Together")
        press("Let a Friend Join")
        check(says("Waiting for a friend", in: game.view), "it must say that it waits")
        press("Stop Letting Friends In")
        press("Join a Friend")
        check(says("Looking for a friend", in: game.view), "it must say that it looks")
        renderer.together?.discovery.onHostFound?("127.0.0.1", port)   // what Bonjour would find
        check(says("Found a game", in: game.view), "it must say that it found one")
        check(await wait { bf_net_peer_count(friend) == 1 && renderer.othersConnected }, "they must be together")
        check(button("Resume", in: game.view) == nil && !game.gameView.worldIsPaused, "the menus must make way for the friend's world")
        check(await wait { says("You are in your friend's world", in: game.hud) }, "a message must say so")
        // Off to another app and back.
        game.handleSceneWillResignActive(); game.handleSceneDidEnterBackground()
        await pause(1)
        game.handleSceneDidBecomeActive()
        check(await wait { renderer.together?.status.state == BF_NET_JOINED && renderer.othersConnected }, "back from the background they must be together again")
        _ = bf_net_stop(friend)
        check(await wait { !renderer.othersConnected }, "the friend must be gone")
        // Nothing is saved from here on: it says so by itself, and goes on saying it.
        check(await wait { says("nothing you build here is saved", in: game.togetherOverlay) && !game.togetherOverlay.isHidden },
              "it must say what it means that the friend has gone")
        picture(of: window, "friend-left")
        press("Back")
        game.setPaused(false)
        for _ in 0..<2 {
            check(await wait { says("Nothing you build here is saved", in: game.hud) }, "it must go on saying so")
            await pause(3.5)
        }
        picture(of: window, "alone-in-a-friends-world")
        // Home in one step, and it is their own world.
        game.setPaused(true)
        check(button("Save & Choose World", in: game.pauseOverlay) == nil, "the button may not say that it saves this world")
        press("Go Home")
        await pause(0.5)
        check(root.currentGame != nil && root.currentGame !== game, "it must open their own world at once")
        check(root.currentGame?.renderer?.together?.visiting == false, "and that is theirs again")
        check(home(root.currentGame?.renderer) == ownHome && ownHome != "no home", "it must be the world they left, home was \(ownHome)")
        root.showWorldMenu()
    }

    /// #368: from the pause screen into the terminal, a few commands, and back to the game.
    private static func theTerminal(in window: UIWindow) async {
        begin("the terminal")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        window.frame = window.screen.bounds
        root.showGame(saveDir: worlds.appendingPathComponent("Terminal"), fresh: true, seed: 24)
        guard let game = root.currentGame, let renderer = game.renderer, let terminal = renderer.terminal else { check(false, "no game"); return }
        for _ in 0..<400 where !renderer.isWorldReady { await pause(0.1) }
        let view = game.terminalOverlay
        func wait(_ until: () -> Bool) async -> Bool {
            for _ in 0..<200 where !until() { await pause(0.05) }
            return until()
        }
        func type(_ line: String) {
            view.input.text = line
            _ = view.textFieldShouldReturn(view.input)
        }
        game.gameView.setTouchMovement(strafe: 0, forward: 1)
        check(game.gameView.makeFrameInput().move_forward > 0, "control: the thumb walks")
        game.setPaused(true)
        guard let open = button("Terminal", in: game.pauseOverlay) else { check(false, "no button in the pause screen"); return }
        open.sendActions(for: .touchUpInside)
        check(!view.isHidden && game.pauseOverlay.isHidden && !renderer.worldWaits, "it must open over the running game")
        check(game.gameView.makeFrameInput().move_forward == 0, "and the player stand still")
        check(view.input.autocorrectionType == .no && view.input.autocapitalizationType == .none, "words stay as they are typed")
        type("say hello")
        check(await wait { view.text.text.contains("> say hello\nhello\n") }, "it must answer, it says \(view.text.text.suffix(60))")
        type("set jump 30")
        check(await wait { terminal.status.changed == 1 && view.text.text.contains("jump is 30 now") }, "a number must change")
        view.press(.older)
        check(view.input.text == "set jump 30", "the arrow brings back the line before")
        view.input.text = "spawn 3 brow"
        view.input.selectedTextRange = view.input.textRange(from: view.input.endOfDocument, to: view.input.endOfDocument)
        view.press(.tab)
        check(view.input.text == "spawn 3 brown_bear ", "Tab finishes the word, it is \(view.input.text ?? "")")
        view.input.text = ""
        type("fill 7 glass")
        check(await wait { view.text.text.contains("blocks changed") || view.text.text.contains("Look at a block") }, "and the game does it")
        // A key that is held down gets nothing onto the screen more often than anything else.
        type("a = clear; after 0.1 b"); type("b = say now; after 0.1 a"); type("a")
        let begun = CACurrentMediaTime()
        var changes = 0, before = view.text.text
        while CACurrentMediaTime() - begun < 3 {
            type("")
            view.input.text = "set gravity"
            view.press(.tab)
            if view.text.text != before { before = view.text.text; changes += 1 }
            await pause(0.02)
        }
        check((3...9).contains(changes), "the lines may change every 0.4 seconds, they did \(changes) times in 3")
        type("stop")
        type("help")
        await pause(1)
        picture(of: window, "terminal-in-play")
        view.press(.close)
        check(view.isHidden && !game.hud.isHidden && !view.input.isFirstResponder, "Close goes back to the game")
        game.setPaused(true)
        check(says("1 number changed", in: game.pauseOverlay), "the pause screen must say so")
        picture(of: window, "pause-with-a-number")
        button("Reset", in: game.pauseOverlay)?.sendActions(for: .touchUpInside)
        check(await wait { terminal.status.changed == 0 }, "and one button puts it right, also while the game is paused")
        check(!says("number changed", in: game.pauseOverlay), "and then it says nothing")
        root.showWorldMenu()
    }

    private static func home(_ r: Renderer?) -> String {
        r?.mapQuery()?.markers.first { $0.kind == 0 }.map { "\($0.x), \($0.z)" } ?? "no home"
    }

    // ---- walking and running -----------------------------------------------

    private static func speedButton(in view: UIView) -> UIButton? {
        view.subviews.lazy.compactMap { $0.accessibilityIdentifier == "speed" ? $0 as? UIButton : speedButton(in: $0) }.first
    }

    /// The button is a switch that stays as it is, and the stick only says how fast up to there (#371).
    private static func walkingAndRunning(in window: UIWindow) async {
        begin("walking and running")
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { check(false, "no worlds"); return }
        window.frame = window.screen.bounds
        root.showGame(saveDir: worlds.appendingPathComponent("Speed"), fresh: true, seed: 24)
        await pause(0.2)
        guard let game = root.currentGame, let view = game.gameView else { check(false, "no game"); return }
        func tap() { speedButton(in: game.hud)?.sendActions(for: [.touchDown, .touchUpInside]) }
        func must(_ run: Bool, _ when: String) {
            let word = speedButton(in: game.hud)?.configuration?.title ?? "nothing"
            check(word == (run ? "RUN" : "WALK"), "\(when) the button must say \(run ? "RUN" : "WALK"), it says \(word)")
            for push in [0.2, 0.5, 0.86, 1] as [Float] {
                view.setTouchMovement(strafe: 0, forward: push)
                let touch = view.makeFrameInput()
                view.setTouchMovement(strafe: 0, forward: 0)
                view.setControllerMovement(strafe: push, forward: 0)
                let pad = view.makeFrameInput()
                view.setControllerMovement(strafe: 0, forward: 0)
                check(touch.move_forward == push && pad.move_strafe == push, "\(when) a stick pushed \(push) must count as \(push)")
                check((touch.sprint != 0) == run && (pad.sprint != 0) == run,
                      "\(when) a stick pushed \(push) must \(run ? "run" : "walk")")
            }
        }
        must(false, "in a new game")
        view.setControllerMovement(strafe: 1, forward: 1)
        let corner = view.makeFrameInput()
        check(hypot(corner.move_strafe, corner.move_forward) < 1.001, "a stick in its corner must not go faster than the chosen speed")
        view.setControllerMovement(strafe: 0, forward: 0)

        tap()
        must(true, "after a tap")
        let there: [(String, () -> Void, () -> Void)] = [
            ("the backpack", game.hud.toggleInventoryFromExternalControl, game.hud.toggleInventoryFromExternalControl),
            ("a barrel", { view.setChestPanel(open: true) }, { view.setChestPanel(open: false) }),
            ("a pause", { game.setPaused(true) }, { game.setPaused(false) }),
            ("the background", { game.handleSceneWillResignActive(); game.handleSceneDidEnterBackground() },
             { game.handleSceneDidBecomeActive() }),
        ]
        for on in [true, false] {
            for (name, open, close) in there {
                open()
                check(view.makeFrameInput().sprint == 0, "nobody may run during \(name)")
                await pause(0.3)
                close()
                await pause(0.3)
                must(on, "after \(name)")
            }
            tap()
            must(!on, "after another tap")
        }

        // The left stick of a game controller is a button too.
        tap()   // walking again
        let pad = GCController.withExtendedGamepad()
        game.configure(pad)
        let press = pad.extendedGamepad?.leftThumbstickButton
        func stick(_ down: Bool) { press.map { $0.pressedChangedHandler?($0, down ? 1 : 0, down) } }
        stick(true); must(true, "after a press on the left stick")
        stick(false); must(true, "after letting it go")
        stick(true); stick(false); must(false, "after another press")
        game.setPaused(true)
        stick(true); stick(false)
        game.setPaused(false)
        must(false, "after a press during a pause")

        tap()
        root.showWorldMenu()
        root.showGame(saveDir: worlds.appendingPathComponent("Speed 2"), fresh: true, seed: 24)
        await pause(0.2)
        check(speedButton(in: root.currentGame?.hud ?? UIView())?.configuration?.title == "WALK"
              && root.currentGame?.gameView.makeFrameInput().sprint == 0, "the next game must start walking")
        root.showWorldMenu()
    }

    // ---- layouts -----------------------------------------------------------

    /// Whole, half and a third of the smallest and the largest iPad we support, an 11 inch and
    /// a 13 inch with an M chip, across and down, the narrowest windows iPadOS 27 makes (375)
    /// and the smallest one the app allows.
    private static let sizes: [CGSize] = [
        (1180, 820), (820, 1180), (590, 820), (393, 820), (410, 1180), (820, 590), (1180, 500),
        (1376, 1032), (1032, 1376), (688, 1032), (458, 1032), (516, 1376), (344, 1376), (1032, 688), (320, 480),
        (375, 746), (375, 616), (375, 542), (375, 486),
    ].map { CGSize(width: $0.0, height: $0.1) }

    /// Their size in a real window on iPadOS 27.
    private static let realWindowButtons = CGSize(width: 66, height: 43)

    private static let screens = ["worlds", "play", "wake", "message", "pack", "barrel", "pause", "together", "settings", "map", "terminal"]

    private static func layouts(in window: UIWindow) async {
        let runs = screens.map { (TouchControlSize.large, $0, CGSize?.none) }
            + [(.extraLarge, "play", nil), (.compact, "play", nil),
               (.extraLarge, "play", realWindowButtons), (.compact, "play", realWindowButtons)]
            + screens.map { (.large, $0, realWindowButtons) }
        for (touch, screen, buttons) in runs {
            do {
                windowButtons = buttons
                begin("\(screen), \(touch.title) controls\(buttons == nil ? "" : ", window buttons")")
                guard let views = await open(screen, touch, in: window) else { check(false, "it did not open"); continue }
                // One size after the other without closing it: the window changing during play.
                for size in sizes {
                    window.frame = CGRect(origin: .zero, size: size)
                    window.layoutIfNeeded()
                    if ["play", "wake", "message"].contains(screen) { refill() }   // the next frame of the game does this
                    await pause(0.05)
                    window.layoutIfNeeded()
                    for problem in problems(in: views(), window: window) {
                        check(false, "\(Int(size.width))x\(Int(size.height)): \(problem)")
                    }
                    if screen == "terminal", let over = (window.rootViewController as? BlockfallRootViewController)?.currentGame?.terminalOverlay {
                        // `fill` and `boom` happen there, so the player has to see where it is.
                        check(!over.covers(over.aim), "\(Int(size.width))x\(Int(size.height)): the crosshair is behind the panel")
                    }
                    if screen == "play" { speedPlace(at: size, touch, in: window) }
                    picture(of: window, "\(screen)-\(touch.rawValue)-\(Int(size.width))x\(Int(size.height))")
                }
                (window.rootViewController as? BlockfallRootViewController)?.presentedViewController?.dismiss(animated: false)
                await pause(0.1)
            }
        }
    }

    /// The switch is there with both words whole, near Jump, and clear of the middle where the player aims.
    private static func speedPlace(at size: CGSize, _ touch: TouchControlSize, in window: UIWindow) {
        guard let hud = (window.rootViewController as? BlockfallRootViewController)?.currentGame?.hud,
              let button = speedButton(in: hud) else { check(false, "\(Int(size.width))x\(Int(size.height)): no switch"); return }
        let frame = button.convert(button.bounds, to: window)
        let aim = CGRect(x: window.bounds.midX - 18, y: window.bounds.midY - 18, width: 36, height: 36)
        check(!frame.intersects(aim), "\(Int(size.width))x\(Int(size.height)): the switch covers the cross, \(frame)")
        button.sendActions(for: .touchUpInside)
        window.layoutIfNeeded()
        for problem in problems(in: [hud], window: window) where problem.contains("RUN") {
            check(false, "\(Int(size.width))x\(Int(size.height)): \(problem)")
        }
        picture(of: window, "running-\(touch.rawValue)-\(Int(size.width))x\(Int(size.height))")
        button.sendActions(for: .touchUpInside)
    }

    /// Hold one screen at one size, for a picture from outside: --padshow play 590x820
    private static func show(_ screen: String, size: String, in window: UIWindow) async {
        let showing = await open(screen, .large, in: window) ?? { [] }
        let parts = size.split(separator: "x").compactMap { Double($0) }
        if parts.count == 2 { window.frame = CGRect(x: 0, y: 0, width: parts[0], height: parts[1]) }
        await pause(1)
        print("PADCHECK shown \(screen) at \(window.bounds.size)")
        // Someone may be dragging the window's corner now. Look at every size it stops at.
        var last = CGRect.null
        var report = (try? String(contentsOf: .documentsDirectory.appending(path: "windows.txt"), encoding: .utf8)).map { [$0] } ?? []
        while true {
            await pause(0.5)
            guard window.bounds != last else { continue }
            last = window.bounds
            refill()
            await pause(0.3)
            let found = problems(in: showing(), window: window).map { "  FAIL (window): \($0)" }
            report += ["PADCHECK window \(screen) \(window.bounds.size) buttons \(window.windowButtons)"] + found
            // A file, as whoever drags the window can't see what the app prints.
            try? report.joined(separator: "\n").write(to: .documentsDirectory.appending(path: "windows.txt"), atomically: true, encoding: .utf8)
        }
    }

    private static func pause(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }

    /// Bring up a screen filled with long texts, and say which views on it to check.
    private static func open(_ screen: String, _ touch: TouchControlSize, in window: UIWindow) async -> (() -> [UIView])? {
        guard let root = window.rootViewController as? BlockfallRootViewController,
              let worlds = try? WorldMenuViewController.worldsDirectory() else { return nil }
        for name in ["Castle", "The very long bridge to the snowy mountains", "World 3"] {
            try? FileManager.default.createDirectory(at: worlds.appendingPathComponent(name), withIntermediateDirectories: true)
        }
        if screen == "worlds" {
            root.showWorldMenu()
            return { [root.view] }
        }
        if root.currentGame == nil {
            root.showGame(saveDir: worlds.appendingPathComponent("Castle"), fresh: true, seed: 24)
        }
        guard let game = root.currentGame, let renderer = game.renderer else { return nil }
        game.setPaused(false)
        game.gameView.isPaused = false
        for _ in 0..<400 where !renderer.isWorldReady { await pause(0.1) }
        await pause(0.4)
        game.gameView.isPaused = true   // the last frame stays, and nothing overwrites the texts below
        game.hud.setTouchControlSize(touch)
        game.hud.setChestClosed()
        renderer.together?.stop()
        var state = bf_hud_state()
        state.health = 20; state.hunger = 18
        state.inventory_open = screen == "pack" ? 1 : 0
        state.craftable_count = 6
        fill(&state.quest_title, "Light the way home")
        fill(&state.quest_objective, "Place eight torches near the village before night (3 of 8)")
        fill(&state.look_name, "Pip the Woodcutter")
        fill(&state.biome_name, "Snowy Mountains")
        let items: [UInt16] = [3, 24, 13, 73, 0, 22, 4, 0, 19]
        withUnsafeMutableBytes(of: &state.hotbar) { put(items, $0) }
        withUnsafeMutableBytes(of: &state.inventory) { put(items + items.reversed() + items + items, $0) }
        withUnsafeMutableBytes(of: &state.craftable) { put([13, 22, 24, 73, 74, 75], $0) }
        game.hud.setPlayerInfo(x: 32428, y: 104, z: 31788, facing: .pi / 4)
        refill = { [weak hud = game.hud] in hud?.update(from: state) }
        refill()
        var village = bf_village_view()
        village.present = 1; village.tier = 2
        fill(&village.want, "iron")
        game.hud.setVillage(village)
        game.hud.setPeers([])

        switch screen {
        case "play": return { [game.hud] }
        case "wake":
            fill(&state.quest_objective, "Put a torch where the gold sparks fly.")
            village.present = 3
            game.hud.setVillage(village)
            refill()
            check(!says("Tap ", in: game.hud), "no word about torches while there is a walk ahead")
            village.present = 2
            game.hud.setVillage(village)
            game.hud.setPeers([
                HUDView.PeerMarker(onScreen: true, screenPt: CGPoint(x: 300, y: 380), edgeDir: .zero, distM: 12, color: .systemYellow, label: "Torch"),
                HUDView.PeerMarker(onScreen: false, screenPt: .zero, edgeDir: CGVector(dx: 0.8, dy: 0.6), distM: 640, color: .systemYellow, label: "Village"),
            ])
            refill()
            check(says("Tap your torches", in: game.hud), "it must say which slot to tap")
            return { [game.hud] }
        case "message":
            // The longest there may be, see BF_MESSAGE_BYTES.
            fill(&state.achievement_toast, String(repeating: "You got 8 torches and more! ", count: 5).prefix(126) + "!")
            refill()
            return { [game.hud] }
        case "together":
            game.setPaused(true)
            game.showTogether()
            renderer.together?.joinAFriend()
            renderer.together?.pretendItTakesLong()   // the longest text
            return { [game.togetherOverlay] }
        case "pack": return { [game.hud.inventoryPanel] }
        case "barrel":
            var barrel = bf_chest_view()
            withUnsafeMutableBytes(of: &barrel.slots) { put(items, $0) }
            game.hud.setChestOpen(pos: bf_ivec3(), view: barrel)
            return { [game.hud.chestPanel] }
        case "terminal":
            game.openTerminal()
            renderer.terminal?.type("help")
            for _ in 0..<5 { game.gameView.draw(); await pause(0.05) }
            game.terminalOverlay.input.text = "fill 7 glass"
            return { [game.terminalOverlay] }
        case "pause":
            game.setPaused(true)
            // The longest it can say (#368).
            game.pauseOverlay.showNumbers(("The game stopped by accident, so 12 numbers are off", "Put Back", {}))
            game.pauseOverlay.showStatus("Touch controls: Extra Large")
            return { [game.pauseOverlay] }
        case "settings":
            game.showGraphicsSettings()
        default:
            game.showWorldMap()
        }
        await pause(1)   // it slides in
        return { [game.presentedViewController?.view].compactMap { $0 } }
    }

    private static func fill<T>(_ field: inout T, _ text: some StringProtocol) {
        withUnsafeMutableBytes(of: &field) { raw in
            for i in raw.indices { raw[i] = 0 }
            for (i, byte) in text.utf8.prefix(raw.count - 1).enumerated() { raw[i] = byte }
        }
    }

    private static func put(_ items: [UInt16], _ raw: UnsafeMutableRawBufferPointer) {
        let slots = raw.bindMemory(to: bf_hud_slot.self)
        for (i, item) in items.enumerated() {
            slots[i] = bf_hud_slot(item: item, count: item == 0 ? 0 : 64, durability: 0xFFFF, _pad: 0)
        }
    }

    private struct Piece { let name: String; let frame: CGRect; let scroll: UIScrollView? }

    /// Everything a player reads or touches must be in the window, clear of the rest, whole,
    /// and big enough for a finger.
    private static func problems(in roots: [UIView], window: UIWindow) -> [String] {
        var pieces: [Piece] = [], found: [String] = []
        let room = window.bounds.inset(by: window.safeAreaInsets).insetBy(dx: -0.5, dy: -0.5)
        let taken = window.windowButtons

        func walk(_ v: UIView, _ scroll: UIScrollView?) {
            guard !v.isHidden, v.alpha > 0.01 else { return }
            let frame = v.convert(v.bounds, to: window)
            if let s = v as? UIScrollView {
                if !room.contains(frame) { found.append("a list is not all in the window, \(frame)") }
                if frame.height < 56 { found.append("a list has no room, \(frame)") }
                s.subviews.forEach { walk($0, s) }
                return
            }
            var name: String?
            if let label = v as? UILabel, let text = label.text, !text.isEmpty, text != "+" {
                name = "\"\(text.prefix(24).replacingOccurrences(of: "\n", with: " "))\""
                let needs = label.sizeThatFits(CGSize(width: label.bounds.width + 1, height: 10_000))
                if needs.height > label.bounds.height + 1 || needs.width > label.bounds.width + 1, !label.adjustsFontSizeToFitWidth {
                    found.append("\(name!) is cut off, it needs \(needs) and has \(label.bounds.size)")
                }
            } else if let button = v as? UIButton {
                name = "button \"\(button.configuration?.title?.replacingOccurrences(of: "\n", with: " ") ?? "")\""
                if let title = button.titleLabel, let text = title.text, !text.isEmpty {
                    let needs = title.sizeThatFits(CGSize(width: 10_000, height: 10_000))
                    // A title may wrap, but not lose words.
                    let wrapped = title.sizeThatFits(CGSize(width: title.bounds.width, height: 10_000))
                    if needs.width > title.bounds.width + 1, wrapped.height > title.bounds.height + 1 || !text.contains(" ") {
                        found.append("\(name!) is cut off, it needs \(needs) and has \(title.bounds.size)")
                    }
                }
            } else if v is UIControl || v is VirtualJoystick || v is IPadMinimapView || v is IPadWorldMapView {
                name = String(describing: type(of: v))
            }
            guard let name else { v.subviews.forEach { walk($0, scroll) }; return }
            pieces.append(Piece(name: name, frame: frame, scroll: scroll))
            let corner = CGRect(x: 0, y: 0, width: room.minX + taken.width, height: room.minY + taken.height)
            if scroll == nil, taken != .zero, frame.intersects(corner) { found.append("\(name) is under the window's own buttons") }
            // 44 points is what a finger needs. A switch is drawn smaller by the system, so for
            // that one what answers a touch counts.
            let parts = CGFloat((v as? UISegmentedControl)?.numberOfSegments ?? 1)
            if v is UISwitch {
                let middle = CGPoint(x: v.bounds.midX, y: v.bounds.midY)
                for (dx, dy) in [(-21.5, 0), (21.5, 0), (0, -21.5), (0, 21.5)] as [(CGFloat, CGFloat)]
                where !v.point(inside: CGPoint(x: middle.x + dx, y: middle.y + dy), with: nil) {
                    found.append("\(name) does not answer a finger \(dx), \(dy) from its middle")
                }
            } else if v is UIControl || v is VirtualJoystick, min(frame.width / parts, frame.height) < 43.99 {      // 44, however it is rounded
                found.append("\(name) is too small to tap, \(frame.size)")
            }
            if v is IPadWorldMapView && frame.width < 180 { found.append("the map is too small, \(frame.size)") }
            if let scroll {
                let seen = scroll.convert(scroll.bounds, to: window)
                let sideways = scroll.alwaysBounceHorizontal
                if !sideways, frame.minX < seen.minX - 0.5 || frame.maxX > seen.maxX + 0.5 {
                    found.append("\(name) runs off the side of its list")
                }
            } else if !room.contains(frame) {
                found.append("\(name) is not in the window, \(frame)")
            }
        }
        roots.forEach { walk($0, nil) }
        if pieces.count < 3 { found.append("only \(pieces.count) things on the screen") }
        for (i, a) in pieces.enumerated() {
            for b in pieces[(i + 1)...] where a.scroll === b.scroll {
                let shared = a.frame.intersection(b.frame)
                if shared.width > 1, shared.height > 1 { found.append("\(a.name) and \(b.name) overlap") }
            }
        }
        return found
    }

    /// Into the app's own documents folder, to look at.
    private static func picture(of window: UIWindow, _ name: String) {
        guard arguments.contains("--pictures"),
              let folder = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first else { return }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let image = UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        try? image.pngData()?.write(to: folder.appendingPathComponent(name + ".png"))
    }
}

/// How long this iPad's graphics chip needs for each look, as one number to read out (#362).
/// Only a debug build started with `--padtime` does this, as from Xcode, and nothing on the
/// screen can. The looks take turns in every frame, which would flash badly, so a plain cover
/// hides them from the first frame to the last. It has a world of its own and throws it away.
@MainActor
final class LookTimer: UIViewController {
    let cover = UIView(), word = UILabel()
    let world = FileManager.default.temporaryDirectory.appendingPathComponent("look-timer-\(UUID().uuidString)")
    private(set) var slowest: Double?, frames = 0
    private let rounds: Int, wholeWorld: Bool
    private var renderer: Renderer?

    init(rounds: Int = 150, wholeWorld: Bool = true) {
        self.rounds = rounds; self.wholeWorld = wholeWorld
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        cover.frame = view.bounds
        cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cover.backgroundColor = UIColor(red: 0.16, green: 0.24, blue: 0.32, alpha: 1)
        cover.isOpaque = true
        word.frame = cover.bounds
        word.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        word.text = "Measuring"
        word.textColor = .white
        word.font = .boldSystemFont(ofSize: 34)
        word.textAlignment = .center
        word.numberOfLines = 0
        cover.addSubview(word)
        view.addSubview(cover)
        guard let device = MTLCreateSystemDefaultDevice() else { word.text = "This iPad does not support Metal."; return }
        try? FileManager.default.createDirectory(at: world, withIntermediateDirectories: true)
        let game = GameView(frame: view.bounds, device: device)
        game.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        game.colorPixelFormat = .bgra8Unorm
        game.isUserInteractionEnabled = false
        view.insertSubview(game, belowSubview: cover)
        let renderer = Renderer(view: game, device: device, saveDir: world.path, audio: nil, fresh: true, seed: 24)
        renderer.setRenderDistance(16)
        renderer.changesCalmly = false      // nobody sees it
        game.delegate = renderer
        self.renderer = renderer
        Task { await measure(renderer, game) }
    }

    private func measure(_ renderer: Renderer, _ game: GameView) async {
        // A thick forest by day, the hardest place we know, standing still.
        renderer.adjustFrame = { f in
            f.camera.time_of_day = 0.36
            f.camera.sun_dir = bf_vec3(x: cos(0.72 * .pi) * 0.6, y: -sin(0.72 * .pi) - 0.25, z: 0.90)
        }
        func stand() { bf_debug_set_camera(renderer.engine, 934.5, 13, 32768 - 383.5, 2.450, -0.02) }
        var radius: Int32 = 0, wanted: Int32 = 1, waiting: UInt32 = .max
        let start = Date()
        while wholeWorld ? (radius != wanted || waiting > 16) && Date().timeIntervalSince(start) < 180 : Date().timeIntervalSince(start) < 2 {
            stand()
            try? await Task.sleep(for: .milliseconds(100))
            _ = bf_debug_stream_status(renderer.engine, &radius, &wanted, &waiting)
        }
        game.setPaused(true)
        stand()
        let looks = Look.choices
        var ms = [[Double]](repeating: [], count: looks.count), frame = 0
        renderer.look = looks[0].look
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            renderer.frameDrawn = { [self, rounds] cmd, _ in
                let i = frame % looks.count, counts = frame >= 20 * looks.count, last = frame == (20 + rounds) * looks.count - 1
                frame += 1
                self.frames = frame
                renderer.look = looks[frame % looks.count].look
                if last { renderer.frameDrawn = nil }
                cmd.addCompletedHandler { cmd in
                    let took = (cmd.gpuEndTime - cmd.gpuStartTime) * 1000
                    DispatchQueue.main.async {
                        if counts { ms[i].append(took) }
                        if last { done.resume() }
                    }
                }
            }
        }
        game.isPaused = true
        game.delegate = nil
        renderer.shutdown()
        self.renderer = nil
        game.removeFromSuperview()
        try? FileManager.default.removeItem(at: world)
        func at(_ v: [Double], _ p: Double) -> Double { v.isEmpty ? 0 : v.sorted()[Int(Double(v.count - 1) * p)] }
        let worst = ms.map { at($0, 0.95) }.max() ?? 0
        let each = zip(looks, ms).map { String(format: "%@ %.1f", $0.name, at($1, 0.5)) }.joined(separator: "\n")
        word.text = String(format: "%.1f\n\nMilliseconds for a frame in the slowest look.\nBelow 14 is smooth.\n\n%@", worst, each)
        slowest = worst
    }
}
#endif
