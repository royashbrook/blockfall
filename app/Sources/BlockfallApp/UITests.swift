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

final class UITests {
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

        deletingAWorld()
        theWorldList()
        if let device = MTLCreateSystemDefaultDevice() {
            GameView.movesCursor = false
            playingAWorld(device)
        } else {
            print("SKIP: the checks that play a world (no Metal device)")
        }

        print(failures == 0 ? "UITEST OK" : "UITEST FAIL: \(failures) problem(s)")
        return failures == 0
    }

    // ---- helpers -----------------------------------------------------------

    private func begin(_ name: String) { section = name; print("uitest: \(name)") }

    private func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        if !ok { failures += 1; print("  FAIL (\(section)): \(what())") }
    }

    private func all<T: NSView>(_ type: T.Type, in v: NSView) -> [T] {
        v.subviews.flatMap { ($0 as? T).map { [$0] } ?? [] } + v.subviews.flatMap { all(type, in: $0) }
    }

    private func button(_ title: String, in v: NSView) -> NSButton? {
        all(NSButton.self, in: v).first { $0.title == title || $0.attributedTitle.string == title }
    }

    /// Lay a view out at a size and, when pictures were asked for, save one.
    private func shot(_ v: NSView, _ size: NSSize, _ name: String) {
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
            try? Data("save".utf8).write(to: dir.appendingPathComponent("world.meta"))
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
        var asked: [NSAlert] = [], said: [String] = [], yes = false, trashWorks = true
        let bin = FileManager.default.temporaryDirectory.appendingPathComponent("bf-uitest-bin-\(getpid())")
        defer { try? FileManager.default.removeItem(at: bin) }
        menu.ask = { alert, answer in asked.append(alert); answer(yes) }
        menu.tell = { said.append($0) }
        menu.moveToTrash = {
            guard trashWorks else { throw CocoaError(.fileWriteNoPermission) }
            try FileManager.default.moveItem(at: $0, to: bin)
        }
        func delete() { button("🗑", in: menu.rootView)?.performClick(nil) }

        delete()
        check(asked.count == 1, "it must always ask, even with the old \"don't ask again\" set")
        check(asked.first?.messageText.contains("Castle") == true, "the question must name the world")
        check(asked.first?.accessoryView == nil, "there must be no way to switch the question off")
        check(FileManager.default.fileExists(atPath: castle.path), "Keep It must keep the world")

        yes = true; trashWorks = false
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
            }
            button("Got it! Let's play! 🚀", in: menu.rootView)?.performClick(nil)
            button("+ New World", in: menu.rootView)?.performClick(nil)
            shot(menu.rootView, NSSize(width: w, height: h), "newworld-\(w)x\(h)")
            button("← Back", in: menu.rootView)?.performClick(nil)
        }

        // Names a folder can't have, typed into the real form.
        makeWorlds(["Old"])
        let root = MenuController.worldsRoot
        for typed in ["Cats/Dogs", "../../Outside", "..", ".hidden", "a:b", "/", "", "Old"] {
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
        }
        check(names(in: menu).count == 9, "every name must give its own world")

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
    private func startGame(saveDir: String, device: MTLDevice) -> AppDelegate {
        let app = AppDelegate()
        app.window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: true)
        app.window.isReleasedWhenClosed = false
        app.device = device
        app.startGame(saveDir: saveDir, fresh: true, seed: 24)
        return app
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
}
