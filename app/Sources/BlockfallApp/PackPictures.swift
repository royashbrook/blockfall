import Foundation
import Metal
import simd

/// The pictures of a pack, as the graphics chip wants them (#369): all blocks in one stack of
/// layers, and a table that says which layer is on which side of which block. A block without a
/// picture is drawn as before, so there is never a hole.
final class PackPictures {
    enum Side: Int { case top, side, bottom }
    struct Name { let file: String, block: Int, sides: [Side] }

    /// Every picture a pack can have, by the name of its file. New blocks go here.
    static let blocks: [Name] = {
        var all = [Name(file: "grass-top", block: 1, sides: [.top]), Name(file: "grass-side", block: 1, sides: [.side])]
        for (file, block) in [("oak-log", 21), ("birch-log", 22), ("pine-log", 49)] {
            all += [Name(file: "\(file)-side", block: block, sides: [.side]), Name(file: "\(file)-end", block: block, sides: [.top, .bottom])]
        }
        all += [Name(file: "crafting-table-top", block: 30, sides: [.top]), Name(file: "crafting-table-side", block: 30, sides: [.side, .bottom])]
        for (file, block) in [("dirt", 2), ("stone", 3), ("oak-planks", 4), ("sand", 6), ("glow-block", 7), ("stone-brick", 8), ("cobblestone", 10), ("gravel", 11),
                              ("snow", 12), ("ice", 13), ("clay", 14), ("dim-stone", 15), ("dim-dirt", 16), ("coal-ore", 17), ("copper-ore", 18), ("iron-ore", 19),
                              ("crystal-ore", 20), ("birch-planks", 23), ("clay-brick", 24), ("wool", 28), ("mossy-stone", 29), ("chest", 31), ("oak-door", 33),
                              ("beacon", 34), ("crystal-lamp", 35), ("color-crystal", 40), ("bed", 52), ("iron-bars", 53), ("trodden-snow", 54), ("warp-totem", 55)] {
            all.append(Name(file: file, block: block, sides: [.top, .side, .bottom]))
        }
        return all
    }()
    /// All the files a pack can have in blocks/.
    static let files: [String] = blocks.flatMap { n in ["blocks/\(n.file).png"] + (2...mostVariants).map { "blocks/\(n.file)-\($0).png" } }
    static let side = 128, mostVariants = 8

    private let layers: [SIMD4<UInt16>], stack: MTLTexture
    let count: Int, bytes: Int

    /// The most that one pack can take: every picture there can be, with its smaller sizes.
    static let mostBytes = 32 * 1024 * 1024

    /// Reads what the folders have. The first folder that has a picture wins, so a pack comes before the one it started from.
    /// Takes a moment, so never on the way of a frame. One picture after the other goes straight to the graphics chip.
    init?(_ device: MTLDevice, _ folders: [(folder: PackFolder, sharp: Bool)], _ problems: inout [PackProblem]) {
        func file(_ name: Name, _ n: Int) -> String { n == 1 ? "blocks/\(name.file).png" : "blocks/\(name.file)-\(n).png" }
        let room = PackPictures.blocks.reduce(0) { sum, name in
            sum + (folders.map { f in (1...PackPictures.mostVariants).prefix { f.folder.has(file(name, $0)) }.count }.max() ?? 0)
        }
        guard room > 0, let all = PackPictures.stack(device, room) else { return nil }
        var table = [SIMD4<UInt16>](repeating: .zero, count: 64), used = 0
        for name in PackPictures.blocks {
            for (i, (folder, sharp)) in folders.enumerated() {
                /// What the pack it started from has there, in one colour.
                func behind() -> SIMD3<UInt8> {
                    var quiet: [PackProblem] = []
                    for f in folders.dropFirst(i + 1) { if let p = f.folder.picture(file(name, 1), side: 16, sharp: false, &quiet) { return PackPictures.mean(p) } }
                    return SIMD3(repeating: 128)
                }
                func take(_ n: Int) -> Bool {
                    guard used < room, let p = folder.picture(file(name, n), side: PackPictures.side, sharp: sharp, behind: behind, &problems) else { return false }
                    all.replace(region: MTLRegionMake2D(0, 0, PackPictures.side, PackPictures.side), mipmapLevel: 0, slice: used, withBytes: p, bytesPerRow: PackPictures.side * 4, bytesPerImage: 0)
                    used += 1
                    return true
                }
                guard take(1) else { continue }
                let at = UInt16(used)
                for n in 2...PackPictures.mostVariants { guard take(n) else { break } }
                let many = UInt16(used) - at + 1
                // Where the layers begin and how many there are, in one number.
                for s in name.sides { table[name.block][s.rawValue] = at | (many - 1) << 12 }
                break
            }
        }
        // The underside of grass is dirt.
        if table[1].x != 0 { table[1].z = table[2].z }
        guard used > 0, let made = PackPictures.finish(device, all) else { return nil }
        (layers, stack, count, bytes) = (table, made, used, all.allocatedSize)
    }
    private static func mean(_ p: [UInt8]) -> SIMD3<UInt8> {
        let m = (0..<3).map { k in stride(from: k, to: p.count, by: 4).reduce(0) { $0 + Int(p[$1]) } / (p.count / 4) }
        return SIMD3(UInt8(m[0]), UInt8(m[1]), UInt8(m[2]))
    }
    /// The mean colour of a side of a block, or nothing if the pack has no picture for it.
    func colour(of block: Int, _ side: Side) -> SIMD3<Float>? {
        let l = layers[block][side.rawValue]
        guard l != 0 else { return nil }
        var p = [UInt8](repeating: 0, count: 4)
        stack.getBytes(&p, bytesPerRow: 4, bytesPerImage: 4, from: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 7, slice: Int(l & 4095) - 1)
        return SIMD3(Float(p[0]), Float(p[1]), Float(p[2])) / 255
    }

    /// No pictures at all.
    private init(_ device: MTLDevice) {
        let d = MTLTextureDescriptor()
        d.textureType = .type2DArray; d.pixelFormat = .rgba8Unorm; d.width = 1; d.height = 1; d.arrayLength = 1; d.usage = .shaderRead; d.storageMode = .shared
        (bytes, layers, stack, count) = (0, [SIMD4<UInt16>](repeating: .zero, count: 64), device.makeTexture(descriptor: d)!, 0)
    }
    private static let lock = NSLock()
    private static var empty: PackPictures?
    static func none(_ device: MTLDevice) -> PackPictures {
        lock.lock(); defer { lock.unlock() }
        if let empty, empty.stack.device === device { return empty }
        let new = PackPictures(device); empty = new; return new
    }

    private static func stack(_ device: MTLDevice, _ room: Int) -> MTLTexture? {
        let d = MTLTextureDescriptor()
        // While the smaller sizes are made the colours count as light, or fine patterns would get darker far away.
        d.textureType = .type2DArray; d.pixelFormat = .rgba8Unorm_srgb
        d.width = side; d.height = side; d.arrayLength = room; d.mipmapLevelCount = 8
        d.usage = .shaderRead; d.storageMode = .shared
        return device.makeTexture(descriptor: d)
    }
    /// Makes the smaller sizes of every picture, on the graphics chip.
    private static func finish(_ device: MTLDevice, _ t: MTLTexture) -> MTLTexture? {
        guard let cmd = device.makeCommandQueue()?.makeCommandBuffer(), let blit = cmd.makeBlitCommandEncoder() else { return nil }
        blit.generateMipmaps(for: t); blit.endEncoding()
        cmd.commit(); cmd.waitUntilCompleted()
        // The shaders turn the colours into light themselves, see lkInk.
        return cmd.status == .completed ? t.makeTextureView(pixelFormat: .rgba8Unorm, textureType: .type2DArray, levels: 0..<8, slices: 0..<t.arrayLength) : nil
    }

    func bind(_ enc: MTLRenderCommandEncoder) {
        layers.withUnsafeBytes { enc.setFragmentBytes($0.baseAddress!, length: $0.count, index: 9) }
        enc.setFragmentTexture(stack, index: 10)
    }
}
