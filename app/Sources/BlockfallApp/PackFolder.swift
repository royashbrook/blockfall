import CoreGraphics
import Foundation
import ImageIO

/// Reads files out of a pack's folder, and trusts none of them (#369). Only names the game asks for
/// are opened, never a link, never anything outside the folder, never more than the limits say.
struct PackFolder {
    static let mostPictureBytes = 4 * 1024 * 1024, mostPoints = 1024, leastPoints = 1

    let url: URL

    /// The folder itself, open. Never through a link, or a pack in the list could lead anywhere.
    private func opened() -> Int32 { open(url.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC) }
    var isThere: Bool {
        let f = opened()
        if f >= 0 { close(f) }
        return f >= 0
    }

    /// The bytes of one file, or nothing if it is not there. What is there and can't be used is a problem.
    func bytes(_ name: String, most: Int, _ problems: inout [PackProblem]) -> Data? {
        // The names come from the game's own tables. This only makes sure of it.
        let parts = name.split(separator: "/", omittingEmptySubsequences: false)
        guard !parts.isEmpty, parts.count <= 3, parts.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." }) else { return nil }
        // One folder after the other without following a link, so that nothing leads out of the pack.
        var folder = opened()
        guard folder >= 0 else { return nil }
        defer { close(folder) }
        for part in parts.dropLast() {
            let next = openat(folder, String(part), O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
            if next < 0 { if errno == ELOOP || errno == ENOTDIR { add(name, "a link to somewhere else is not allowed in a pack.", &problems) }; return nil }
            close(folder); folder = next
        }
        // Not waiting: a pipe with nobody at the other end would stop the game.
        let file = openat(folder, String(parts.last!), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard file >= 0 else { if errno == ELOOP { add(name, "a link to somewhere else is not allowed in a pack.", &problems) }; return nil }
        defer { close(file) }
        var about = stat()
        guard fstat(file, &about) == 0, about.st_mode & S_IFMT == S_IFREG else { add(name, "this is not a file.", &problems); return nil }
        guard about.st_size <= most else { add(name, "the file is too big (\(about.st_size / 1024) KB, at most \(most / 1024) KB).", &problems); return nil }
        var data = Data(count: Int(about.st_size)), have = 0
        let ok = data.withUnsafeMutableBytes { raw -> Bool in
            while have < raw.count {
                let n = read(file, raw.baseAddress! + have, raw.count - have)
                if n <= 0 { return false }
                have += n
            }
            return true
        }
        guard ok else { add(name, "the file could not be read to its end.", &problems); return nil }
        return data
    }

    /// Changes when somebody saves one of these files, adds one, takes one away or swaps two. 0 if the folder is gone.
    func mark(_ names: [String]) -> UInt64 {
        let folder = opened()
        guard folder >= 0 else { return 0 }
        defer { close(folder) }
        var sum: UInt64 = 14695981039346656037
        for name in names {
            var about = stat()
            let there = fstatat(folder, name, &about, AT_SYMLINK_NOFOLLOW) == 0
            for n in there ? [UInt64(about.st_ino), UInt64(bitPattern: Int64(about.st_size)), UInt64(bitPattern: Int64(about.st_mtimespec.tv_sec)), UInt64(bitPattern: Int64(about.st_mtimespec.tv_nsec))] : [1] {
                sum = (sum ^ n) &* 1099511628211
                sum ^= sum >> 29
            }
        }
        return sum
    }
    func has(_ name: String) -> Bool {
        let folder = opened()
        guard folder >= 0 else { return false }
        defer { close(folder) }
        var about = stat()
        return fstatat(folder, name, &about, AT_SYMLINK_NOFOLLOW) == 0
    }

    /// A square picture in the size the game works with, four bytes for every point: red, green, blue, and how solid.
    /// `behind` is the colour that shows where the picture is see-through.
    func picture(_ name: String, side: Int, sharp: Bool, behind: () -> SIMD3<UInt8> = { SIMD3(repeating: 128) }, _ problems: inout [PackProblem]) -> [UInt8]? {
        guard let data = bytes(name, most: PackFolder.mostPictureBytes, &problems) else { return nil }
        // The size stands at the start of every PNG. A small file can unpack to something huge, so look before unpacking.
        func unfinished(_ what: String) { PackText.add(PackProblem(file: name, what: what, unfinished: true), &problems) }
        let head = [UInt8](data.prefix(24))
        guard head.count == 24, Array(head[0..<8]) == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A], Array(head[12..<16]) == Array("IHDR".utf8) else {
            unfinished("this is not a PNG picture."); return nil
        }
        func number(_ i: Int) -> UInt32 { head[i..<(i + 4)].reduce(0) { $0 << 8 | UInt32($1) } }
        let w = number(16), h = number(20)
        guard w >= PackFolder.leastPoints, h >= PackFolder.leastPoints, w <= PackFolder.mostPoints, h <= PackFolder.mostPoints else {
            add(name, "the picture is too big (\(w) by \(h) points, at most \(PackFolder.mostPoints)).", &problems); return nil
        }
        guard w == h else { add(name, "the picture has to be square, this one is \(w) by \(h).", &problems); return nil }
        // ImageIO takes half a picture for a whole one and leaves the rest black.
        guard PackFolder.isWhole(data) else { unfinished("the picture is damaged, or not saved to its end."); return nil }
        let options = [kCGImageSourceShouldCache: false, kCGImageSourceTypeIdentifierHint: "public.png"] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, options), CGImageSourceGetType(source) as String? == "public.png",
              let image = CGImageSourceCreateImageAtIndex(source, 0, options), image.width == Int(w), image.height == Int(h) else {
            unfinished("the picture is damaged."); return nil
        }
        var out = [UInt8](repeating: 0, count: side * side * 4)
        guard let ctx = CGContext(data: &out, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        // Somebody who draws 16 by 16 wants to see 16 by 16.
        ctx.interpolationQuality = sharp && w <= 32 ? .none : .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        // The colours are already as strong as they are solid, so only what shines through is missing.
        if stride(from: 3, to: out.count, by: 4).contains(where: { out[$0] < 255 }) {
            let back = behind()
            for i in stride(from: 0, to: out.count, by: 4) where out[i + 3] < 255 {
                let open = 255 - Int(out[i + 3])
                for k in 0..<3 { out[i + k] = UInt8(min(255, Int(out[i + k]) + (Int(back[k]) * open + 127) / 255)) }
                out[i + 3] = 255
            }
        }
        return out
    }

    /// Every piece of a PNG carries a number that only fits if the piece is as it was written, and the last piece says that it is the last.
    static func isWhole(_ data: Data) -> Bool {
        data.withUnsafeBytes { raw in
            let d = raw.bindMemory(to: UInt8.self)
            func number(_ i: Int) -> UInt32 { UInt32(d[i]) << 24 | UInt32(d[i + 1]) << 16 | UInt32(d[i + 2]) << 8 | UInt32(d[i + 3]) }
            var at = 8
            while at + 12 <= d.count {
                let long = Int(number(at))
                guard long <= d.count - at - 12 else { return false }
                var sum: UInt32 = 0xFFFF_FFFF
                for i in at + 4..<at + 8 + long { sum = sums[Int((sum ^ UInt32(d[i])) & 0xFF)] ^ (sum >> 8) }
                guard sum ^ 0xFFFF_FFFF == number(at + 8 + long) else { return false }
                if d[at + 4] == 0x49, d[at + 5] == 0x45, d[at + 6] == 0x4E, d[at + 7] == 0x44 { return true }           // IEND
                at += 12 + long
            }
            return false
        }
    }
    private static let sums: [UInt32] = (0..<256).map { n in (0..<8).reduce(UInt32(n)) { c, _ in c & 1 == 1 ? 0xEDB8_8320 ^ (c >> 1) : c >> 1 } }

    private func add(_ file: String, _ what: String, _ problems: inout [PackProblem]) {
        PackText.add(PackProblem(file: file, what: what), &problems)
    }
}
