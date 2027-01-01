// ============================================================================
// Blockfall - PictureBrake (#368)
// Nothing flashes (docs/VISUAL_STYLE_GUIDE.md), also not when a player has the terminal and
// makes the day a millisecond long, jumps to another place in every frame, or calls ten
// thousand creatures that all light up when they are hit.
//
// The engine hands over a calm sky already. This is what stands behind it: it looks at the
// finished picture, whatever is in it, the way FlashMeter does, and as soon as a part of it
// begins to flash the whole picture can only change slowly, until it is quiet again. It runs
// when the engine says that anything goes in this world (bf_terminal_status.calm), so a normal
// game never pays for it. No command and no setting reaches it.
// ============================================================================
import Metal
import simd

final class PictureBrake {
    /// Off only where nobody can see the picture, to show what the check would catch.
    var changesCalmly = true
    /// For the checks: gets each finished frame. Nothing sets it during play.
    var frameDrawn: ((MTLCommandBuffer, MTLTexture) -> Void)?
    /// Is the picture held back right now? One or two frames old.
    var isBraking: Bool { control.contents().load(fromByteOffset: 4, as: Float.self) < 100 }

    static let across = 40, down = 25
    private let device: MTLDevice
    private let look: MTLComputePipelineState, decide: MTLComputePipelineState, paint: MTLRenderPipelineState
    private let places: MTLBuffer      // what each place of the picture has done lately
    private let control: MTLBuffer     // see Control in the shader
    private var picture: MTLTexture?
    private var shown: [MTLTexture] = []
    private var latest = 0
    private var running = false
    private var began = 0.0, last = 0.0

    private struct Uniforms {
        var now: Float, dt: Float
        var fresh: UInt32          // the first frame: there is nothing to compare with
        var guarded: UInt32
    }

    init?(_ device: MTLDevice) {
        guard let library = try? device.makeLibrary(source: Self.source, options: nil),
              let look = library.makeFunction(name: "brakeLook"),
              let decide = library.makeFunction(name: "brakeDecide"),
              let lookState = try? device.makeComputePipelineState(function: look),
              let decideState = try? device.makeComputePipelineState(function: decide),
              let places = device.makeBuffer(length: Self.across * Self.down * 80, options: .storageModeShared),
              let control = device.makeBuffer(length: 16, options: .storageModeShared) else { return nil }
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = library.makeFunction(name: "brakeCorners")
        d.fragmentFunction = library.makeFunction(name: "brakePaint")
        d.colorAttachments[0].pixelFormat = .bgra8Unorm
        d.colorAttachments[1].pixelFormat = .rgba16Float
        guard let paint = try? device.makeRenderPipelineState(descriptor: d) else { return nil }
        self.device = device
        self.look = lookState; self.decide = decideState; self.paint = paint
        self.places = places; self.control = control
        letGo()
    }

    /// Nothing special is going on in this world. The next time it starts anew.
    func letGo() {
        guard running || control.contents().load(fromByteOffset: 4, as: Float.self) == 0 else { return }
        running = false
        control.contents().storeBytes(of: 1e9, toByteOffset: 4, as: Float.self)
        picture = nil; shown = []      // three pictures as big as the screen
    }

    /// Paint the frame here instead of on the screen, and call `encode` after it.
    func canvas(like screen: MTLTexture) -> MTLTexture? {
        if let p = picture, p.width == screen.width, p.height == screen.height { return p }
        func make(_ format: MTLPixelFormat) -> MTLTexture? {
            let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: screen.width, height: screen.height, mipmapped: false)
            d.usage = [.renderTarget, .shaderRead]
            d.storageMode = .private
            return device.makeTexture(descriptor: d)
        }
        // A window that is being pulled bigger goes on with what it has: without pictures to
        // compare there would be one free flash for every size.
        guard let new = make(.bgra8Unorm), let a = make(.rgba16Float), let b = make(.rgba16Float) else { return nil }
        picture = new
        shown = [a, b]
        running = false
        return new
    }

    /// From the canvas to the screen, as calmly as it has to be. `now` in seconds.
    func encode(_ cmd: MTLCommandBuffer, to screen: MTLTexture, now: Double) {
        guard let picture, shown.count == 2 else { return }
        if !running { began = now; last = now }
        var u = Uniforms(now: Float(now - began), dt: Float(min(max(now - last, 0), 0.1)),
                         fresh: running ? 0 : 1, guarded: changesCalmly ? 1 : 0)
        last = now
        running = true
        if let enc = cmd.makeComputeCommandEncoder() {
            enc.setTexture(picture, index: 0)
            enc.setBuffer(places, offset: 0, index: 0)
            enc.setBuffer(control, offset: 0, index: 1)
            enc.setBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 2)
            enc.setComputePipelineState(look)
            enc.dispatchThreads(MTLSize(width: Self.across, height: Self.down, depth: 1),
                                threadsPerThreadgroup: MTLSize(width: 8, height: 5, depth: 1))
            enc.memoryBarrier(scope: .buffers)
            enc.setComputePipelineState(decide)
            enc.dispatchThreads(MTLSize(width: 1, height: 1, depth: 1), threadsPerThreadgroup: MTLSize(width: 1, height: 1, depth: 1))
            enc.endEncoding()
        }
        let pass = MTLRenderPassDescriptor()
        for (i, t) in [screen, shown[1 - latest]].enumerated() {
            pass.colorAttachments[i].texture = t
            pass.colorAttachments[i].loadAction = .dontCare
            pass.colorAttachments[i].storeAction = .store
        }
        if let enc = cmd.makeRenderCommandEncoder(descriptor: pass) {
            enc.setRenderPipelineState(paint)
            enc.setFragmentTexture(picture, index: 0)
            enc.setFragmentTexture(shown[latest], index: 1)
            enc.setFragmentBuffer(control, offset: 0, index: 0)
            enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
            enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
            enc.endEncoding()
        }
        latest = 1 - latest
        frameDrawn?(cmd, screen)
    }

    private static let source = """
    #include <metal_stdlib>
    using namespace metal;

    struct Uniforms { float now, dt; uint fresh, guarded; };

    // One of the 40 by 25 places of the picture: how bright it is, and how red. `turn` follows
    // the way the light is going, and a jump is a step of a tenth the other way.
    struct Signal { float turn; int up; float when[8]; };
    struct Place { Signal light, red; };

    struct Control {
        atomic_uint flashing;   // places that flash, counted anew in every frame
        float limit;            // how much of the light may change in a second
        float quiet;            // since when nothing flashes
        float unused;
    };

    // More than this many jumps in a second at one place is a flash too much. Three flashes are
    // six jumps, and what is still on its way when the brake goes on needs some room too.
    constant int TOO_MANY = 4;
    // So many of the 1000 places.
    constant uint TOO_BIG = 40;
    // A tenth up and a tenth down take half a second then: two flashes in a second at most.
    constant float SLOW = 0.4;
    constant float OFF = 1e9;

    static float3 toLight(float3 c) { return c * c * (c * 0.3 + 0.7); }     // about the screen's curve
    static float3 toScreen(float3 l) {
        // The inverse, two steps of Newton from a good start. Exact enough for 8 bits.
        float3 c = pow(max(l, 0.0), 1.0 / 2.25);
        for (int i = 0; i < 3; i++) { c -= (c * c * (c * 0.3 + 0.7) - l) / max(c * (c * 0.9 + 1.4), 1e-4); }
        return saturate(c);
    }

    static int follow(device Signal& s, float v, float step, bool dark, float now, bool fresh) {
        if (fresh) {
            s.turn = v; s.up = 0;
            for (int i = 0; i < 8; i++) { s.when[i] = -10; }
            return 0;
        }
        bool jump = false;
        if (s.up >= 0 && v > s.turn) { if (s.up == 1 || v - s.turn >= step) { jump = s.up == 0; s.up = 1; s.turn = v; } }
        else if (s.up <= 0 && v < s.turn) { if (s.up == -1 || s.turn - v >= step) { jump = s.up == 0; s.up = -1; s.turn = v; } }
        else if (s.up == 1 && s.turn - v >= step && (!dark || v < 0.8)) { jump = true; s.up = -1; s.turn = v; }
        else if (s.up == -1 && v - s.turn >= step && (!dark || s.turn < 0.8)) { jump = true; s.up = 1; s.turn = v; }
        int oldest = 0, n = 0;
        for (int i = 0; i < 8; i++) { if (s.when[i] < s.when[oldest]) { oldest = i; } }
        if (jump) { s.when[oldest] = now; }
        for (int i = 0; i < 8; i++) { if (now - s.when[i] < 1.0) { n++; } }
        return n;
    }

    kernel void brakeLook(texture2d<float, access::read> picture [[texture(0)]],
                          device Place* places [[buffer(0)]],
                          device Control& control [[buffer(1)]],
                          constant Uniforms& u [[buffer(2)]],
                          uint2 at [[thread_position_in_grid]]) {
        float2 size = float2(picture.get_width(), picture.get_height()) / float2(40, 25);
        float light = 0, red = 0;
        for (int i = 0; i < 64; i++) {
            float2 p = (float2(at) + (float2(i % 8, i / 8) + 0.5) / 8.0) * size;
            float3 c = toLight(picture.read(uint2(p)).rgb);
            light += dot(c, float3(0.2126, 0.7152, 0.0722));
            red += max(0.0, c.r - c.g - c.b);
        }
        device Place& place = places[at.y * 40 + at.x];
        int n = max(follow(place.light, light / 64, 0.1, true, u.now, u.fresh != 0),
                    follow(place.red, red / 64, 0.2, false, u.now, u.fresh != 0));
        if (n > TOO_MANY) { atomic_fetch_add_explicit(&control.flashing, 1, memory_order_relaxed); }
    }

    kernel void brakeDecide(device Control& control [[buffer(1)]], constant Uniforms& u [[buffer(2)]],
                            uint i [[thread_position_in_grid]]) {
        uint flashing = atomic_exchange_explicit(&control.flashing, 0, memory_order_relaxed);
        if (u.fresh != 0) { control.limit = OFF; control.quiet = u.now; return; }
        if (flashing > TOO_BIG) { control.limit = SLOW; control.quiet = u.now; return; }
        // Quiet for a second: let go, a bit more in every frame.
        if (control.limit < OFF && u.now - control.quiet > 1.0) {
            control.limit = control.limit > 100.0 ? OFF : control.limit * (1.0 + 5.0 * u.dt);
        }
    }

    struct Corner { float4 position [[position]]; };
    vertex Corner brakeCorners(uint i [[vertex_id]]) {
        return { float4(i == 1 ? 3.0 : -1.0, i == 2 ? 3.0 : -1.0, 0, 1) };
    }

    struct Painted { float4 screen [[color(0)]]; float4 kept [[color(1)]]; };
    fragment Painted brakePaint(Corner in [[stage_in]],
                                texture2d<float, access::read> picture [[texture(0)]],
                                texture2d<float, access::read> before [[texture(1)]],
                                device const float* control [[buffer(0)]],
                                constant Uniforms& u [[buffer(1)]]) {
        uint2 at = uint2(in.position.xy);
        float4 now = picture.read(at);
        float3 light = toLight(now.rgb);
        float limit = control[1];
        if (u.fresh != 0 || u.guarded == 0 || limit > 100.0) { return { now, float4(light, 1) }; }
        float3 was = before.read(at).rgb;
        float most = limit * u.dt;
        float3 out = was + clamp(light - was, -most, most);
        return { float4(toScreen(out), 1), float4(out, 1) };
    }
    """
}
