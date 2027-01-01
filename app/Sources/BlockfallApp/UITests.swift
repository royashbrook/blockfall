// ============================================================================
// Blockfall — headless checks of the menus, panels and keys (#360)
// `--uitest [folder]` works the real views without ever showing a window, and
// saves pictures of them when given a folder. ci/check.sh runs it on a copy of
// the app that has its own preferences and home folder, so it can never touch
// a player's worlds or settings. It refuses to run any other way.
// ============================================================================
import AppKit
import CBlockcore
import Metal

final class UITests: NSObject {
    private var failures = 0
    private let shots: String?
    private var section = ""

    init(shots: String?) { self.shots = shots }

    func run() -> Bool {
        let home = ProcessInfo.processInfo.environment["CFFIXED_USER_HOME"] ?? ""
        let root = MenuController.worldsRoot.resolvingSymlinksInPath().path
        guard !home.isEmpty, Bundle.main.bundleIdentifier != "com.blockfall.game",
              root.hasPrefix(URL(fileURLWithPath: home).resolvingSymlinksInPath().path + "/") else {
            print("UITEST FAIL: run this through ci/check.sh, it needs its own preferences and home folder")
            return false
        }
        NSApplication.shared.setActivationPolicy(.prohibited)
        NetDiscovery.silent = true

        deletingAWorld()
        worldsInsideAWorld()
        linkedWorlds()
        theWorldList()
        if let device = MTLCreateSystemDefaultDevice() {
            GameView.movesCursor = false
            playingAWorld(device)
            firstWorld(device)
            movedWorldOpens(device)
            heldKeys(device)
            onePress(device)
            readingStopsTheClock(device)
            wholeMessages()
            theHintFits()
            theVillageBoxCoversNothing()
            whatVillagersSay()
            walkingAndRunning(device)
            pauseMenu(device)
            characterEditor(device)
            anotherApp(device)
            aDamagedWorld(device)
            leavingWithoutASave(device)
            openTwice(device)
            minimapArrow()
            loadedInTheBackground(device)
            leftAlone(device)
            hostLeftAlone(device)
            lookingForAHost()
            theTogetherCard(device)
            joiningAFriend(device)
            lettingAFriendIn(device)
        } else {
            print("SKIP: the checks that play a world (no Metal device)")
        }

        print(failures == 0 ? "UITEST OK" : "UITEST FAIL: \(failures) problem(s)")
        return failures == 0
    }

    // ---- helpers -----------------------------------------------------------

    fileprivate func begin(_ name: String) { section = name; print("uitest: \(name)") }

    fileprivate func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        if !ok { failures += 1; print("  FAIL (\(section)): \(what())") }
    }

    fileprivate func all<T: NSView>(_ type: T.Type, in v: NSView) -> [T] {
        v.subviews.flatMap { ($0 as? T).map { [$0] } ?? [] } + v.subviews.flatMap { all(type, in: $0) }
    }

    fileprivate func button(_ title: String, in v: NSView) -> NSButton? {
        all(NSButton.self, in: v).first { $0.title == title || $0.attributedTitle.string == title }
    }

    /// Lay a view out at a size and, when pictures were asked for, save one.
    fileprivate func shot(_ v: NSView, _ size: NSSize, _ name: String) {
        v.frame = NSRect(origin: .zero, size: size)
        v.layoutSubtreeIfNeeded()
        check(v.frame.size == size, "\(name) can't get as small as \(size), it became \(v.frame.size)")
        guard let shots, let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return }
        v.cacheDisplay(in: v.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?
            .write(to: URL(fileURLWithPath: shots).appendingPathComponent(name + ".png"))
    }

    /// An empty worlds folder holding these worlds, the first one played last.
    private func makeWorlds(_ names: [String]) {
        let fm = FileManager.default, root = MenuController.worldsRoot
        try? fm.removeItem(at: root)
        for (i, name) in names.enumerated() {
            let dir = root.appendingPathComponent(name)
            try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
            try? Data(name.utf8).write(to: dir.appendingPathComponent("world.meta"))   // to know it again
            try? fm.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -86_400 * Double(i + 1))],
                                  ofItemAtPath: dir.path)
        }
    }

    // ---- the menu ----------------------------------------------------------

    private func deletingAWorld() {
        begin("deleting a world")
        makeWorlds(["Castle"])
        let castle = MenuController.worldsRoot.appendingPathComponent("Castle")
        UserDefaults.standard.set(true, forKey: "skipDeleteConfirm")   // what 0.1.0 may have left behind
        let menu = MenuController()
        var asked: [NSAlert] = [], said: [String] = [], press = "Keep It", trashWorks = true
        let bin = FileManager.default.temporaryDirectory.appendingPathComponent("bf-uitest-bin-\(getpid())")
        defer { try? FileManager.default.removeItem(at: bin) }
        menu.present = { [self] alert, done in asked.append(alert); answer(alert, press, done) }
        menu.tell = { said.append($0) }
        menu.moveToTrash = {
            guard trashWorks else { throw CocoaError(.fileWriteNoPermission) }
            try FileManager.default.moveItem(at: $0, to: bin)
        }
        func delete() { button("🗑", in: menu.rootView)?.performClick(nil) }

        // Everything that is not a click on "Move to Trash" keeps the world.
        for way in ["Esc", "Return", "Keep It"] {
            press = way
            delete()
            check(FileManager.default.fileExists(atPath: castle.path), "\(way) must keep the world")
        }
        check(asked.count == 3, "it must always ask, even with the old \"don't ask again\" set")
        check(asked.first?.messageText.contains("Castle") == true, "the question must name the world")
        check(asked.first?.accessoryView == nil, "there must be no way to switch the question off")

        press = "Move to Trash"; trashWorks = false
        delete()
        check(FileManager.default.fileExists(atPath: castle.appendingPathComponent("world.meta").path),
              "a world that can't go to the Trash must stay")
        check(said.count == 1 && said[0].contains("Castle"), "it must say the world is still here")
        check(button("🗑", in: menu.rootView) != nil, "and it must stay in the list")

        trashWorks = true
        delete()
        check(!FileManager.default.fileExists(atPath: castle.path), "the world must leave the worlds folder")
        check(FileManager.default.fileExists(atPath: bin.appendingPathComponent("world.meta").path),
              "the world must be in the Trash, whole")
        check(button("🗑", in: menu.rootView) == nil, "and it must leave the list")
    }

    /// What NSAlert answers when this button is clicked, or when this key is pressed.
    private func answer(_ alert: NSAlert, _ press: String, _ done: (NSApplication.ModalResponse) -> Void) {
        alert.layout()
        var pressed = alert.buttons.first { $0.title == press }
        if let (code, text) = ["Esc": (53, "\u{1b}"), "Return": (36, "\r")][press] {
            // The real alert decides which button a key means. Only its clicks go to us.
            for b in alert.buttons { b.target = self; b.action = #selector(keyPressed(_:)) }
            keyed = nil
            if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                        windowNumber: alert.window.windowNumber, context: nil, characters: text,
                                        charactersIgnoringModifiers: text, isARepeat: false, keyCode: UInt16(code)) {
                _ = alert.window.performKeyEquivalent(with: e)
            }
            pressed = keyed
            if pressed == nil { return }   // the key means nothing here and the question stays
        }
        guard let pressed else { check(false, "no button \(press)"); return }
        done(NSApplication.ModalResponse(rawValue: pressed.tag))   // NSAlert's own numbering
    }
    private var keyed: NSButton?
    @objc private func keyPressed(_ b: NSButton) { keyed = b }

    /// Deleting `Cats` must not take `Cats/Dogs` with it, which only sits in its folder.
    private func worldsInsideAWorld() {
        begin("worlds inside a world")
        let fm = FileManager.default, root = MenuController.worldsRoot
        makeWorlds(["Cats", "Cats/Dogs", "Zoo", "Cats-Dogs", "Cats/Dogs/Fish", "Cats/.hidden"])
        UserDefaults.standard.set(0, forKey: "difficulty.Dogs")
        // Fish has no difficulty of its own. An earlier world with its new name had.
        UserDefaults.standard.removeObject(forKey: "difficulty.Fish")
        UserDefaults.standard.set(2, forKey: "difficulty.Cats-Dogs-Fish")
        // What a repaired world keeps beside its files, and another copy of the game playing Dogs.
        for name in ["Cats", "Cats/Dogs"] {
            for copy in ["map.dat.damaged-1", "world.meta.damaged-2"] {
                try? Data("BF".utf8).write(to: root.appendingPathComponent(name).appendingPathComponent(copy))
            }
        }
        let played = Darwin.open(root.appendingPathComponent("Cats/Dogs").path, O_RDONLY)
        defer { close(played) }
        check(flock(played, LOCK_EX | LOCK_NB) == 0, "control: Dogs is locked")
        let menu = MenuController()
        var question = "", said: [String] = [], binned: [String] = []
        menu.present = { [self] alert, done in
            question = alert.informativeText
            answer(alert, "Move to Trash", done)
        }
        menu.tell = { said.append($0) }
        menu.moveToTrash = { url in
            // Everything that would go: the worlds in it, by what their files say.
            let files = fm.enumerator(at: url, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
            binned += files.filter { $0.lastPathComponent == "world.meta" }.compactMap { try? String(contentsOf: $0, encoding: .utf8) }
            try fm.removeItem(at: url)
        }
        func delete(_ name: String) {
            all(NSButton.self, in: menu.rootView).first { del in
                del.title == "🗑" && all(NSTextField.self, in: del.superview!).contains { $0.stringValue == name }
            }?.performClick(nil)
        }
        /// Every world in the list: what it is called now, and which one it was.
        func listed() -> [String: String] {
            var worlds: [String: String] = [:]
            menu.onPlayWorld = { dir, name, _, _ in
                worlds[name] = (try? String(contentsOfFile: dir + "/world.meta", encoding: .utf8)) ?? "nothing"
            }
            all(NSButton.self, in: menu.rootView).filter { $0.title == "▶  Play" }.forEach { $0.performClick(nil) }
            return worlds
        }

        // They can't be moved out: nothing at all may go.
        try? fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: root.path)
        delete("Cats")
        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: root.path)
        check(binned.isEmpty, "a world inside could not move out, but these went to the Trash: \(binned)")
        check(said.count == 1 && said.first?.contains("Cats") == true, "it must say that Cats is still here")
        check(listed()["Cats"] == "Cats" && listed()["Cats/Dogs"] == "Cats/Dogs", "both must still be there, not \(listed())")

        delete("Cats")
        check(question.contains("Cats/Dogs"), "the question must say what happens to Cats/Dogs, it says: \(question)")
        check(!question.contains("damaged"), "a kept copy of a file is not a world: \(question)")
        check(binned == ["Cats"], "only Cats may go to the Trash, not \(binned.sorted())")
        let now = listed()
        check(now.values.sorted() == ["Cats-Dogs", "Cats/.hidden", "Cats/Dogs", "Cats/Dogs/Fish", "Zoo"],
              "every other world must be in the list and be itself, not \(now)")
        check(now["Zoo"] == "Zoo" && now["Cats-Dogs"] == "Cats-Dogs", "a world that was there may not be written over")
        if let dogs = now.first(where: { $0.value == "Cats/Dogs" })?.key {
            check(!dogs.contains("/"), "Cats/Dogs must be at the top now, not at \(dogs)")
            check(UserDefaults.standard.object(forKey: "difficulty." + dogs) as? Int == 0, "it must keep its difficulty")
            check(fm.fileExists(atPath: root.appendingPathComponent(dogs + "/map.dat.damaged-1").path), "and all its files")
        }
        for (name, was) in now where was.hasPrefix("Cats/") {
            check(question.contains("\"\(was)\" stays in your list as \"\(name)\"."), "\(was) is \(name) now, the question said: \(question)")
        }
        check(now["Cats-Dogs-Fish"] == "Cats/Dogs/Fish", "control: Fish got the name of the earlier world")
        check(UserDefaults.standard.object(forKey: "difficulty.Cats-Dogs-Fish") == nil, "Fish must not get the difficulty of an earlier world")

        // The first one moves out, the second one can't.
        makeWorlds(["Cats", "Cats/Dogs", "Cats/Dogs/Fish"])
        menu.refresh()
        said = []; binned = []
        try? fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: root.appendingPathComponent("Cats").path)
        delete("Cats")
        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: root.appendingPathComponent("Cats").path)
        check(binned.isEmpty, "Dogs could not move out, but these went to the Trash: \(binned)")
        check(listed() == ["Cats": "Cats", "Cats/Dogs": "Cats/Dogs", "Cats-Dogs-Fish": "Cats/Dogs/Fish"], "control: only Fish moved, \(listed())")
        check(said.first?.contains("\"Cats/Dogs/Fish\" is now called \"Cats-Dogs-Fish\".") == true, "it must say what moved already, it said \(said)")
        check(said.first?.contains("\"Cats/Dogs\" is now") == false, "and not that Dogs did, it said \(said)")
    }

    /// A world folder that is a link to somewhere else.
    private func linkedWorlds() {
        begin("a linked world")
        let fm = FileManager.default, root = MenuController.worldsRoot
        makeWorlds(["Here"])
        let away = root.deletingLastPathComponent().appendingPathComponent("elsewhere"), link = root.appendingPathComponent("Far")
        try? fm.removeItem(at: away)
        try? fm.createDirectory(at: away.appendingPathComponent("Deep"), withIntermediateDirectories: true)
        for dir in [away, away.appendingPathComponent("Deep")] { try? Data("Far".utf8).write(to: dir.appendingPathComponent("world.meta")) }
        try? fm.createSymbolicLink(at: link, withDestinationURL: away)
        try? fm.createSymbolicLink(at: root.appendingPathComponent("Round"), withDestinationURL: root)
        let menu = MenuController()
        check(names(in: menu).sorted() == ["Far", "Here"], "the linked world must be listed, the list is \(names(in: menu))")
        var question = "", gone: [URL] = []
        menu.present = { [self] alert, done in question = alert.informativeText; answer(alert, "Move to Trash", done) }
        menu.moveToTrash = { gone.append($0); try fm.removeItem(at: $0) }
        all(NSButton.self, in: menu.rootView).first { del in
            del.title == "🗑" && all(NSTextField.self, in: del.superview!).contains { $0.stringValue == "Far" }
        }?.performClick(nil)
        check(gone.map(\.path) == [link.path], "only the link may go, not \(gone.map(\.path))")
        check(question.contains("shortcut"), "the question must say it is only a shortcut, it says: \(question)")
        check(fm.fileExists(atPath: away.appendingPathComponent("world.meta").path)
              && fm.fileExists(atPath: away.appendingPathComponent("Deep/world.meta").path), "the world behind the link must stay")
        check(names(in: menu) == ["Here"], "and the link must leave the list")
        try? fm.removeItem(at: away)
    }

    private func theWorldList() {
        begin("the world list")
        makeWorlds((1...12).map { "World \($0)" })
        let menu = MenuController()
        for (w, h) in [(560, 440), (900, 600), (1280, 800)] {
            shot(menu.rootView, NSSize(width: w, height: h), "menu-\(w)x\(h)")
            guard let scroll = all(NSScrollView.self, in: menu.rootView).first,
                  let first = button("🗑", in: scroll)?.superview else { check(false, "no list"); return }
            let row = first.convert(first.bounds, to: scroll), view = scroll.bounds
            check(view.insetBy(dx: -1, dy: -1).contains(row), "the first world is not in view at \(w)x\(h)")
            check(names(in: menu).first == "World 1", "the world played last must come first")
            check(row.width > view.width - 30, "a row must be as wide as the list at \(w)x\(h)")
        }

        for (w, h) in [(560, 440), (1280, 800)] {
            button("❓ How to Play", in: menu.rootView)?.performClick(nil)
            shot(menu.rootView, NSSize(width: w, height: h), "howto-\(w)x\(h)")
            if let got = button("Got it! Let's play! 🚀", in: menu.rootView) {
                let r = got.convert(got.bounds, to: menu.rootView)
                check(menu.rootView.bounds.contains(r), "How to Play must fit at \(w)x\(h)")
                check(all(NSTextField.self, in: menu.rootView).contains { $0.stringValue == "R" }, "How to Play must list R")
            }
            button("Got it! Let's play! 🚀", in: menu.rootView)?.performClick(nil)
            button("+ New World", in: menu.rootView)?.performClick(nil)
            shot(menu.rootView, NSSize(width: w, height: h), "newworld-\(w)x\(h)")
            button("← Back", in: menu.rootView)?.performClick(nil)
        }

        // Names a folder can't have, typed into the real form.
        makeWorlds(["Old"])
        let root = MenuController.worldsRoot
        let families = String(repeating: "👨‍👩‍👧‍👦", count: 48)
        // A second "Old" becomes "Old 2". An earlier world with that name was on hard.
        UserDefaults.standard.set(2, forKey: "difficulty.Old 2")
        for typed in ["Cats/Dogs", "../../Outside", "..", ".hidden", "a:b", "/", "", "Old", "👨‍👩‍👧‍👦 house", "🏴󠁧󠁢󠁳󠁣󠁴󠁿",
                      "tab\u{7}\u{202E}bell", families] {
            var made: String?
            menu.onPlayWorld = { dir, _, _, _ in made = dir }
            all(NSTextField.self, in: menu.rootView).first { $0.placeholderString == "My World" }?.stringValue = typed
            button("🌱 Create & Play!", in: menu.rootView)?.performClick(nil)
            guard let made else { check(false, "no world was made for \"\(typed)\""); continue }
            let dir = URL(fileURLWithPath: made).standardizedFileURL
            check(dir.deletingLastPathComponent().path == root.standardizedFileURL.path,
                  "\"\(typed)\" must stay in the worlds folder, it went to \(dir.path)")
            try? Data("save".utf8).write(to: dir.appendingPathComponent("world.meta"))
            menu.refresh()
            check(names(in: menu).contains(dir.lastPathComponent), "\"\(typed)\" must be in the list")
            if ["👨‍👩‍👧‍👦 house", "🏴󠁧󠁢󠁳󠁣󠁴󠁿"].contains(typed) {
                check(dir.lastPathComponent == typed, "\(typed) became \(dir.lastPathComponent)")
            }
            check(!dir.lastPathComponent.unicodeScalars.contains { $0 == "\u{7}" || $0 == "\u{202E}" },
                  "control characters must not get into a folder name")
        }
        check(names(in: menu).count == 13, "every name must give its own world")
        check(UserDefaults.standard.object(forKey: "difficulty.Old 2") == nil, "a new world must not get the difficulty of an earlier one")

        // A world 0.1.0 made from a name with a slash sits one folder too deep.
        makeWorlds(["Plain", "Cats/Dogs"])
        menu.refresh()
        check(names(in: menu).sorted() == ["Cats/Dogs", "Plain"], "a world lost to a slash must be found again")
    }

    private func names(in menu: MenuController) -> [String] {
        all(NSButton.self, in: menu.rootView).filter { $0.title == "🗑" }.compactMap { del in
            del.superview.flatMap { all(NSTextField.self, in: $0).first { !$0.stringValue.hasPrefix("Last played") }?.stringValue }
        }
    }

    // ---- in the game -------------------------------------------------------

    /// The whole app on a new world, in a window that is never shown.
    fileprivate func startGame(saveDir: String, device: MTLDevice) -> AppDelegate {
        let app = AppDelegate()
        app.window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: true)
        app.window.isReleasedWhenClosed = false
        app.device = device
        app.startGame(saveDir: saveDir, fresh: true, seed: 24)
        return app
    }

    private func firstWorld(_ device: MTLDevice) {
        begin("the first world of a test copy")
        makeWorlds([])
        let app = AppDelegate()
        app.window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: true)
        app.window.isReleasedWhenClosed = false
        app.device = device
        app.openFirstWorld(23)
        check(app.renderer != nil, "it must open a world")
        app.quitToMenu()
        check(names(in: app.menu) == ["Look Around"], "the world must be in the list, found \(names(in: app.menu))")
        app.openFirstWorld(23)
        check(app.renderer == nil, "with a world there it must stay in the menu")
    }

    private func playingAWorld(_ device: MTLDevice) {
        begin("playing a world")
        makeWorlds(["Newer", "Older"])
        let older = MenuController.worldsRoot.appendingPathComponent("Older")
        let app = startGame(saveDir: older.path, device: device)
        try? FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -864_000)],
                                               ofItemAtPath: older.path)
        app.quitToMenu()
        check(names(in: app.menu) == ["Older", "Newer"], "a world that was just played must come first")
    }

    /// A real world inside Cats is still the same world after Cats is deleted.
    private func movedWorldOpens(_ device: MTLDevice) {
        begin("opening a world that was moved out")
        makeWorlds(["Cats"])
        let root = MenuController.worldsRoot
        let app = startGame(saveDir: root.appendingPathComponent("Cats/Dogs").path, device: device)
        func home(_ r: Renderer?) -> String {
            r?.mapQuery()?.markers.first { $0.kind == 0 }.map { "\($0.x), \($0.z)" } ?? "no home"
        }
        let before = home(app.renderer)
        app.quitToMenu()
        app.menu.present = { [self] alert, done in answer(alert, "Move to Trash", done) }
        app.menu.moveToTrash = { try FileManager.default.removeItem(at: $0) }
        all(NSButton.self, in: app.menu.rootView).first { del in
            del.title == "🗑" && all(NSTextField.self, in: del.superview!).contains { $0.stringValue == "Cats" }
        }?.performClick(nil)
        guard let left = names(in: app.menu).first, names(in: app.menu).count == 1 else {
            check(false, "one world must be left, not \(names(in: app.menu))"); return
        }
        let again = Renderer(view: GameView(frame: NSRect(x: 0, y: 0, width: 640, height: 400), device: device),
                             device: device, saveDir: root.appendingPathComponent(left).path, audio: app.audio,
                             fresh: false, seed: 0)
        check(again.loadFailure == nil, "\(left) must open: \(again.loadFailure ?? "")")
        check(home(again) == before && before != "no home", "it must be the same world, home was \(before) and is \(home(again))")
        again.shutdown()
    }

    /// A key or modifier event, sent to whatever has the keyboard in the app's window.
    fileprivate func send(_ type: NSEvent.EventType, _ code: UInt16, _ flags: NSEvent.ModifierFlags = [],
                      again: Bool = false, to app: AppDelegate) {
        guard let e = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags, timestamp: 0,
                                       windowNumber: app.window.windowNumber, context: nil, characters: "",
                                       charactersIgnoringModifiers: "", isARepeat: again, keyCode: code),
              let target = app.window.firstResponder else { check(false, "no event or nobody to send it to"); return }
        switch type {
        case .keyDown: target.keyDown(with: e)
        case .keyUp: target.keyUp(with: e)
        default: target.flagsChanged(with: e)
        }
    }

    fileprivate let W: UInt16 = 13, E: UInt16 = 14, M: UInt16 = 46, L: UInt16 = 37, esc: UInt16 = 53, shift: UInt16 = 56

    /// A game that is past its loading screen.
    fileprivate func newGame(_ device: MTLDevice) -> AppDelegate {
        makeWorlds(["Test"])
        let app = startGame(saveDir: MenuController.worldsRoot.appendingPathComponent("Test").path, device: device)
        app.loadingOverlay?.removeFromSuperview()
        app.loadingOverlay = nil
        return app
    }

    private func heldKeys(_ device: MTLDevice) {
        begin("held keys")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView else { check(false, "no game"); return }
        func moving() -> Bool {
            let i = game.makeFrameInput()
            return i.move_forward != 0 || i.sneak != 0
        }
        // Walk and sneak into each panel, let the keys go while it is up, and come back.
        let panels: [(String, () -> Void, () -> Void)] = [
            ("the map", { self.send(.keyDown, self.M, to: app) }, { self.send(.keyDown, self.esc, to: app) }),
            ("the trade panel", { app.openTrade(npcId: 4) }, { app.tradeOverlay?.onClose?() }),
            // The Guide is a window of its own. All the game sees of it is that its window
            // no longer has the keyboard.
            ("the Guide", { NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: app.window) }, {}),
            ("the pause menu", { self.send(.keyDown, self.esc, to: app) }, { self.send(.keyDown, self.esc, to: app) }),
            ("the backpack", { self.send(.keyDown, self.E, to: app) }, { self.send(.keyDown, self.E, to: app) }),
            ("the quest log", { self.send(.keyDown, self.L, to: app) }, { self.send(.keyDown, self.L, to: app) }),
            ("a barrel", { game.setChestPanel(open: true) }, { game.setChestPanel(open: false) }),
        ]
        for (name, open, close) in panels {
            game.grabMouse()
            send(.keyDown, W, to: app)
            send(.flagsChanged, shift, .shift, to: app)
            check(moving(), "W and Shift must move the player before \(name)")
            _ = game.drainActions()
            open()
            check(!moving(), "still moving after \(name) opened")
            check(game.drainActions().contains { $0.kind == BF_ACT_MINE_STOP }, "still mining after \(name) opened")
            close()
            check(!moving(), "still moving after \(name) closed, with the keys let go")
        }
        check(app.mapOverlay == nil && app.tradeOverlay == nil && app.pauseOverlay == nil, "every panel must be closed again")

        // No keyUp comes while Command is down.
        send(.keyDown, W, to: app)
        send(.flagsChanged, 55, .command, to: app)
        send(.flagsChanged, 55, to: app)
        check(!moving(), "still moving after W was let go under Command")
    }

    private func onePress(_ device: MTLDevice) {
        begin("one press, one action")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView else { check(false, "no game"); return }
        var hosted = 0, joined = 0
        game.onHost = { hosted += 1 }
        game.onJoin = { joined += 1 }
        func ran() -> Bool { game.makeFrameInput().sprint != 0 }
        /// How often a key acts: actions for the engine, games hosted and joined, panels, walk or run.
        func acts(_ code: UInt16, _ flags: NSEvent.ModifierFlags = [], held: Bool) -> Int {
            _ = game.drainActions(); hosted = 0; joined = 0
            let before = ran()
            send(.keyDown, code, flags, again: held, to: app)
            let panel = app.mapOverlay != nil || app.pauseOverlay != nil
            app.mapOverlay?.onClose?()
            if app.pauseOverlay != nil { send(.keyDown, esc, to: app) }
            return game.drainActions().filter { $0.kind != BF_ACT_MINE_STOP }.count + hosted + joined
                + (ran() == before ? 0 : 1)
                + (panel ? 1 : 0) + (game.consumeScreenshotRequest() ? 1 : 0)
        }
        let keys: [(String, UInt16)] = [("C", 8), ("H", 4), ("J", 38), ("Q", 12), ("T", 17), ("M", 46),
                                        ("Esc", 53), ("backslash", 42), ("R", 15), ("E", 14), ("E", 14), ("1", 18)]
        for (name, code) in keys {
            check(acts(code, held: false) == 1, "\(name) must act once when it is pressed")
            check(acts(code, held: true) == 0, "\(name) must not act again while it is held")
            check(acts(code, .command, held: false) == 0, "\(name) must not act with Command")
        }
        send(.keyDown, M, to: app)
        send(.keyDown, M, again: true, to: app)
        check(app.mapOverlay != nil, "holding M must not close the map again")
        app.mapOverlay?.onClose?()
        app.openTrade(npcId: 4)
        send(.keyDown, esc, again: true, to: app)
        check(app.tradeOverlay != nil, "an Esc held from before must not close the trade panel")
        app.tradeOverlay?.onClose?()
    }

    /// #364: whoever is alone may take their time to read.
    private func readingStopsTheClock(_ device: MTLDevice) {
        begin("reading stops the clock")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView, let renderer = app.renderer else { check(false, "no game"); return }
        let panels: [(String, () -> Void, () -> Void)] = [
            ("the backpack", { self.send(.keyDown, self.E, to: app) }, { self.send(.keyDown, self.E, to: app) }),
            ("the quest log", { self.send(.keyDown, self.L, to: app) }, { self.send(.keyDown, self.L, to: app) }),
            ("a barrel", { game.setChestPanel(open: true) }, { game.setChestPanel(open: false) }),
            ("a villager", { renderer.onDialogue?(3) }, { app.dialogue.close() }),
            ("the trade panel", { app.openTrade(npcId: 4) }, { app.tradeOverlay?.onClose?() }),
        ]
        for (name, open, close) in panels {
            check(!renderer.worldWaits, "the clock must run before \(name)")
            open()
            check(renderer.worldWaits, "the clock must wait while the player reads \(name)")
            close()
        }
        check(!renderer.worldWaits, "and run again after the last one")
    }

    /// #364: the longest message there may be is on the screen whole, at every text size.
    private func wholeMessages() {
        begin("whole messages")
        for (w, h, scale) in [(1280, 800, 1.0), (900, 600, 1.0), (1280, 800, 2.0)] as [(CGFloat, CGFloat, CGFloat)] {
            /// How much of the picture a message of so many letters fills.
            func ink(_ letters: Int) -> Int {
                let hud = HUDView(frame: NSRect(x: 0, y: 0, width: w, height: h))
                hud.hudScale = scale
                var state = bf_hud_state()
                state.health = 20
                withUnsafeMutableBytes(of: &state.achievement_toast) { raw in
                    check(raw.count == Int(BF_MESSAGE_BYTES), "control: the room in the engine")
                    for i in 0..<letters { raw[i] = i % 6 == 5 ? 32 : 77 }   // MMMMM MMMMM
                }
                hud.update(from: state)
                if letters > 100 { shot(hud, NSSize(width: w, height: h), "message-\(Int(w))-\(Int(scale))") }
                guard let rep = hud.bitmapImageRepForCachingDisplay(in: hud.bounds) else { return 0 }
                hud.cacheDisplay(in: hud.bounds, to: rep)
                var gold = 0
                let step = 2
                for y in stride(from: 0, to: rep.pixelsHigh / 2, by: step) {
                    for x in stride(from: 0, to: rep.pixelsWide, by: step) {
                        guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                        if c.alphaComponent > 0.9, c.redComponent > 0.9, c.greenComponent > 0.7, c.blueComponent < 0.5 { gold += 1 }
                    }
                }
                return gold
            }
            let short = ink(30), long = ink(Int(BF_MESSAGE_BYTES) - 1)
            // Four times the letters. The frame around them is gold too, so a little less.
            check(short > 100 && Double(long) > Double(short) * 2.8, "\(Int(w)), text \(scale): \(long) dots for 127 letters, \(short) for 30")
        }
    }

    /// #364: how to put down a torch is there where one goes, and not on the way to the next village.
    private func theHintFits() {
        begin("the hint fits")
        let hud = HUDView(frame: NSRect(x: 0, y: 0, width: 900, height: 600))
        var state = bf_hud_state(), village = bf_village_view()
        state.hotbar.1 = bf_hud_slot(item: 24, count: 8, durability: 0xFFFF, _pad: 0)
        for (present, slot, step) in [(2, 1, TorchStep.place), (2, 0, .hold(slot: 1)), (3, 1, nil), (1, 1, nil)] as [(UInt8, UInt8, TorchStep?)] {
            village.present = present
            state.selected_slot = slot
            hud.setVillage(village)
            hud.update(from: state)
            check(hud.torchStep == step, "\(present), slot \(slot): \(String(describing: hud.torchStep))")
        }
    }

    /// #364: with the village box on the screen there is as much to see of the hearts, the bubbles,
    /// the name of what is in hand and the name of what one looks at as without it.
    private func theVillageBoxCoversNothing() {
        begin("the village box")
        for (w, h, scale) in [(1200, 750, 1.0), (1280, 800, 1.0), (900, 600, 1.0), (1280, 800, 1.5), (1280, 800, 2.0)] as [(CGFloat, CGFloat, CGFloat)] {
            func drawn(_ present: UInt8) -> NSBitmapImageRep? {
                let hud = HUDView(frame: NSRect(x: 0, y: 0, width: w, height: h))
                hud.hudScale = scale
                var state = bf_hud_state(), village = bf_village_view()
                state.mode = BF_MODE_SURVIVAL
                state.health = 20
                state.oxygen = 0.9
                state.hotbar.0 = bf_hud_slot(item: 24, count: 8, durability: 0xFFFF, _pad: 0)
                withUnsafeMutableBytes(of: &state.look_name) { raw in for (i, c) in "Pip the Woodcutter".utf8.enumerated() { raw[i] = c } }
                village.present = present
                village.wood_total = 64
                withUnsafeMutableBytes(of: &village.want) { raw in for (i, c) in "wood".utf8.enumerated() { raw[i] = c } }
                hud.setVillage(village)
                hud.update(from: state)
                guard let rep = hud.bitmapImageRepForCachingDisplay(in: hud.bounds) else { return nil }
                hud.cacheDisplay(in: hud.bounds, to: rep)
                if present == 1 { shot(hud, NSSize(width: w, height: h), "village-box-\(Int(w))-\(scale)") }
                return rep
            }
            guard let with = drawn(1), let without = drawn(0) else { check(false, "no picture"); continue }
            let dots = CGFloat(with.pixelsWide) / w
            /// Is this part, counted from the bottom like the view, the same in both?
            func same(_ area: NSRect) -> Bool {
                for y in stride(from: area.minY, to: area.maxY, by: 2) {
                    for x in stride(from: area.minX, to: area.maxX, by: 2) {
                        let (px, py) = (Int(x * dots), Int((h - 1 - y) * dots))
                        if with.colorAt(x: px, y: py) != without.colorAt(x: px, y: py) { return false }
                    }
                }
                return true
            }
            let name = "\(Int(w)), text \(scale)"
            check(same(NSRect(x: w / 2 - 240 * scale, y: 24, width: 480 * scale, height: (48 + 34 + 34) * scale)), "\(name): it covers the hearts or the name above the bar")
            check(same(NSRect(x: w / 2 - 90 * scale, y: h / 2 - 30 * scale, width: 180 * scale, height: 50 * scale)), "\(name): it covers the crosshair or the name under it")
            check(!same(NSRect(x: 0, y: 0, width: w, height: h)), "\(name): control: the box is there")
        }
    }

    /// #364: nobody asks for what is done, and each stage of a quest has its own words.
    private func whatVillagersSay() {
        begin("what villagers say")
        var words = Dialogue()
        words.load()
        check(words.npcs.count == 6, "six villagers, not \(words.npcs.count)")
        guard let lena = words.npc(3), let finn = words.npc(4), let root = words.node(words.start(lena), of: lena),
              let soup = lena.nodes.first(where: { $0.gives_quest == 102 }) else { check(false, "nobody there"); return }
        func asks() -> Bool { words.choices(root, of: lena).contains { $0.target == soup.id } }
        var said: [String] = []
        for state in 0...2 {
            words.questState = { $0 == 102 ? state : 0 }
            check(asks(), "the soup must be there to talk about in state \(state)")
            said.append(words.text(soup))
        }
        check(Set(said).count == 3, "asking, waiting and thanking must be different: \(said)")
        words.questState = { $0 == 102 ? 3 : 0 }
        check(!asks(), "nobody may ask for soup again once it is done")
        words.villageTier = { 0 }
        let before = words.start(finn)
        words.villageTier = { 1 }
        check(words.start(finn) != before, "the woodcutter may not ask for logs when the wall is built")
    }

    /// R switches between walking and running and stays, Ctrl runs while it is held (#371).
    private func walkingAndRunning(_ device: MTLDevice) {
        begin("walking and running")
        let R: UInt16 = 15, ctrl: UInt16 = 59
        let app = newGame(device)
        guard let game = app.gameView, let hud = app.hud else { check(false, "no game"); return }
        func runs() -> Bool {
            send(.keyDown, W, to: app)
            defer { send(.keyUp, W, to: app) }
            let i = game.makeFrameInput()
            check(i.move_forward == 1, "W must walk")
            return i.sprint != 0
        }
        /// The part of the screen under the top edge, where short notes go.
        func notes() -> Data? {
            hud.layoutSubtreeIfNeeded()
            let area = NSRect(x: hud.bounds.midX - 150, y: hud.bounds.maxY - 170, width: 300, height: 70)
            guard let rep = hud.bitmapImageRepForCachingDisplay(in: area) else { return nil }
            hud.cacheDisplay(in: area, to: rep)
            return rep.representation(using: .png, properties: [:])
        }
        game.grabMouse()
        check(!runs(), "a new game must start walking")

        // Ctrl, as long as it is held.
        send(.flagsChanged, ctrl, .control, to: app)
        check(runs(), "Ctrl must run")
        send(.flagsChanged, ctrl, to: app)
        check(!runs(), "and only while it is held")

        let quiet = notes()
        send(.keyDown, R, to: app); send(.keyUp, R, to: app)
        check(runs(), "R must run, also after it is let go")
        let running = notes()
        check(running != quiet, "the screen must say so")
        shot(hud, hud.bounds.size, "running")
        send(.flagsChanged, ctrl, .control, to: app)
        check(runs(), "Ctrl must not slow a runner down")
        send(.flagsChanged, ctrl, to: app)
        check(runs(), "and letting it go must not either")
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 2.2))
        check(notes() == quiet, "what it said must go away again")

        let panels: [(String, () -> Void, () -> Void)] = [
            ("the map", { self.send(.keyDown, self.M, to: app) }, { self.send(.keyDown, self.esc, to: app) }),
            ("the trade panel", { app.openTrade(npcId: 4) }, { app.tradeOverlay?.onClose?() }),
            ("the pause menu", { self.send(.keyDown, self.esc, to: app) }, { self.send(.keyDown, self.esc, to: app) }),
            ("the backpack", { self.send(.keyDown, self.E, to: app) }, { self.send(.keyDown, self.E, to: app) }),
            ("the quest log", { self.send(.keyDown, self.L, to: app) }, { self.send(.keyDown, self.L, to: app) }),
            ("a barrel", { game.setChestPanel(open: true) }, { game.setChestPanel(open: false) }),
            ("another app", { app.applicationWillResignActive(Notification(name: NSApplication.willResignActiveNotification)) },
             { self.send(.keyDown, self.esc, to: app) }),
        ]
        for on in [true, false] {
            for (name, open, close) in panels {
                open()
                close()
                check(runs() == on, "after \(name) it must still \(on ? "run" : "walk")")
            }
            send(.keyDown, esc, to: app)
            send(.keyDown, R, to: app)
            send(.keyDown, esc, to: app)
            check(runs() == on, "R must do nothing under the pause menu")
            send(.keyDown, R, to: app)
            check(runs() == !on, "R must switch back")
            check((notes() == running) == !on, "the note must say which one it is now")
        }
        check(runs(), "control: running at the end")
        app.quitToMenu()
        let next = newGame(device)
        check(next.gameView?.makeFrameInput().sprint == 0, "the next game must start walking")
        next.quitToMenu()
    }

    // ---- the pause menu ----------------------------------------------------

    /// The WCAG contrast between the most common colour in a picture and the one furthest from it.
    private func contrast(in rep: NSBitmapImageRep, _ area: NSRect) -> Double {
        var count: [UInt32: Int] = [:]
        for y in Int(area.minY)..<Int(area.maxY) {
            for x in Int(area.minX)..<Int(area.maxX) {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                let rgb = [c.redComponent, c.greenComponent, c.blueComponent].map { UInt32(($0 * 255).rounded()) }
                count[rgb[0] << 16 | rgb[1] << 8 | rgb[2], default: 0] += 1
            }
        }
        func luminance(_ rgb: UInt32) -> Double {
            let l = [16, 8, 0].map { shift -> Double in
                let v = Double((rgb >> UInt32(shift)) & 255) / 255
                return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
        }
        guard let back = count.max(by: { $0.value < $1.value })?.key else { return 0 }
        let b = luminance(back)
        return count.keys.map { (max(luminance($0), b) + 0.05) / (min(luminance($0), b) + 0.05) }.max() ?? 0
    }

    private func pauseMenu(_ device: MTLDevice) {
        begin("the pause menu")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let root = app.window.contentView else { check(false, "no game"); return }
        send(.keyDown, esc, to: app)
        for (look, text) in [(NSAppearance.Name.aqua, 1.0), (.darkAqua, 1.0), (.aqua, 2.0)] {
            root.appearance = NSAppearance(named: look)
            app.hud?.hudScale = text
            for size in [NSSize(width: 1280, height: 800), NSSize(width: 560, height: 440)] {
                let name = "pause-\(Int(size.width))-\(look == .aqua ? "light" : "dark")\(text > 1 ? "-big" : "")"
                shot(root, size, name)
                // The app lays the menu out again after a resize.
                send(.keyDown, esc, to: app); send(.keyDown, esc, to: app)
                shot(root, size, name)
                guard let menu = app.pauseOverlay else { check(false, "no pause menu"); return }
                // At the small size the options scroll, so bring each one into view.
                for chosen in ["Easy", "Normal", "Hard"] {
                    guard let b = all(NSButton.self, in: menu).first(where: { $0.title.hasSuffix(chosen) }) else {
                        check(false, "no \(chosen) button"); continue
                    }
                    b.performClick(nil)
                    check(app.renderer?.difficulty == Int32(b.tag), "\(chosen) must set the difficulty")
                    for level in ["Easy", "Normal", "Hard"] { readable(level, in: menu, "\(name), \(chosen) chosen") }
                }
                for choice in Look.choices {
                    all(NSButton.self, in: menu).first { $0.title.hasSuffix(choice.name) }?.performClick(nil)
                    check(app.renderer.map { Look.id(of: $0.look) } == choice.id, "\(choice.name) must change the look at once")
                    check(UserDefaults.standard.string(forKey: Look.key) == choice.id, "\(choice.name) must be remembered")
                }
                for choice in Look.choices { readable(choice.name, in: menu, name) }
                for box in ["Show HUD", "VSync", "Music"] { readable(box, in: menu, name) }
                // Whoever made the text too big must be able to make it smaller again.
                for slider in all(NSSlider.self, in: menu) {
                    guard let page = slider.enclosingScrollView?.contentView else { continue }
                    let r = slider.convert(slider.bounds, to: page)
                    check(r.minX >= 0 && r.maxX <= page.bounds.width + 1, "a slider runs off the menu, it ends at \(Int(r.maxX)) of \(Int(page.bounds.width)) (\(name))")
                }
            }
        }
        ownPack(app, root)
        // Somebody clicks through the looks quickly: the menu stays aside until they stop.
        var shown: CGFloat = 0
        for _ in 0..<8 {
            app.stepAside()
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.25))
            shown = max(shown, app.pauseOverlay?.alphaValue ?? 1)
        }
        check(shown < 0.2, "the menu must not flash between quick clicks, it came back to \(shown)")
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 2.5))
        check(app.pauseOverlay?.alphaValue == 1, "the menu must come back after the last click")
    }

    /// "Make My Own" in the menu (#369): the copy has a button and is on, and a mistake in it is told there.
    private func ownPack(_ app: AppDelegate, _ root: NSView) {
        guard ProcessInfo.processInfo.environment["BF_OWN_PACKS"] != nil else { check(false, "the menu test needs BF_OWN_PACKS, so that it never touches anybody's packs"); return }
        shot(root, NSSize(width: 1280, height: 800), "pause-own-pack")
        app.makePack(from: Packs.of(app.renderer?.look), named: "Alex's World")
        func until(_ done: () -> Bool) -> Bool {
            let end = Date(timeIntervalSinceNow: 240)       // reading pictures takes its time in a debug build
            while !done(), Date() < end {
                autoreleasepool { if let game = app.gameView { app.renderer?.draw(in: game) } }        // nobody asks a hidden window to draw
                RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
            }
            return done()
        }
        func button() -> NSButton? { app.pauseOverlay.flatMap { all(NSButton.self, in: $0).first { $0.title.hasSuffix("Alex's World") } } }
        check(until { button() != nil }, "a pack of one's own must have a button")
        check(Packs.of(app.renderer?.look).info.name == "Alex's World", "the copy must be on")
        guard let menu = app.pauseOverlay, let mine = Packs.all.last, mine.isOwn else { check(false, "no pack"); return }
        for title in ["Alex's World", "Make My Own…", "Show My Packs"] { readable(title, in: menu, "with a pack of one's own") }
        try? Data("bounce: boing\n".utf8).write(to: mine.folder.url.appendingPathComponent("movement.txt"))
        func note() -> NSTextField? { all(NSTextField.self, in: menu).first { !$0.isHidden && $0.stringValue.contains("movement.txt, line 1") } }
        check(until { note() != nil }, "the menu must say what is wrong and in which line, it knows \((Packs.problems[mine.id] ?? []).map(\.text))")
        menu.layoutSubtreeIfNeeded()
        if let n = note() { let r = n.convert(n.bounds, to: menu); check(r.width > 40 && r.minX >= 0 && r.maxX <= menu.bounds.width, "the note runs off the menu: \(r) in \(menu.bounds)") }
        shot(root, NSSize(width: 1280, height: 800), "pause-own-pack-mistake")
        try? FileManager.default.removeItem(at: mine.folder.url)
        Packs.lookAgain()
        app.renderer?.look = Look.saved()
        app.rebuildPauseOverlayDeferred()
        check(until { button() == nil }, "a pack that was thrown away must leave the menu")
    }

    fileprivate func readable(_ title: String, in menu: NSView, _ place: String) {
        guard let b = all(NSButton.self, in: menu).first(where: { $0.title.hasSuffix(title) }) else {
            check(false, "no \(title) button"); return
        }
        b.scrollToVisible(b.bounds)
        menu.layoutSubtreeIfNeeded()
        // The whole menu is drawn, so what is behind the button counts.
        guard let rep = menu.bitmapImageRepForCachingDisplay(in: menu.bounds) else { return }
        menu.cacheDisplay(in: menu.bounds, to: rep)
        let scale = CGFloat(rep.pixelsWide) / menu.bounds.width
        var r = b.convert(b.bounds, to: menu)
        if !menu.isFlipped { r.origin.y = menu.bounds.height - r.maxY }
        check(r.minX >= 0 && r.maxX <= menu.bounds.width, "\(title) runs off the menu (\(place))")
        // The words only: a check box has its box on the left, a button its rounded edge.
        let words = NSRect(x: r.minX + 20, y: r.minY + 5, width: r.width - 28, height: r.height - 10)
        let ratio = contrast(in: rep, words.applying(CGAffineTransform(scaleX: scale, y: scale)))
        check(ratio >= 4.5, "\(title) has a contrast of only \(String(format: "%.1f", ratio)) (\(place))")
    }

    private func characterEditor(_ device: MTLDevice) {
        begin("the character editor")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let root = app.window.contentView else { check(false, "no game"); return }
        func open() {
            button("Customize Character", in: root)?.performClick(nil)
            check(app.charEditorOverlay != nil, "the editor must open")
        }
        func press(_ title: String) { app.charEditorOverlay.flatMap { button(title, in: $0) }?.performClick(nil) }
        send(.keyDown, esc, to: app)
        open()
        for size in [NSSize(width: 1280, height: 800), NSSize(width: 700, height: 500), NSSize(width: 560, height: 440)] {
            shot(root, size, "character-\(Int(size.width))")
            app.rebuildPauseOverlayDeferred()   // what a resize does
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
            for title in ["Randomize", "Save", "Cancel"] {
                guard let editor = app.charEditorOverlay, let b = button(title, in: editor) else {
                    check(false, "no \(title) button"); continue
                }
                let middle = b.convert(NSPoint(x: b.bounds.midX, y: b.bounds.midY), to: root.superview)
                check(root.bounds.contains(b.convert(b.bounds, to: root)) && root.hitTest(middle) === b,
                      "\(title) can't be clicked at \(Int(size.width))x\(Int(size.height))")
            }
        }
        let before = CharacterAppearance.load()
        press("Randomize")
        send(.keyDown, esc, to: app)
        check(app.charEditorOverlay == nil, "Esc must leave the editor")
        check(app.pauseOverlay != nil && app.gameView?.worldIsPaused == true, "the game must stay paused after Esc")
        check(CharacterAppearance.load() == before, "Esc must not keep the new look")
        open()
        press("Randomize"); press("Randomize")
        press("Save")
        check(app.charEditorOverlay == nil && app.pauseOverlay != nil, "Save must go back to the pause menu")
        check(CharacterAppearance.load() != before, "Save must keep the new look")
    }

    private func openTwice(_ device: MTLDevice) {
        begin("one world in two copies of the game")
        let first = newGame(device), world = MenuController.worldsRoot.appendingPathComponent("Test")
        let second = AppDelegate()
        second.window = first.window
        second.device = device
        for fresh in [false, true] {
            var said: [(title: String, text: String)] = []
            second.tell = { said.append(($0, $1)) }
            second.startGame(saveDir: world.path, fresh: fresh)
            check(second.renderer == nil, "the second one must stay out")
            check(said.count == 1 && said[0].title == Renderer.loadFailureTitle && said[0].text.contains("already open"),
                  "it must say the world is open already, it said \(said)")
        }
        first.quitToMenu()
        second.startGame(saveDir: world.path)
        check(second.renderer != nil, "it must open when the first one is gone")
        second.quitToMenu()
    }

    private func leavingWithoutASave(_ device: MTLDevice) {
        begin("leaving when the world can't be saved")
        let world = MenuController.worldsRoot.appendingPathComponent("Test")
        func writable(_ yes: Bool) {
            try? FileManager.default.setAttributes([.posixPermissions: yes ? 0o755 : 0o555], ofItemAtPath: world.path)
        }
        let ways: [(String, (AppDelegate) -> Void)] = [
            ("to the menu", { $0.quitToMenu() }),
            ("quitting", {
                self.check($0.applicationShouldTerminate(NSApp) == .terminateNow, "the app must quit in the end")
                $0.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification))
            }),
        ]
        for (name, leave) in ways {
            var asked: [String] = []
            // The third try works.
            var app = newGame(device)
            app.askToSaveAgain = { [unowned app] why in
                asked.append(why)
                self.check(app.gameView?.worldIsPaused == true, "the game must wait for the answer (\(name))")
                if asked.count == 2 { writable(true) }
                return true
            }
            writable(false)
            leave(app)
            check(asked.count == 2, "it must ask until the world is saved, it asked \(asked.count) times (\(name))")
            check(asked.first?.contains("since the last save is lost") == true, "it must say what is at stake (\(name))")
            // Leave anyway.
            asked = []
            app = newGame(device)
            app.askToSaveAgain = { asked.append($0); return false }
            writable(false)
            leave(app)
            writable(true)
            check(asked.count == 1, "it must ask once and then go, it asked \(asked.count) times (\(name))")
            // And no question when all is well.
            asked = []
            app = newGame(device)
            app.askToSaveAgain = { asked.append($0); return false }
            leave(app)
            check(asked.isEmpty, "a world that was saved needs no question (\(name))")
        }
    }

    private func aDamagedWorld(_ device: MTLDevice) {
        begin("a damaged world")
        let app = newGame(device)
        var said: [(title: String, text: String)] = []
        app.tell = { said.append(($0, $1)) }
        let world = MenuController.worldsRoot.appendingPathComponent("Test")
        func openAgain(cutting file: String) {
            app.quitToMenu()
            try? Data("BF".utf8).write(to: world.appendingPathComponent(file))
            said = []
            app.startGame(saveDir: world.path)
        }
        openAgain(cutting: "map.dat")
        check(app.renderer != nil, "a world with a damaged map must open")
        check(said.count == 1 && said[0].title == Renderer.lostTitle, "it must say so once, it said \(said)")
        check(said.first?.text.contains("• your map\n") == true, "it must say what is missing, it said \(said)")
        app.quitToMenu()
        check(names(in: app.menu) == ["Test"], "the kept file must not look like a world, the list is \(names(in: app.menu))")
        said = []
        app.startGame(saveDir: world.path)
        check(app.renderer != nil && said.isEmpty, "after a save there is nothing more to say, it said \(said)")
        openAgain(cutting: "world.meta")
        check(app.renderer == nil && said.first?.title == Renderer.loadFailureTitle, "without world.meta it must not open, it said \(said)")
    }

    private func anotherApp(_ device: MTLDevice) {
        begin("switching to another app")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let game = app.gameView, let root = app.window.contentView else { check(false, "no game"); return }
        func leave() { app.applicationWillResignActive(Notification(name: NSApplication.willResignActiveNotification)) }
        app.dialogue.load()
        // From play and from everything that can be open over it.
        let from: [(String, () -> Void)] = [
            ("play", {}),
            ("a chat", { app.dialogue.show(npcId: 4, in: root) }),
            ("the trade panel", { app.openTrade(npcId: 4) }),
            ("the backpack", { self.send(.keyDown, self.E, to: app) }),
            ("a barrel", { game.setChestPanel(open: true) }),
        ]
        for (name, open) in from {
            game.grabMouse()
            open()
            check(name != "a chat" || app.dialogue.isOpen, "the chat must open")
            app.withOthers = { true }
            leave()
            check(!game.worldIsPaused && app.pauseOverlay == nil, "a game with others must go on (from \(name))")
            app.withOthers = { false }
            leave()
            check(game.worldIsPaused && app.pauseOverlay != nil, "the game must pause and show the menu (from \(name))")
            check(!game.isCaptured, "the pointer must be free (from \(name))")
            check(!app.dialogue.isOpen && app.tradeOverlay == nil, "nothing may be left under the menu (from \(name))")
            leave()
            check(root.subviews.filter { $0 === app.pauseOverlay }.count == 1 && app.pauseOverlay != nil, "leaving twice must keep one menu")
            send(.keyDown, esc, to: app)
            check(!game.worldIsPaused && app.pauseOverlay == nil, "one Esc must go on playing (from \(name))")
            check(game.isCaptured == !["the backpack", "a barrel"].contains(name),
                  "the pointer must be caught for play, and free for an open panel (from \(name))")
            // Close what is still open.
            if name == "the backpack" { send(.keyDown, E, to: app) }
            game.setChestPanel(open: false)
        }
        send(.keyDown, M, to: app)
        leave()
        check(app.mapOverlay != nil && app.pauseOverlay == nil, "the map already pauses, it stays as it is")
        app.mapOverlay?.onClose?()
    }

    /// The minimap has north up, so the arrow points up when the player looks north.
    private func minimapArrow() {
        begin("the minimap arrow")
        for (name, x, z) in [("north", 0, -1), ("east", 1, 0), ("south", 0, 1), ("west", -1, 0)] as [(String, Float, Float)] {
            let map = MinimapView(frame: NSRect(x: 0, y: 0, width: 176, height: 176))
            map.debugPreview(markers: [], playerX: 0, playerZ: 0, facing: atan2(x, z), period: 32768)
            guard let rep = map.bitmapImageRepForCachingDisplay(in: map.bounds) else { continue }
            map.cacheDisplay(in: map.bounds, to: rep)
            let scale = CGFloat(rep.pixelsWide) / 176
            /// How bright it is this far ahead of the middle. Pictures count down, as z does.
            func bright(_ ahead: CGFloat) -> CGFloat {
                rep.colorAt(x: Int((88 + CGFloat(x) * ahead) * scale), y: Int((88 + CGFloat(z) * ahead) * scale))?
                    .usingColorSpace(.sRGB)?.brightnessComponent ?? 0
            }
            // White from the middle to near the tip, and a notch behind.
            check(bright(4) > 0.9 && bright(-6) < 0.6, "looking \(name), the arrow must point \(name): \(bright(4)) ahead, \(bright(-6)) behind")
        }
    }

    /// The world is ready while the player is in another app.
    private func loadedInTheBackground(_ device: MTLDevice) {
        begin("loading in the background")
        for away in [true, false] {
            makeWorlds(["Test"])
            let app = startGame(saveDir: MenuController.worldsRoot.appendingPathComponent("Test").path, device: device)
            app.appIsActive = { !away }
            app.hideLoadingOverlay()
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.8))   // it fades out first
            check(app.loadingOverlay == nil, "the loading screen must go")
            check((app.pauseOverlay != nil) == away && app.gameView?.worldIsPaused == away,
                  away ? "it must wait paused" : "it must not pause for a player who is there")
            app.quitToMenu()
        }
    }

    /// With a real friend: another engine, reached over this Mac's own network.
    private func leftAlone(_ device: MTLDevice) {
        begin("playing together, then alone")
        let friend = Friend()
        let app = newGame(device)
        defer { app.quitToMenu(); friend.leave() }
        guard let game = app.gameView, let renderer = app.renderer, let engine = renderer.engine else {
            check(false, "no game"); return
        }
        /// Real frames of both games until something is so. Only the picture is never shown.
        func play(drawing: Bool = true, until: () -> Bool) -> Bool {
            for _ in 0..<150 where !until() {
                friend.frame()
                if drawing { renderer.draw(in: game) }
                RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02))
            }
            return until()
        }
        func join() {
            friend.host()
            check("127.0.0.1".withCString { bf_net_client_connect(engine, $0, friend.port) } == BF_OK, "could not join")
            check(play { renderer.othersConnected && friend.others == 1 }, "both must see each other")
        }
        func leave() { app.applicationWillResignActive(Notification(name: NSApplication.willResignActiveNotification)) }
        var active = true
        app.appIsActive = { active }

        join()
        active = false
        leave()
        check(!play { game.worldIsPaused }, "a game with someone in it must go on while the player is away")
        // The window is covered, and macOS asks for no more frames.
        friend.stop()
        check(play(drawing: false) { !renderer.othersConnected }, "a game that is not drawn must still hear the others")
        check(play { game.worldIsPaused }, "nobody is left and the player is away: it must pause")
    }

    /// The host's side: with the player there, and with a window that can't be seen.
    private func hostLeftAlone(_ device: MTLDevice) {
        begin("hosting, then alone")
        let friend = Friend(), app = newGame(device)
        defer { app.quitToMenu(); friend.leave() }
        guard let game = app.gameView, let renderer = app.renderer, let engine = renderer.engine,
              let together = renderer.together else { check(false, "no game"); return }
        var active = true
        app.appIsActive = { active }
        /// How far the day has come in this many seconds that nothing is drawn.
        func dayPasses(_ seconds: Double) -> Bool {
            func day() -> Float {
                var frame = bf_render_frame()
                _ = bf_frame_acquire_render(engine, &frame)
                bf_frame_end(engine)
                return frame.camera.time_of_day
            }
            let before = day(), end = Date(timeIntervalSinceNow: seconds)
            while Date() < end { friend.frame(); RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
            return day() != before
        }
        together.letAFriendJoin()
        check(!dayPasses(1.5), "nobody is here and the window can't be seen: nothing may happen to the player")
        friend.join(together.port)
        let end = Date(timeIntervalSinceNow: 5)
        while friend.others == 0, Date() < end { friend.frame(); RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
        check(friend.others == 1 && renderer.othersConnected, "a friend must get in all the same")
        check(dayPasses(1.5), "and then the world goes on for them")
        friend.stop()
        check(!dayPasses(0.5) || !dayPasses(1.5), "until they have gone")
        for _ in 0..<20 { renderer.draw(in: game); RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01)) }
        check(!game.worldIsPaused, "it must not pause under a player who is there")
        active = false
        app.applicationWillResignActive(Notification(name: NSApplication.willResignActiveNotification))
        check(game.worldIsPaused, "alone again, leaving the app must pause")
    }
}

/// A game somebody advertises, and a search that asks nobody. The real ones use the wifi.
private final class FakeService: NetService {
    var note: [String: Data] = [:]
    var stopped = false
    override var addresses: [Data]? {
        var a = sockaddr_in()
        a.sin_family = sa_family_t(AF_INET)
        a.sin_addr.s_addr = inet_addr("192.168.7.9")
        return [withUnsafeBytes(of: a) { Data($0) }]
    }
    override func txtRecordData() -> Data? { note.isEmpty ? nil : NetService.data(fromTXTRecord: note) }
    var asked = 0
    override func resolve(withTimeout: TimeInterval) { asked += 1 }
    override func stop() { stopped = true }
}
private final class FakeSearch: NetServiceBrowser {
    var on = false
    override func searchForServices(ofType: String, inDomain: String) { on = true }
    override func stop() { on = false }
}

extension UITests {
    /// The search ends when it has found a host, and never finds this copy of the game itself.
    fileprivate func lookingForAHost() {
        begin("looking for a host")
        NetDiscovery.silent = false   // this search asks nobody anyway
        defer { NetDiscovery.silent = true }
        let search = NetDiscovery(), browser = FakeSearch()
        var found: [String] = [], older = 0
        search.onHostFound = { ip, port in found.append("\(ip):\(port)") }
        search.onOlderFound = { older += 1 }
        func service(_ note: [String: Data], name: String = "a Mac") -> FakeService {
            let s = FakeService(domain: "local.", type: NetDiscovery.serviceType, name: name, port: 27355)
            s.note = note
            search.netServiceBrowser(browser, didFind: s, moreComing: false)
            return s
        }
        search.browse(with: browser)
        check(browser.on, "control: it searches")
        search.netServiceDidResolveAddress(service(["id": Data(NetDiscovery.me.utf8)]))
        check(found.isEmpty && browser.on, "it must not find itself")
        // Version 0.1.0 says nothing about itself, and can't be joined any more.
        search.netServiceDidResolveAddress(service([:]))
        check(found.isEmpty && older == 1 && browser.on, "an older game must be told apart, and the search go on")
        let first = service(["id": Data("one".utf8)]), second = service(["id": Data("two".utf8)])
        search.netServiceDidResolveAddress(first)
        check(found == ["192.168.7.9:27355"] && !browser.on, "it must stop at the first one, it found \(found)")
        search.netServiceDidResolveAddress(second)
        search.netServiceDidResolveAddress(first)
        check(found.count == 1, "and never join again in the middle of a game, it found \(found)")
        // It does not answer the first time. That is no reason to look for ever.
        search.browse(with: browser)
        let slow = service(["id": Data("slow".utf8)]), gone = service(["id": Data("gone".utf8)], name: "another Mac")
        for s in [slow, gone] { (search as NetServiceDelegate).netService?(s, didNotResolve: [:]) }
        (search as NetServiceBrowserDelegate).netServiceBrowser?(browser, didRemove: gone, moreComing: false)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 1.3))
        check(slow.asked == 2, "it must ask again by itself, it asked \(slow.asked) times")
        check(gone.asked == 1, "but not for a game that has gone, it asked \(gone.asked) times")
        search.stopBrowsing()
        // The one they were with, and no other.
        search.browse(with: browser, only: "two")
        search.netServiceDidResolveAddress(service(["id": Data("one".utf8)]))
        check(found.count == 1 && browser.on, "it must wait for the friend they lost")
        search.netServiceDidResolveAddress(service(["id": Data("two".utf8)]))
        check(found.count == 2 && !browser.on, "and find them")
    }
}

extension UITests {
    /// Everything the card can say, with bigger text and in the smallest window.
    fileprivate func theTogetherCard(_ device: MTLDevice) {
        begin("the Play Together card")
        let app = newGame(device)
        defer { app.quitToMenu() }
        guard let root = app.window.contentView, let together = app.renderer?.together else { check(false, "no game"); return }
        for (text, size) in [(1.0, NSSize(width: 1280, height: 800)), (2.0, NSSize(width: 1280, height: 800)),
                             (1.0, NSSize(width: 560, height: 440)), (2.0, NSSize(width: 560, height: 440))] {
            app.hud?.hudScale = text
            shot(root, size, "together-first")
            let name = "together-\(Int(size.width))\(text > 1 ? "-big" : "")"
            send(.keyDown, esc, to: app)
            shot(root, size, name + "-pause")
            guard let menu = app.pauseOverlay, let open = button("Play Together", in: menu),
                  let list = all(NSScrollView.self, in: menu).first else { check(false, "no Play Together button"); return }
            let place = open.convert(open.bounds, to: list)
            check(list.bounds.insetBy(dx: -1, dy: -1).contains(place), "the button must be in view without scrolling, \(name): \(place) in \(list.bounds)")
            readable("Play Together", in: menu, name)
            open.performClick(nil)
            guard let card = app.togetherView else { check(false, "the card must open"); return }
            for what in ["idle", "waiting", "still looking"] {
                if what == "waiting" { together.letAFriendJoin() }
                if what == "still looking" { together.stop(); together.joinAFriend(); together.pretendItTakesLong() }
                shot(root, size, name + "-" + what.replacingOccurrences(of: " ", with: "-"))
                check(!card.words.stringValue.isEmpty && card.words.stringValue == together.words, "it must say how it stands (\(what))")
                let pieces = all(NSButton.self, in: card).map { ($0.title, $0 as NSView) } + [("the words", card.words as NSView)]
                for (piece, v) in pieces {
                    let r = v.convert(v.bounds, to: card)
                    check(card.bounds.contains(r), "\"\(piece)\" must fit, \(name) \(what): \(r)")
                }
                let needs = card.words.cell!.cellSize(forBounds: NSRect(x: 0, y: 0, width: card.words.bounds.width, height: 10_000))
                check(needs.height <= card.words.bounds.height + 1, "the words are cut off, \(name) \(what): \(needs) in \(card.words.bounds.size)")
                for b in all(NSButton.self, in: card) { readable(b.title, in: card, name + " " + what) }
            }
            together.stop()
            send(.keyDown, esc, to: app)
            check(app.togetherView == nil && app.pauseOverlay != nil, "Esc must go back to the pause menu")
            send(.keyDown, esc, to: app)
            check(app.pauseOverlay == nil && app.gameView?.worldIsPaused == false, "and then to the game")
        }
        // The old keys do the same, and say so.
        for (key, name, said) in [(UInt16(4), "H", "Waiting for a friend"), (38, "J", "Looking for a friend")] {
            send(.keyDown, key, to: app)
            check(app.togetherView?.words.stringValue.hasPrefix(said) == true, "\(name) must say \"\(said)\", it says \(app.togetherView?.words.stringValue ?? "nothing")")
            send(.keyDown, esc, to: app)
            check(app.togetherView == nil && app.gameView?.worldIsPaused == false, "Esc must go back to the game")
            check(app.hud?.togetherNote.hasPrefix(said) == true, "the game must go on saying so")
            together.stop()
            check(app.hud?.togetherNote == "", "until it is over")
        }
    }

    /// Frames of both games until something is so.
    private func play(_ app: AppDelegate, _ friend: Friend, _ until: () -> Bool) -> Bool {
        for _ in 0..<200 where !until() {
            friend.frame()
            if let r = app.renderer, let view = app.gameView { r.draw(in: view) }
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
        }
        return until()
    }

    fileprivate func joiningAFriend(_ device: MTLDevice) {
        begin("joining a friend")
        let friend = Friend(), app = newGame(device)
        defer { app.quitToMenu(); friend.leave() }
        guard let together = app.renderer?.together else { check(false, "no game"); return }
        app.appIsActive = { true }
        let ownHome = home(app.renderer)
        friend.host()
        send(.keyDown, esc, to: app)
        app.pauseOverlay.flatMap { button("Play Together", in: $0) }?.performClick(nil)
        func words() -> String { app.togetherView?.words.stringValue ?? "no card" }
        app.togetherView.flatMap { button("Join a Friend", in: $0) }?.performClick(nil)
        check(words().hasPrefix("Looking"), "it must say that it looks, it says \(words())")
        // What Bonjour would find.
        together.discovery.onHostFound?("127.0.0.1", friend.port)
        check(words().hasPrefix("Found a game"), "it must say that it found one, it says \(words())")
        check(play(app, friend) { friend.others == 1 && app.renderer?.othersConnected == true }, "they must be together")
        check(app.togetherView == nil && app.pauseOverlay == nil && app.gameView?.worldIsPaused == false,
              "the menus must make way for the friend's world")
        send(.keyDown, 4, to: app)   // H
        check(words().contains("your friend's world"), "it must say where they are, it says \(words())")
        check(together.choices.map(\.title) == ["Go Home"], "a friend's world is not theirs to share, they can \(together.choices.map(\.title))")
        send(.keyDown, esc, to: app)
        send(.keyDown, esc, to: app)
        check(app.pauseOverlay.flatMap { button("Go Home", in: $0) } != nil, "the pause menu must lead home")
        check(app.pauseOverlay.flatMap { button("Save & Go to Menu", in: $0) } == nil, "and not say that it saves this world")
        send(.keyDown, esc, to: app)
        check(app.hud?.togetherNote == "", "control: with the friend there it is saved, in their game")

        // The friend goes while the player builds. Nothing is saved from here on.
        friend.stop()
        check(play(app, friend) { words().hasPrefix("Your friend stopped") }, "it must say by itself that the friend has gone, it says \(words())")
        check(words().contains("nothing you build here is saved"), "and what that means, it says \(words())")
        check(together.choices.map(\.title) == ["Go Home", "Join a Friend"], "they may go home or join again, they can \(together.choices.map(\.title))")
        send(.keyDown, esc, to: app)
        check(app.gameView?.worldIsPaused == false, "they may look around")
        for (name, open) in [("play", {}), ("backpack", { self.send(.keyDown, self.E, to: app) })] as [(String, () -> Void)] {
            open()
            _ = play(app, friend) { false }
            check(app.hud?.togetherNote.contains("Nothing you build here is saved") == true, "it must go on saying so, it says \(app.hud?.togetherNote ?? "")")
            if let root = app.window.contentView { shot(root, NSSize(width: 1280, height: 800), "alone-in-a-friends-world-\(name)") }
        }
        send(.keyDown, E, to: app)
        send(.keyDown, 4, to: app)   // H
        together.joinAFriend()
        together.discovery.onOlderFound?()
        check(words().contains("older Blockfall"), "it must say who has to update, it says \(words())")

        // Home in one step, and it is their own world.
        app.togetherView?.window?.makeFirstResponder(app.gameView)
        together.stop()
        app.togetherView.flatMap { button("Go Home", in: $0) }?.performClick(nil)
        check(app.renderer != nil && app.renderer?.together !== together, "it must open their own world at once")
        check(app.renderer?.together?.visiting == false && app.togetherView == nil && app.pauseOverlay == nil, "and be ready to play")
        check(home(app.renderer) == ownHome && ownHome != "no home", "it must be the world they left, home was \(ownHome) and is \(home(app.renderer))")
    }

    private func home(_ r: Renderer?) -> String {
        r?.mapQuery()?.markers.first { $0.kind == 0 }.map { "\($0.x), \($0.z)" } ?? "no home"
    }

    fileprivate func lettingAFriendIn(_ device: MTLDevice) {
        begin("letting a friend in")
        let friend = Friend(), app = newGame(device)
        defer { app.quitToMenu(); friend.leave() }
        guard let together = app.renderer?.together else { check(false, "no game"); return }
        send(.keyDown, 4, to: app)
        func words() -> String { app.togetherView?.words.stringValue ?? "no card" }
        together.discovery.onRefused?()
        check(words().contains("allow Local Network"), "it must say what to do, it says \(words())")
        friend.join(together.port)
        check(play(app, friend) { words() == "1 friend is in your world." }, "it must say that somebody came, it says \(words())")
        check(app.gameView?.worldIsPaused == true, "control: the card is open")
        // #364: with others in the world nothing waits for a reader.
        for key in [E, L] {
            app.gameView?.setPaused(false)
            send(.keyDown, key, to: app)
            check(app.gameView?.isReading == true && app.renderer?.worldWaits == false, "the clock must run on for the friend")
            send(.keyDown, key, to: app)
        }
        app.gameView?.setPaused(true)
        send(.keyDown, 4, to: app)
        friend.stop()
        check(play(app, friend) { words().hasPrefix("Waiting for a friend") }, "and that they left, it says \(words())")
        // On this Mac a second copy finds another way in.
        let second = PlayTogether(engine: friend.engine)
        second.letAFriendJoin()
        check(second.port != together.port && second.status.state == BF_NET_HOSTING, "two copies on one Mac can both let friends in")
    }
}

/// Another player's game: the same engine, without a window.
final class Friend {
    private(set) var engine: bf_engine!
    private(set) var port: UInt16 = 0
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("bf-friend-\(UUID().uuidString)")

    init() {
        var cfg = bf_engine_config()
        cfg.abi_version = BF_ABI_VERSION
        cfg.start_mode = BF_MODE_CREATIVE
        cfg.render_distance_chunks = 4
        cfg.content_dir = persistentCString(Bundle.main.resourcePath! + "/content")
        cfg.save_dir = persistentCString(folder.path)
        cfg.player_name = persistentCString("friend")
        var error = BF_OK
        engine = bf_engine_create(&cfg, &error)
        _ = bf_world_new(engine, 99)
    }
    /// How many others are in the friend's world.
    var others: UInt32 { bf_net_peer_count(engine) }
    func host() {
        repeat { port = UInt16.random(in: 40_000..<60_000) } while bf_net_host_start(engine, port) != BF_OK
    }
    func frame() {
        var input = bf_frame_input()
        _ = bf_frame_begin(engine, &input, 0.02)
    }
    func join(_ port: UInt16) { _ = "127.0.0.1".withCString { bf_net_client_connect(engine, $0, port) } }
    func stop() { _ = bf_net_stop(engine) }
    func leave() {
        bf_engine_destroy(engine)
        engine = nil
        try? FileManager.default.removeItem(at: folder)
    }
}
