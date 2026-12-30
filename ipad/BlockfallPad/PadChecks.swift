#if DEBUG
import UIKit
import CBlockcore

/// Checks of the iPad screens (#360), in debug builds only. ci/check-ipad.sh starts the app
/// with `--padcheck` on a simulator of its own; the app checks itself and quits. It makes
/// no sound: a check must never be heard.
@MainActor
enum PadChecks {
    nonisolated static let arguments = ProcessInfo.processInfo.arguments
    nonisolated static let active = arguments.contains { $0 == "--padcheck" || $0 == "--padshow" }

    private static var failures = 0
    private static var section = ""

    static func start(in window: UIWindow) {
        guard arguments.contains("--padcheck") else { return }
        Task {
            maps()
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
}
#endif
