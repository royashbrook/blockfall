// ============================================================================
// Blockfall — headless checks of the menus, panels and keys (#360)
// `--uitest [folder]` works the real views without ever showing a window, and
// saves pictures of them when given a folder. ci/check.sh runs it on a copy of
// the app that has its own preferences and home folder, so it can never touch
// a player's worlds or settings. It refuses to run any other way.
// ============================================================================
import AppKit
import CBlockcore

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
}
