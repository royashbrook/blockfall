// Classic paints its blocks with formulas, which nobody can open in a painting program. This turns
// them into pictures once, for the pack folder, so that a copy of Classic has something to paint on:
//   Blockfall --bakeclassic <folder>        writes grass-top.png and the rest
// Needs no window. Classic itself never reads them.
import AppKit
import Metal
import simd

func runBakeClassic(folder: String) -> Bool {
    guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue() else { print("FAIL: no Metal device"); return false }
    let source = Renderer.shaderSource + """

    struct BakeOut { float4 position [[position]]; };
    vertex BakeOut bakeV(uint v [[vertex_id]]) { return { float4(v == 1u ? 3.0 : -1.0, v == 2u ? 3.0 : -1.0, 0.0, 1.0) }; }
    static float3 bakeAt(float2 uv, uint face, uint mat, float3 place) {
        float3 p = face == 2u ? float3(uv.x, 0.999, uv.y) : float3(uv.x, 1.0 - uv.y, 0.999);
        float3 x = materialColor(mat) * 0.80;
        float3 base = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);      // the tone curve at the end of Classic
        return base * blockDetail(place + p, face, mat, 2.0);
    }
    // The right edge fades into the left one and the lower into the upper, so that neighbours fit.
    static float3 bakeTile(float2 uv, uint face, uint mat, float3 place) {
        float2 w = smoothstep(0.80, 1.0, uv);
        float3 a = mix(bakeAt(uv, face, mat, place), bakeAt(uv - float2(1, 0), face, mat, place), w.x);
        float3 b = mix(bakeAt(uv - float2(0, 1), face, mat, place), bakeAt(uv - 1.0, face, mat, place), w.x);
        return mix(a, b, w.y);
    }
    fragment float4 bakeF(BakeOut in [[stage_in]], constant uint4& what [[buffer(0)]]) {
        float2 uv = in.position.xy / 128.0;
        float3 place = float3(40.0 + 17.0 * float(what.z), 60.0, 40.0 + 23.0 * float(what.z));
        float3 c = bakeTile(uv, what.x, what.y, place);
        if (what.w == 1u) {                                     // the side of grass: turf hangs over the earth
            float edge = 0.30 + 0.045 * sin(uv.x * 6.2831853 * 3.0) + 0.030 * sin(uv.x * 6.2831853 * 7.0 + 1.0);
            float3 earth = bakeTile(uv, 4u, 2u, place) * (1.0 - 0.28 * smoothstep(edge + 0.20, edge, uv.y));
            c = mix(bakeTile(uv, 2u, 1u, place), earth, smoothstep(edge - 0.02, edge + 0.02, uv.y));
        }
        return float4(clamp(c, 0.0, 1.0), 1.0);
    }
    """
    do {
        let lib = try device.makeLibrary(source: source, options: nil), d = MTLRenderPipelineDescriptor()
        d.vertexFunction = lib.makeFunction(name: "bakeV"); d.fragmentFunction = lib.makeFunction(name: "bakeF"); d.colorAttachments[0].pixelFormat = .rgba8Unorm
        let pipe = try device.makeRenderPipelineState(descriptor: d), t = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: 128, height: 128, mipmapped: false)
        t.usage = .renderTarget; t.storageMode = .shared
        guard let target = device.makeTexture(descriptor: t) else { return false }
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        var many = 0
        for name in PackPictures.blocks {
          var shots: [[UInt8]] = []
          for variant in 0..<([1, 3, 6].contains(name.block) && name.sides.contains(.top) ? 3 : 1) {
            guard let cmd = queue.makeCommandBuffer() else { return false }
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = target; pass.colorAttachments[0].loadAction = .dontCare; pass.colorAttachments[0].storeAction = .store
            guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return false }
            var what = SIMD4<UInt32>(name.sides.contains(.top) ? 2 : 4, UInt32(name.block), UInt32(variant), name.file == "grass-side" ? 1 : 0)
            enc.setRenderPipelineState(pipe); enc.setFragmentBytes(&what, length: 16, index: 0)
            enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3); enc.endEncoding(); cmd.commit(); cmd.waitUntilCompleted()
            var bytes = [UInt8](repeating: 0, count: 128 * 128 * 4)
            target.getBytes(&bytes, bytesPerRow: 128 * 4, from: MTLRegionMake2D(0, 0, 128, 128), mipmapLevel: 0)
            shots.append(bytes)
          }
          // Side by side they must be equally bright, or a meadow would be a chequerboard.
          let means = shots.map { b in (0..<3).map { k in stride(from: k, to: b.count, by: 4).reduce(0.0) { $0 + Double(b[$1]) } / Double(b.count / 4) } }
          for (variant, shot) in shots.enumerated() {
            var bytes = shot
            for k in 0..<3 {
                let all = means.reduce(0) { $0 + $1[k] } / Double(means.count), by = all / max(means[variant][k], 1)
                for i in stride(from: k, to: bytes.count, by: 4) { bytes[i] = UInt8(max(0, min(255, (Double(bytes[i]) * by).rounded()))) }
            }
            guard let data = CGDataProvider(data: Data(bytes) as CFData),
                  let image = CGImage(width: 128, height: 128, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: 512, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: data, decode: nil, shouldInterpolate: false, intent: .defaultIntent),
                  writeCGImagePNG(image, to: "\(folder)/\(name.file)\(variant == 0 ? "" : "-\(variant + 1)").png") else { print("FAIL: \(name.file)"); return false }
            many += 1
          }
        }
        print("BAKED \(many) pictures of Classic")
        return true
    } catch { print("FAIL: \(error)"); return false }
}
