import Foundation
import Metal
import simd

/// One person or animal, ready to draw (#362). The same order as Figure in FigureShaders.swift.
struct Figure {
    static let boneCount = 16
    static let colourCount = 12

    /// 0 skin or fur, 1 shirt or belly, 2 trousers, 3 shoes, 4 hair, 5 trim, 6 extra, 7 eye,
    /// 8 mouth, 9 cheeks, 10 and 11 free. w: 1 glows.
    var colour: (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                 SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
        = (.one, .one, .one, .one, .one, .one, .one, .one, .one, .one, .one, .one)
    var eyes = SIMD4<Float>(0.09, 0.13, 0.32, 0.06)
    var gaze = SIMD4<Float>(0, 0, 1, 0)
    var brow = SIMD4<Float>(0.10, 0.0, 0.028, 0.10)
    var mouth = SIMD4<Float>(0.22, 0.14, 0, -0.36)
    var head = SIMD4<Float>(0, 0, 0, 1)
    var at = SIMD4<Float>(0, 0, 1, 0)
    var coat = SIMD4<Float>(0, 1, 0, 0)     // a painted coat: 1 patches with light lines between; how small; from and up to which height

    var middle = SIMD4<Float>(0, 0, 0, 0)   // the middle of the head seen from the camera; w: 1 lights the whole face alike
    var front = SIMD4<Float>(0, 0, 1, 0)    // where the head looks
    /// What is painted over the shirt: 1 apron, 2 vest, 3 tabard, 4 belt, 5 shawl, 6 breastplate. How long
    /// the sleeves are, from the shoulder. The sign on the chest: 1 leaf, 2 flower, 3 spark, 4 lantern,
    /// 5 stones. How much of the eye the iris fills.
    var wear = SIMD4<Float>(0, 1, 0, 0.84)
    var more = SIMD4<Float>(0, 0, 0, 0)     // glint in the eye 0 to 2; teeth; one corner of the mouth up; 1 spectacles + 2 freckles + 4 laughing eyes

    var made = SIMD4<Float>(0, 0, 0, 0)     // Stuff.Kind, how much of its grain shows, Stuff.Eyes
    var thread = SIMD4<Float>(1, 1, 1, 1)   // stitches, or the cut edge of paper; how strong the colours are

    mutating func dress(_ s: Stuff) {
        made = SIMD4(Float(s.kind.rawValue), s.grain, Float(s.eyes.rawValue), s.shine); thread = SIMD4(s.thread, s.colour)
        coat.y /= s.pattern
    }

    mutating func paint(_ colours: [Int: SIMD3<Float>]) {
        withUnsafeMutableBytes(of: &colour) { raw in
            let c = raw.bindMemory(to: SIMD4<Float>.self)
            for (i, v) in colours { c[i] = SIMD4(v, 0) }
        }
    }
}

/// How a figure stands: where each joint is in the model, and how far it is turned.
struct Pose {
    /// Every bone turns around its own joint and carries the bones that hang on it.
    struct Joint { let parent: Int; let at: SIMD3<Float> }
    var turn = [simd_quatf](repeating: simd_quatf(ix: 0, iy: 0, iz: 0, r: 1), count: Figure.boneCount)
    var size = [SIMD3<Float>](repeating: .one, count: Figure.boneCount)     // of the bone itself, not of its children
    var move = [SIMD3<Float>](repeating: .zero, count: Figure.boneCount)

    /// Parents before their children.
    static func order(_ joints: [Joint]) -> [Int] {
        func depth(_ i: Int) -> Int { joints[i].parent < 0 ? 0 : depth(joints[i].parent) + 1 }
        return joints.indices.sorted { depth($0) < depth($1) }
    }

    func bones(_ joints: [Joint], _ order: [Int], in world: simd_float4x4) -> [simd_float4x4] {
        var frame = [simd_float4x4](repeating: world, count: Figure.boneCount), out = frame
        for i in order {
            let j = joints[i]
            let parentAt = j.parent < 0 ? .zero : joints[j.parent].at
            let up = j.parent < 0 ? world : frame[j.parent]
            // What the parent's own size does to the place where this one hangs.
            let hang = (j.at - parentAt) * (j.parent < 0 ? .one : size[j.parent]) + move[i]
            frame[i] = up * EntityRenderer.trans(hang) * simd_float4x4(turn[i])
            out[i] = frame[i] * EntityRenderer.scaleM(size[i]) * EntityRenderer.trans(-j.at)
        }
        return out
    }
}

/// Draws all figures of a frame. However many there are, every piece of a model costs one call.
final class Figures {
    private let device: MTLDevice
    private struct Piece { let corners, order: MTLBuffer; let count: Int }
    /// How far away the next coarser version of a model will do, in blocks, and how much coarser it is.
    static let near: [Float] = [5.5, 13], coarse: [Float] = [1.45, 2.3, 3.8]
    private var pieces: [Piece] = []        // every model in all its versions, one after the other
    private var figures: [Figure] = [], bones: [simd_float4x4] = [], users: [[UInt32]] = []

    init(_ device: MTLDevice) { self.device = device }

    static func shaders(_ device: MTLDevice, _ lib: MTLLibrary, colorFormat: MTLPixelFormat, outline: Bool = false) -> MTLRenderPipelineState {
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = lib.makeFunction(name: outline ? "outlineV" : "figureV")
        d.fragmentFunction = lib.makeFunction(name: outline ? "outlineF" : "figureF")
        d.colorAttachments[0].pixelFormat = colorFormat
        d.depthAttachmentPixelFormat = .depth32Float
        do { return try device.makeRenderPipelineState(descriptor: d) }
        catch { fatalError("figure pipeline failed: \(error)") }
    }

    struct Model { let surfaces: [Surface]; let whole: Clay.Shape }

    /// Models them all at once, on every core, and gives back the number of the first.
    func add(_ models: [Model]) -> Int {
        let first = pieces.count, versions = Figures.coarse.count
        var made = [FigureMesh?](repeating: nil, count: models.count * versions)
        made.withUnsafeMutableBufferPointer { slots in
            nonisolated(unsafe) let slots = slots
            DispatchQueue.concurrentPerform(iterations: slots.count) { i in
                slots[i] = FigureMesh(models[i / versions].surfaces, whole: models[i / versions].whole, coarse: Figures.coarse[i % versions])
            }
        }
        for m in made.map({ $0! }) {
            pieces.append(Piece(
                corners: device.makeBuffer(bytes: m.corners, length: max(1, m.corners.count) * MemoryLayout<FigureCorner>.stride, options: .storageModeShared)!,
                order: device.makeBuffer(bytes: m.order, length: max(1, m.order.count) * 4, options: .storageModeShared)!,
                count: m.order.count))
            users.append([])
        }
        return first / versions
    }
    /// Triangles of a model in all its versions.
    func size(_ model: Int) -> [Int] { Figures.coarse.indices.map { pieces[model * Figures.coarse.count + $0].count / 3 } }

    /// `away` is the distance from the eye, for one block of size.
    func show(_ figure: Figure, bones b: [simd_float4x4], models wearing: [Int], away: Float) {
        let me = UInt32(figures.count), version = Figures.near.firstIndex { away < $0 } ?? Figures.near.count
        figures.append(figure)
        bones += b
        for m in wearing { users[m * Figures.coarse.count + version].append(me) }
    }

    /// `hull`: how far the figure is blown up for its outline, how uneven, and in which colour it is filled.
    struct Uniforms { var viewProj: simd_float4x4; var camPosH: SIMD4<Float>; var hull = SIMD4<Float>(0, 0, 0, 0), ink = SIMD4<Float>(0, 0, 0, 0) }

    /// Draws and forgets. The buffers are new every time, so no frame still on its way is disturbed.
    func draw(_ enc: MTLRenderCommandEncoder, viewProj: simd_float4x4, camPosH: SIMD4<Float>, with shaders: EntityRenderer.Shaders, stuff: Stuff) -> (calls: Int, triangles: Int) {
        guard !figures.isEmpty else { return (0, 0) }
        defer {
            figures.removeAll(keepingCapacity: true); bones.removeAll(keepingCapacity: true)
            for i in users.indices { users[i].removeAll(keepingCapacity: true) }
        }
        var list: [UInt32] = [], calls: [(piece: Int, from: Int, count: Int)] = [], triangles = 0
        for (i, u) in users.enumerated() where !u.isEmpty {
            calls.append((i, list.count, u.count)); list += u
            triangles += pieces[i].count / 3 * u.count
        }
        guard let f = device.makeBuffer(bytes: figures, length: figures.count * MemoryLayout<Figure>.stride, options: .storageModeShared),
              let b = device.makeBuffer(bytes: bones, length: bones.count * 64, options: .storageModeShared),
              let l = device.makeBuffer(bytes: list, length: list.count * 4, options: .storageModeShared) else { return (0, 0) }
        enc.setRenderPipelineState(shaders.figures)
        enc.setCullMode(.back)
        var u = Uniforms(viewProj: viewProj, camPosH: camPosH)
        enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
        enc.setVertexBuffer(f, offset: 0, index: 3)
        enc.setVertexBuffer(b, offset: 0, index: 4)
        enc.setVertexBuffer(l, offset: 0, index: 5)
        enc.setFragmentBuffer(f, offset: 0, index: 3)
        for c in calls {
            enc.setVertexBuffer(pieces[c.piece].corners, offset: 0, index: 0)
            enc.drawIndexedPrimitives(type: .triangle, indexCount: pieces[c.piece].count, indexType: .uint32,
                                      indexBuffer: pieces[c.piece].order, indexBufferOffset: 0,
                                      instanceCount: c.count, baseVertex: 0, baseInstance: c.from)
        }
        // The outline is the figure once more, a little bigger and seen from the inside, so only its rim
        // looks out from behind. Coarser corners are enough for that.
        var many = calls.count
        for (width, uneven, ink) in [(stuff.edge * 0.034, Float(1), SIMD4(stuff.thread, 1)), (stuff.outline * 0.016, 0.75, SIMD4<Float>(0.13, 0.12, 0.25, 1))] where width > 0 {
            enc.setRenderPipelineState(shaders.outline)
            enc.setCullMode(.front)
            u.hull = SIMD4(width, uneven, 0, 0); u.ink = ink
            enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
            enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
            for c in calls {
                let v = Figures.coarse.count, model = c.piece / v * v
                if uneven < 1, c.piece == model + v - 1 { continue }        // from afar the line of ink is thinner than a point
                let piece = pieces[min(c.piece + 1, model + v - 1)]
                enc.setVertexBuffer(piece.corners, offset: 0, index: 0)
                enc.drawIndexedPrimitives(type: .triangle, indexCount: piece.count, indexType: .uint32, indexBuffer: piece.order, indexBufferOffset: 0, instanceCount: c.count, baseVertex: 0, baseInstance: c.from)
                triangles += piece.count / 3 * c.count; many += 1
            }
        }
        enc.setCullMode(.back)
        return (many, triangles)
    }
}
