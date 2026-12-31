import Foundation
import Metal

// The looks under study (#362). A look is a second way to colour and light the same world:
// sky, distance, palette, sun, shade, water, glow, leaves and people. Blocks, saves and play
// never change. Look 0 is today's and stays the default: it compiles the very same shader
// text as before, because every line of a look sits behind BF_LOOK.
//
// To play in one: BF_LOOK=1 (or 2, or 3), or the default "gfxLook" set to that number.
extension Renderer {
    static let lookNames: [(name: String, line: String)] = [
        ("Today", "How Blockfall looks now."),
        ("Fresh Morning", "The whole world was just washed and the sun came out."),
        ("Honey Light", "It is always the warm hour before dinner."),
        ("Picture Book", "You walked into the pages of a painted book."),
    ]
    static func lookSlug(_ look: Int) -> String {
        lookNames[look].name.lowercased().replacingOccurrences(of: " ", with: "-")
    }
    static let look: Int = {
        let set = ProcessInfo.processInfo.environment["BF_LOOK"].flatMap { Int($0) }
            ?? UserDefaults.standard.integer(forKey: "gfxLook")
        return lookNames.indices.contains(set) ? set : 0
    }()
    static func lookOptions(_ look: Int) -> MTLCompileOptions? {
        guard look > 0 else { return nil }
        let o = MTLCompileOptions()
        o.preprocessorMacros = ["BF_LOOK": NSNumber(value: look)]
        return o
    }

    /// The sun, the sky and the distance, shared by the land and the people.
    static let lookCommon = """
#ifndef BF_LOOK
#define BF_LOOK 0
#endif
#if BF_LOOK > 0
// ---- shared by the scene and the entity shaders ------------------------------------
// Colours below are picked as they should appear on screen and turned into light here.
static float3 lkS(float r, float g, float b) {
    float3 c = float3(r, g, b);
    return c * (c * (c * 0.305306011 + 0.682171111) + 0.012522878);
}
static float lkLuma(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
static float lkHash(uint v) {
    v ^= v >> 17u; v *= 0xbf324c81u; v ^= v >> 11u; v *= 0x9f34a21du; v ^= v >> 16u;
    return float(v) * (1.0 / 4294967296.0);
}
static float lkNoise(float2 p) {
    int2 i = int2(floor(p)); float2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
    uint2 u = uint2(i + 40000);
    float a = lkHash(u.x * 1597u + u.y * 51749u),        b = lkHash((u.x + 1u) * 1597u + u.y * 51749u);
    float c = lkHash(u.x * 1597u + (u.y + 1u) * 51749u), d = lkHash((u.x + 1u) * 1597u + (u.y + 1u) * 51749u);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
static float lkNoise3(float3 p) {
    float3 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    uint3 u = uint3(int3(i) + 40000);
    uint h = u.x * 1597u + u.y * 51749u + u.z * 244944u;
    float x00 = mix(lkHash(h), lkHash(h + 1597u), f.x);
    float x10 = mix(lkHash(h + 51749u), lkHash(h + 51749u + 1597u), f.x);
    float x01 = mix(lkHash(h + 244944u), lkHash(h + 244944u + 1597u), f.x);
    float x11 = mix(lkHash(h + 244944u + 51749u), lkHash(h + 244944u + 51749u + 1597u), f.x);
    return mix(mix(x00, x10, f.y), mix(x01, x11, f.y), f.z);
}
// Three smooth noises for the price of one.
static float3 lkHash3(uint v) {
    v ^= v >> 17u; v *= 0xbf324c81u; v ^= v >> 11u; v *= 0x9f34a21du; v ^= v >> 16u;
    return float3(v & 1023u, (v >> 10u) & 1023u, (v >> 20u) & 1023u) * (1.0 / 1023.0);
}
static float3 lkNoise33(float3 p) {
    float3 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    uint3 u = uint3(int3(i) + 40000);
    uint h = u.x * 1597u + u.y * 51749u + u.z * 244944u;
    float3 x00 = mix(lkHash3(h), lkHash3(h + 1597u), f.x);
    float3 x10 = mix(lkHash3(h + 51749u), lkHash3(h + 51749u + 1597u), f.x);
    float3 x01 = mix(lkHash3(h + 244944u), lkHash3(h + 244944u + 1597u), f.x);
    float3 x11 = mix(lkHash3(h + 244944u + 51749u), lkHash3(h + 244944u + 51749u + 1597u), f.x);
    return mix(mix(x00, x10, f.y), mix(x01, x11, f.y), f.z);
}
// What today's tone curve turns a colour into, so every colour that has no pick of its own
// keeps its place in the new light.
static float3 lkLegacy(float3 c) {
    float3 x = c * 0.80;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

struct LkLight {
    float3 dir;                       // toward the sun
    float day, dusk, night;           // add up to 1
    float3 sun, sky, bounce;          // sunlight, light from the sky, light off the ground
    float3 zenith, mid, horizon, glow;
};
static LkLight lkLight(float3 sunDir) {
    LkLight L;
    L.dir = normalize(-sunDir);
    float e = L.dir.y;
    L.day = smoothstep(0.02, 0.36, e);
    L.night = 1.0 - smoothstep(-0.20, 0.0, e);
    L.dusk = max(0.0, 1.0 - L.day - L.night);
    float up = smoothstep(-0.05, 0.04, e);
#define LK_AT(d, s, n) ((d) * L.day + (s) * L.dusk + (n) * L.night)
#if BF_LOOK == 1      // Fresh Morning
    L.sun     = LK_AT(lkS(1.00, 0.96, 0.84) * 1.10, lkS(1.00, 0.76, 0.50) * 1.55, float3(0.0)) * up;
    L.sky     = LK_AT(lkS(0.66, 0.80, 1.00) * 0.62, lkS(0.66, 0.68, 0.96) * 0.62, lkS(0.38, 0.52, 0.92) * 0.30);
    L.bounce  = LK_AT(lkS(0.66, 0.72, 0.62) * 0.55, lkS(0.78, 0.60, 0.58) * 0.50, lkS(0.30, 0.36, 0.60) * 0.22);
    L.zenith  = LK_AT(lkS(0.13, 0.46, 0.92), lkS(0.24, 0.45, 0.82), lkS(0.05, 0.09, 0.25));
    L.mid     = LK_AT(lkS(0.40, 0.73, 0.98), lkS(0.66, 0.74, 0.92), lkS(0.11, 0.18, 0.40));
    L.horizon = LK_AT(lkS(0.70, 0.87, 0.98), lkS(1.00, 0.82, 0.70), lkS(0.21, 0.30, 0.52));
    L.glow    = LK_AT(lkS(0.92, 0.95, 0.94), lkS(1.00, 0.74, 0.46), lkS(0.30, 0.38, 0.62));
#elif BF_LOOK == 2    // Honey Light
    L.sun     = LK_AT(lkS(1.00, 0.90, 0.70) * 1.30, lkS(1.00, 0.74, 0.46) * 1.80, float3(0.0)) * up;
    L.sky     = LK_AT(lkS(0.78, 0.77, 0.96) * 0.58, lkS(0.64, 0.62, 0.92) * 0.60, lkS(0.42, 0.44, 0.80) * 0.28);
    L.bounce  = LK_AT(lkS(0.90, 0.72, 0.52) * 0.55, lkS(0.92, 0.58, 0.44) * 0.50, lkS(0.36, 0.32, 0.50) * 0.22);
    L.zenith  = LK_AT(lkS(0.36, 0.60, 0.82), lkS(0.36, 0.43, 0.70), lkS(0.08, 0.07, 0.21));
    L.mid     = LK_AT(lkS(0.72, 0.82, 0.84), lkS(0.84, 0.64, 0.68), lkS(0.18, 0.15, 0.34));
    L.horizon = LK_AT(lkS(0.99, 0.90, 0.72), lkS(1.00, 0.79, 0.54), lkS(0.36, 0.28, 0.44));
    L.glow    = LK_AT(lkS(1.00, 0.86, 0.56), lkS(1.00, 0.64, 0.30), lkS(0.42, 0.34, 0.50));
#else                 // Picture Book
    L.sun     = LK_AT(lkS(1.00, 0.95, 0.80) * 1.12, lkS(1.00, 0.70, 0.52) * 1.75, float3(0.0)) * up;
    L.sky     = LK_AT(lkS(0.58, 0.62, 0.94) * 0.66, lkS(0.60, 0.48, 0.88) * 0.66, lkS(0.36, 0.42, 0.86) * 0.32);
    L.bounce  = LK_AT(lkS(0.66, 0.60, 0.72) * 0.55, lkS(0.80, 0.50, 0.66) * 0.50, lkS(0.30, 0.30, 0.58) * 0.24);
    L.zenith  = LK_AT(lkS(0.24, 0.62, 0.80), lkS(0.35, 0.29, 0.62), lkS(0.09, 0.10, 0.28));
    L.mid     = LK_AT(lkS(0.52, 0.81, 0.85), lkS(0.86, 0.48, 0.64), lkS(0.17, 0.20, 0.42));
    L.horizon = LK_AT(lkS(0.97, 0.94, 0.82), lkS(1.00, 0.78, 0.58), lkS(0.32, 0.32, 0.56));
    L.glow    = LK_AT(lkS(1.00, 0.95, 0.76), lkS(1.00, 0.70, 0.44), lkS(0.40, 0.40, 0.62));
#endif
    return L;
}

// The colour of the far distance along a ray. The sky uses the same function at and below
// the horizon, so land and sky meet without a seam and there is no band under the sky.
static float3 lkFar(LkLight L, float3 ray) {
    float2 a = normalize(ray.xz + 1e-5), b = normalize(L.dir.xz + 1e-5);
    float toward = pow(clamp(dot(a, b) * 0.5 + 0.5, 0.0, 1.0), 5.0);
    return mix(L.horizon, L.glow, toward * mix(0.35, 0.85, L.dusk));
}
static float lkHaze(float dist, float y) {
#if BF_LOOK == 1
    float a = 1.0 - exp(-pow(dist / 330.0, 1.7));
    a = max(a, smoothstep(230.0, 370.0, dist));
#elif BF_LOOK == 2
    float a = 1.0 - exp(-pow(dist / 235.0, 1.35));
    a = clamp(a * (1.0 + 0.5 * exp(-max(y - 6.0, 0.0) * 0.12)), 0.0, 1.0);
    a = max(a, smoothstep(220.0, 370.0, dist));
#else
    float a = 1.0 - exp(-pow(dist / 260.0, 1.45));
    a = max(a, smoothstep(230.0, 370.0, dist));
#endif
    return a;
}

// Sunlight on a surface: lk 0..1 is how squarely it faces the sun, vis how much reaches it.
static float3 lkLit(LkLight L, float3 n, float facing, float vis, float skyLight, float blockLight, float ao) {
#if BF_LOOK == 3
    // Painted steps: full light, half light, shade, with soft edges between them.
    float s = facing * vis;
    s = 0.46 * smoothstep(0.06, 0.16, s) + 0.54 * smoothstep(0.46, 0.60, s);
    ao = mix(0.62, 1.0, smoothstep(0.25, 0.70, ao));
#else
    float s = facing * vis;
    ao = mix(0.50, 1.0, ao);
#endif
    float3 amb = mix(L.bounce, L.sky, n.y * 0.5 + 0.5) * (abs(n.x) > 0.7 ? 0.92 : 1.0);
    float open = skyLight * sqrt(skyLight);
    float3 torch = lkS(1.00, 0.78, 0.46) * blockLight * blockLight * 1.15 * (1.0 - 0.75 * open * L.day);
    return (amb * (0.04 + 0.96 * open) + torch) * ao + L.sun * s * mix(0.75, 1.0, ao);
}

// The Grey, one idea per look. `c` is the finished colour, `light` how bright its light was.
static float3 lkGrey(float3 c, float sat, float3 wp, float3 n, float dist) {
    float s = sat * sqrt(sat);
    if (s > 0.995) return c;
    float l = sqrt(clamp(lkLuma(c), 0.0, 1.0));       // about as bright as it looks
#if BF_LOOK == 1        // asleep under a silver mist
    l = 0.28 + 0.62 * l;
    float3 g = l * l * lkS(0.86, 0.93, 1.00) * 1.10;
    g = mix(g, c * 0.8, 0.10);
#elif BF_LOOK == 2      // an old faded photograph
    l = 0.24 + 0.66 * l;
    float3 g = l * l * lkS(1.00, 0.93, 0.85) * 1.05;
    g = mix(g, c * 0.8, 0.08);
#else                   // a page that has not been coloured in yet
    l = 0.30 + 0.58 * l;
    float2 uv = abs(n.y) > 0.7 ? wp.xz : float2(wp.x + wp.z, wp.y);
    float a = (uv.x + uv.y) * 2.6 + lkNoise(uv * 0.7) * 1.4;      // pencil strokes in the shade
    float thin = fwidth(a);
    float stroke = 1.0 - smoothstep(0.10, 0.10 + max(thin, 0.05) * 1.5, abs(fract(a) - 0.5));
    stroke *= (1.0 - smoothstep(0.10, 0.34, thin)) * (1.0 - smoothstep(0.50, 0.66, l)) * (0.5 + 0.5 * lkNoise(uv * 1.9));
    float3 g = l * l * lkS(1.00, 0.985, 0.95) * 1.16 * (1.0 - 0.26 * stroke);
#endif
    return mix(g, c, s);
}
#endif
"""

    /// What each block is made of.
    static let lookMaterial = """
// Ground that fills the screen gets three greens, drifting over tens of blocks.
static float3 lkGrass(float2 xz) {
    float a = lkNoise(xz * 0.045), b = lkNoise(xz * 0.013 + 7.0);
#if BF_LOOK == 1
    float3 c = mix(lkS(0.30, 0.60, 0.38), lkS(0.42, 0.69, 0.38), smoothstep(0.2, 0.8, a));
    return mix(c, lkS(0.58, 0.74, 0.40), smoothstep(0.55, 0.85, b) * 0.65);
#elif BF_LOOK == 2
    float3 c = mix(lkS(0.34, 0.57, 0.36), lkS(0.45, 0.67, 0.39), smoothstep(0.2, 0.8, a));
    return mix(c, lkS(0.68, 0.72, 0.42), smoothstep(0.50, 0.85, b) * 0.70);
#else
    float3 c = mix(lkS(0.25, 0.56, 0.47), lkS(0.35, 0.64, 0.47), smoothstep(0.42, 0.56, a));
    return mix(c, lkS(0.56, 0.73, 0.48), smoothstep(0.60, 0.68, b) * 0.75);
#endif
}
static float3 lkMaterial(uint m) {
#if BF_LOOK == 1
    switch (m) {
        case 1u:  return lkS(0.45, 0.71, 0.34);
        case 2u:  return lkS(0.76, 0.63, 0.50);
        case 3u:  return lkS(0.69, 0.72, 0.77);
        case 4u:  return lkS(0.80, 0.66, 0.50);
        case 5u:  return lkS(0.33, 0.62, 0.30);
        case 6u:  return lkS(0.96, 0.89, 0.70);
        case 8u:  return lkS(0.76, 0.78, 0.83);
        case 10u: return lkS(0.64, 0.67, 0.73);
        case 21u: return lkS(0.55, 0.42, 0.33);
        case 22u: return lkS(0.93, 0.92, 0.87);
        case 23u: return lkS(0.92, 0.84, 0.68);
        case 24u: return lkS(0.90, 0.50, 0.42);
        case 27u: return lkS(0.58, 0.77, 0.38);
        case 48u: return lkS(0.20, 0.48, 0.38);
        case 49u: return lkS(0.48, 0.36, 0.30);
    }
#elif BF_LOOK == 2
    switch (m) {
        case 1u:  return lkS(0.55, 0.63, 0.29);
        case 2u:  return lkS(0.77, 0.62, 0.48);
        case 3u:  return lkS(0.72, 0.71, 0.75);
        case 4u:  return lkS(0.70, 0.56, 0.44);
        case 5u:  return lkS(0.34, 0.56, 0.32);
        case 6u:  return lkS(0.95, 0.83, 0.60);
        case 8u:  return lkS(0.79, 0.77, 0.80);
        case 10u: return lkS(0.67, 0.65, 0.69);
        case 21u: return lkS(0.50, 0.35, 0.26);
        case 22u: return lkS(0.92, 0.87, 0.77);
        case 23u: return lkS(0.86, 0.77, 0.62);
        case 24u: return lkS(0.80, 0.42, 0.30);
        case 27u: return lkS(0.66, 0.70, 0.34);
        case 48u: return lkS(0.29, 0.41, 0.28);
        case 49u: return lkS(0.43, 0.30, 0.24);
    }
#else
    switch (m) {
        case 1u:  return lkS(0.42, 0.69, 0.46);
        case 2u:  return lkS(0.76, 0.56, 0.52);
        case 3u:  return lkS(0.68, 0.70, 0.80);
        case 4u:  return lkS(0.84, 0.65, 0.50);
        case 5u:  return lkS(0.24, 0.57, 0.47);
        case 6u:  return lkS(0.98, 0.88, 0.68);
        case 8u:  return lkS(0.78, 0.77, 0.86);
        case 10u: return lkS(0.62, 0.62, 0.75);
        case 21u: return lkS(0.52, 0.36, 0.38);
        case 22u: return lkS(0.96, 0.92, 0.86);
        case 23u: return lkS(0.95, 0.82, 0.64);
        case 24u: return lkS(0.93, 0.47, 0.43);
        case 27u: return lkS(0.50, 0.70, 0.42);
        case 48u: return lkS(0.17, 0.43, 0.46);
        case 49u: return lkS(0.45, 0.31, 0.35);
    }
#endif
    return lkLegacy(materialColor(m));
}
"""

    /// Land, water and sky.
    static let lookScene = """
static float lkOcc(texture3d<uint, access::read> occ, constant WaterUniforms& wu, float3 p) {
    int3 dims = int3(wu.voxDims.xyz), o = int3(round(wu.voxOrigin.xyz));
    int3 v = int3(floor(p)) - o;
    if (any(v < 0) || any(v >= dims)) return 0.0;
    return occ.read(uint3(uint((v.x + o.x) & (dims.x - 1)), uint(v.y), uint((v.z + o.z) & (dims.z - 1)))).r != 0u
        ? 1.0 : 0.0;
}
constant float3 LK_NORMAL[6] = { float3(1,0,0), float3(-1,0,0), float3(0,1,0), float3(0,-1,0), float3(0,0,1), float3(0,0,-1) };
#if BF_LOOK == 1
constant float LK_MARCH = 14.0;
#elif BF_LOOK == 2
constant float LK_MARCH = 20.0;
#else
constant float LK_MARCH = 14.0;
#endif

// How much sun reaches a point: the same march through the world as today, let run further.
static float lkSunVis(texture3d<uint, access::read> occ, texture3d<uint, access::read> coarse,
                      constant WaterUniforms& wu, LkLight L, float3 wp, float3 n, float dist) {
    if (wu.shadowScale < 0.5 || L.dir.y < -0.05) return 1.0;
    float3 p = wp + n * 0.25;
    float far = 1.0 - smoothstep(96.0, 124.0, dist);     // the grid ends about 128 blocks out
    if (far <= 0.0) return 1.0;
    float len = max(wu.voxOrigin.w, LK_MARCH);
#if BF_LOOK == 3
    // A shadow edge cut by hand: the point it is taken at wanders a little.
    float2 q = abs(n.y) > 0.5 ? wp.xz : float2(wp.x + wp.z, wp.y);
    float w = lkNoise(q * 2.2) - 0.5, w2 = lkNoise(q * 2.2 + 31.0) - 0.5;
    // It stays in its own block of air, or it would find shade inside the next wall.
    float3 to = p + (abs(n.y) > 0.5 ? float3(w, 0, w2) : float3(w * (1.0 - abs(n.x)), w2, w * (1.0 - abs(n.z)))) * 0.46;
    p = clamp(to, floor(p) + 0.03, floor(p) + 0.97);
#endif
    float v = marchSunOcclusion(occ, coarse, wu.voxOrigin.xyz, wu.voxDims.xyz, p, L.dir, len);
    return mix(1.0, v, far);
}

fragment float4 fmain(VOut in [[stage_in]],
                      constant WaterUniforms& wu [[buffer(2)]],
                      constant WindUniforms& wind [[buffer(3)]],
                      texture3d<uint, access::read> occ    [[texture(0)]],
                      texture3d<uint, access::read> occCoarse [[texture(1)]]) {
    uint mat = in.material;
    if (mat == 9u || mat == 25u || mat == 26u) discard_fragment();   // drawn by the water pass
    bool farLod = in.lod > 0.5;
    bool glows = (mat==7u||mat==32u||mat==34u||mat==35u||mat==40u);
    float3 n = LK_NORMAL[min(in.faceNorm, 5u)];
    float3 rel = in.worldPos - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    LkLight L = lkLight(wu.sunDirTime.xyz);

    // ---- colour: the hand-drawn surfaces stay, on a new palette ----
    float3 detail = farLod ? float3(1.0) : blockDetail(in.worldPos, in.faceNorm, mat, dist);
    float3 col = in.color * detail;
    if (mat == 1u) {
        float3 grass = lkGrass(in.worldPos.xz);
        if (n.y > 0.5 || farLod) {
            col = grass * detail;
        } else {
            float3 bank = lkMaterial(2u) * blockDetail(in.worldPos, in.faceNorm, 2u, dist);
            float2 uv = faceUV(in.worldPos, in.faceNorm);
            float along = abs(n.x) > 0.5 ? in.worldPos.z : in.worldPos.x;
            // Turf rolls over the edge in wide soft folds and leaves a little shade under itself.
            float fold = abs(sin(along * 2.1 + lkNoise(float2(along * 0.5, 3.0)) * 4.0));
            float hang = 0.60 + 0.16 * (1.0 - sqrt(fold)) + 0.06 * lkNoise(float2(along * 1.3, 0.7));
            float up = fract(in.worldPos.y);
            bank *= 1.0 - 0.28 * smoothstep(hang - 0.20, hang, up);
            col = mix(bank, grass * mix(0.82, 1.0, smoothstep(hang, 1.0, up)), smoothstep(hang, hang + 0.05, up));
        }
    }
#if BF_LOOK == 3
    // Brush strokes: long, faint and always along the surface.
    {
        float2 q = abs(n.y) > 0.5 ? in.worldPos.xz : float2(in.worldPos.x + in.worldPos.z, in.worldPos.y);
        float near = 1.0 - smoothstep(30.0, 110.0, dist);
        col *= 1.0 + near * 0.16 * (lkNoise(float2(q.x * 0.9 + q.y * 0.5, q.y * 5.0 - q.x * 2.2)) - 0.5);
    }
#endif
    if (glows) {
        col = lkLegacy(in.color * detail) * 1.9;
    } else {
        float facing = dot(n, L.dir);
        float open = smoothstep(0.20, 0.70, in.lk.x);
        float vis = 0.0;
        if (facing > 0.0 && open > 0.0) {
            vis = farLod ? 1.0 : lkSunVis(occ, occCoarse, wu, L, in.worldPos, n, dist) * open;
        }
        if (wu.shadowScale > 1.5) return float4(float3(facing > 0.0 ? vis : 0.0), 1.0);
        // Level ground still catches a low sun, or every evening would be dark underfoot.
        float lift = n.y > 0.5 ? max(facing, 0.0) * 0.62 + 0.38 : max(facing, 0.0);
        col *= lkLit(L, n, lift, vis, in.lk.x, in.lk.y, in.ao);
        if (wind.rainStrength > 0.01) col *= 1.0 - wind.rainStrength * (n.y > 0.5 ? 0.18 : 0.06);
    }
    col = lkGrey(col, in.sat, in.worldPos, n, dist);

    if (wu.underwater > 0.5) {
        float keep = max(mix(1.0, exp(-0.018 * dist), smoothstep(4.0, 14.0, dist)), 0.50);
        return float4(mix(lkS(0.30, 0.62, 0.78) * (0.15 + 0.85 * L.day), col, keep), 1.0);
    }
    return float4(mix(col, lkFar(L, ray), lkHaze(dist, in.worldPos.y)), 1.0);
}

// ---- water: see-through at the edge, deeper colour further in, foam where it meets land ----
float3 evalSkyColor(float3 ray, float3 sd, float t, float clk, float cloudsOn, float weatherPack, float2 pixelCoord);

fragment float4 waterFmain(VOut in [[stage_in]],
                           constant WaterUniforms& wu [[buffer(2)]],
                           constant WindUniforms& wind [[buffer(3)]],
                           texture3d<uint, access::read> occ    [[texture(0)]],
                           texture3d<uint, access::read> occCoarse [[texture(1)]]) {
    LkLight L = lkLight(wu.sunDirTime.xyz);
    float3 rel = in.worldPos - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    if (in.material == 25u || in.material == 26u) {
        float3 tint = in.material == 26u ? lkS(0.45, 0.82, 0.86) : lkS(0.86, 0.95, 0.99);
        float a = in.material == 26u ? 0.50 : 0.26;
        return float4(tint * (0.25 + 0.75 * in.lk.x) * (0.25 + 0.75 * L.day + 0.6 * L.dusk), a);
    }
    if (in.material != 9u) discard_fragment();
    bool top = in.faceNorm == 2u;
    float t = wu.wallClockSecs;
    float2 xz = in.worldPos.xz;

#if BF_LOOK == 1
    float3 deep = lkS(0.08, 0.50, 0.78), shallow = lkS(0.38, 0.84, 0.86);
#elif BF_LOOK == 2
    float3 deep = lkS(0.20, 0.44, 0.52), shallow = lkS(0.56, 0.72, 0.62);
#else
    float3 deep = lkS(0.13, 0.47, 0.66), shallow = lkS(0.36, 0.74, 0.76);
#endif
    float near = 1.0 - smoothstep(70.0, 118.0, dist);
    float depth = 1.0, foam = 0.0;
    float2 cc = floor(xz - 0.5) + 0.5, cf = smoothstep(0.0, 1.0, fract(xz - 0.5));
    if (near > 0.0) {
        float3 p = float3(xz.x, floor(in.worldPos.y - 0.2) + 0.5, xz.y);
        // How deep, from the ground under the four nearest columns, so the bed has no hard steps.
        float dd[4];
        for (int i = 0; i < 4; ++i) {
            float3 q = float3(cc.x + float(i & 1), p.y, cc.y + float(i >> 1));
            float d1 = 1.0 - lkOcc(occ, wu, q - float3(0, 1, 0)), d2 = 1.0 - lkOcc(occ, wu, q - float3(0, 2, 0));
            dd[i] = (1.0 - lkOcc(occ, wu, q)) * d1 * (0.55 + 0.45 * d2);
        }
        depth = mix(1.0, mix(mix(dd[0], dd[1], cf.x), mix(dd[2], dd[3], cf.x), cf.y), near);
        if (top) {
            // Distance to the nearest bank, from the land in the four next blocks.
            float2 f = fract(xz);
            float bank = 1.0;
            if (lkOcc(occ, wu, p + float3(1, 0, 0)) > 0.5) bank = min(bank, 1.0 - f.x);
            if (lkOcc(occ, wu, p - float3(1, 0, 0)) > 0.5) bank = min(bank, f.x);
            if (lkOcc(occ, wu, p + float3(0, 0, 1)) > 0.5) bank = min(bank, 1.0 - f.y);
            if (lkOcc(occ, wu, p - float3(0, 0, 1)) > 0.5) bank = min(bank, f.y);
            float lap = 0.13 + 0.07 * sin(t * 1.3 + xz.x * 0.8 + xz.y * 0.6) + 0.22 * (lkNoise(xz * 3.0 + t * 0.2) - 0.5);
            foam = (1.0 - smoothstep(lap, lap + 0.07, bank)) * near;
        }
    }
    float3 base = mix(shallow, deep, depth);
    float vis = top ? lkSunVis(occ, occCoarse, wu, L, in.worldPos, float3(0, 1, 0), dist) : 0.6;
    float3 light = L.sky * 1.15 + L.sun * 0.72 * vis;
    float3 col = base * light * (0.15 + 0.85 * in.lk.x);
    float alpha = mix(0.34, 0.80, depth);
    if (top) {
        float calm = 1.0 - smoothstep(20.0, 120.0, dist);
        float2 a = xz * 0.9 + float2(t * 0.35, t * 0.20), b = xz * 2.3 - float2(t * 0.30, t * 0.42);
        float e = 0.18;
        float h0 = lkNoise(a) + 0.4 * lkNoise(b);
        float hx = lkNoise(a + float2(e, 0)) + 0.4 * lkNoise(b + float2(e, 0));
        float hz = lkNoise(a + float2(0, e)) + 0.4 * lkNoise(b + float2(0, e));
        float3 n = normalize(float3((h0 - hx) * 0.55, 1.0, (h0 - hz) * 0.55) * float3(calm * 0.8 + 0.2, 1, calm * 0.8 + 0.2));
        float3 r = reflect(ray, n); r.y = max(r.y, 0.02); r = normalize(r);
        float fres = 0.03 + 0.97 * pow(1.0 - max(dot(-ray, n), 0.0), 5.0);
#if BF_LOOK == 1
        float mirror = clamp(fres * 1.05 + 0.06, 0.0, 0.80);
        float3 sky = evalSkyColor(r, wu.sunDirTime.xyz, wu.sunDirTime.w, t, 1.0, wu.weatherPack, float2(0.0));
#else
        float mirror = clamp(fres * 0.95 + 0.05, 0.0, 0.70);
        float3 sky = evalSkyColor(r, wu.sunDirTime.xyz, wu.sunDirTime.w, t, 0.0, wu.weatherPack, float2(0.0));
#endif
        sky *= min(1.0, 1.1 / max(max(sky.r, max(sky.g, sky.b)), 1e-3));
        col = mix(col, sky, mirror * wu.reflectScale);
        alpha = max(alpha, mirror);
        float glint = max(dot(r, L.dir), 0.0);
#if BF_LOOK == 1
        float sparkle = pow(glint, 420.0) * 3.0 + pow(glint, 60.0) * step(0.80, lkNoise(xz * 5.0 + t * 0.9)) * 0.7;
#elif BF_LOOK == 2
        float sparkle = pow(glint, 90.0) * 1.6 + pow(glint, 14.0) * 0.28;
#else
        float sparkle = smoothstep(0.55, 0.62, lkNoise(float2(xz.x * 0.8, xz.y * 3.2) + t * 0.25)) * 0.10
                      + smoothstep(0.990, 0.994, glint) * 0.9;
#endif
        col = mix(col, min(L.glow * 1.5, 1.6), clamp(sparkle * vis * 0.8, 0.0, 1.0));
        alpha = clamp(alpha + sparkle * vis * 0.5, 0.0, 1.0);
        float3 white = lkS(0.96, 0.98, 1.0) * (L.sky * 1.2 + L.sun * 0.75 * vis);
        col = mix(col, white, foam * 0.90);
        alpha = mix(alpha, 0.92, foam);
    }
    float sat = clamp(in.sat, 0.85, 1.0);                // one sea everywhere, as today
    col = mix(float3(lkLuma(col)) * lkS(0.86, 0.92, 1.0), col, sat);
    float haze = lkHaze(dist, in.worldPos.y);
    return float4(mix(col, lkFar(L, ray), haze), mix(alpha, 1.0, haze));
}

struct SkyUniforms { float4 sunDirTime; float4 camRight; float4 camUp; float4 camFwd; };
struct SkyVOut { float4 position [[position]]; float2 ndc; };
vertex SkyVOut skyVmain(uint vid [[vertex_id]], constant SkyUniforms& su [[buffer(0)]]) {
    float2 pos = vid == 0u ? float2(-1, -1) : (vid == 1u ? float2(3, -1) : float2(-1, 3));
    SkyVOut o; o.position = float4(pos, 1.0, 1.0); o.ndc = pos; return o;   // drawn last, behind everything
}

// Clouds are bunches of round puffs on a flat base, placed around the sky in rings. x is how
// lit, y how solid, z how near the outline. Only what is near a puff is worked out.
static float3 lkClouds(float3 ray, float3 sun, float clk, float cover) {
    float az = atan2(ray.x, ray.z) / 6.2831853 + 0.5;
    float sunAz = atan2(sun.x, sun.z) / 6.2831853 + 0.5;
    float3 best = float3(0.0);
    const float ringEl[3] = { 0.085, 0.25, 0.50 };
    const float ringN[3]  = { 19.0, 11.0, 7.0 };
    const float ringR[3]  = { 0.085, 0.125, 0.150 };
    for (int r = 2; r >= 0; --r) {
        if (abs(ray.y - ringEl[r]) > ringR[r] * 2.2) continue;
        float N = ringN[r];
        float u = az * N + clk * 0.0012 * N * (0.4 + 0.3 * float(r));
        float ring = 6.2831853 / N * sqrt(max(1.0 - ray.y * ray.y, 0.05));   // width of one cell
        float cell = floor(u);
        for (int k = -1; k <= 1; ++k) {
            float c = cell + float(k);
            uint id = uint(int(c) % int(N) + int(N)) % uint(N) + uint(r) * 71u;
            if (lkHash(id * 7919u + 13u) > 0.30 + cover * 0.75) continue;
            float j1 = lkHash(id * 104729u + 3u), j2 = lkHash(id * 1299709u + 5u), j3 = lkHash(id * 15485863u + 11u);
            float size = ringR[r] * mix(0.62, 1.15, j1);
            float2 p = float2((u - (c + 0.5 + (j2 - 0.5) * 0.5)) * ring,
                              ray.y - (ringEl[r] + (j3 - 0.5) * ringR[r] * 0.9)) / size;
            if (abs(p.x) > 3.7 || p.y > 1.5 || p.y < -0.75) continue;
#if BF_LOOK == 2
            p.x *= 0.66; p.y *= 1.30;
            p += (float2(lkNoise(p * 2.0 + j1 * 40.0), lkNoise(p * 2.0 + j2 * 40.0 + 9.0)) - 0.5) * 0.60;
#else
            p += (float2(lkNoise(p * 3.6 + j1 * 40.0), lkNoise(p * 3.6 + j2 * 40.0 + 9.0)) - 0.5) * 0.20;
#endif
            float top = -1.0, sum = 0.0; float2 bend = float2(0.0);
            for (int i = 0; i < 7; ++i) {
                float a = float(i) / 6.0 * 2.0 - 1.0;                 // -1..1 along the base
                float q = lkHash(id * 31u + uint(i) * 977u);
                float rad = mix(0.30, 0.66, (1.0 - a * a) * (0.55 + 0.45 * q));
                float2 ctr = float2(a * 1.25, -0.30 + rad * 0.62 + (1.0 - abs(a)) * 0.22 * q);
                float2 d = p - ctr;
                float h = rad * rad - dot(d, d);
                top = max(top, h);
                float w = exp(h * 26.0);                             // puffs run into each other
                bend += d / rad * w; sum += w;
            }
#if BF_LOOK == 2
            float solid = smoothstep(-0.06, 0.26, top) * smoothstep(-0.62, -0.18, p.y);
#else
            float solid = smoothstep(0.0, 0.035, top) * smoothstep(-0.42, -0.34, p.y);
#endif
            if (solid <= best.y) continue;
            bend /= max(sum, 1e-4); bend /= max(length(bend), 1.0);
            float side = 0.25 * sin(6.2831853 * (sunAz - az));
            float2 toSun = normalize(float2(side * 5.0, sun.y - ray.y + 0.35));
            float3 nrm = float3(bend, sqrt(max(1.0 - dot(bend, bend), 0.0)));
            float lit = clamp(0.42 + 0.42 * dot(nrm.xy, toSun) + 0.16 * nrm.z + 0.24 * p.y, 0.0, 1.0);
            best = float3(lit, solid, clamp(top * 6.0, 0.0, 1.0));
        }
    }
    return best;
}

float3 evalSkyColor(float3 ray, float3 sd, float t, float clk, float cloudsOn, float weatherPack, float2 pixelCoord) {
    LkLight L = lkLight(sd);
    float y = max(ray.y, 0.0);
    float3 far = lkFar(L, ray);
#if BF_LOOK == 1
    float3 sky = mix(far, L.mid, smoothstep(0.0, 0.22, y));
    sky = mix(sky, L.zenith, smoothstep(0.10, 0.80, y));
#elif BF_LOOK == 2
    float3 sky = mix(far, L.mid, smoothstep(0.02, 0.34, y));
    sky = mix(sky, L.zenith, smoothstep(0.22, 0.95, y));
#else
    // Broad washes of paint that run into each other unevenly.
    float az = atan2(ray.x, ray.z);
    float run = (lkNoise3(ray * float3(3.0, 9.0, 3.0)) - 0.5) * 0.10 + (lkNoise3(ray * float3(9.0, 34.0, 9.0)) - 0.5) * 0.035;
    float yy = max(y + run * smoothstep(0.0, 0.10, y), 0.0);
    float3 sky = mix(far, L.mid, 0.55 * smoothstep(0.035, 0.075, yy) + 0.45 * smoothstep(0.12, 0.20, yy));
    sky = mix(sky, L.zenith, 0.40 * smoothstep(0.27, 0.36, yy) + 0.35 * smoothstep(0.46, 0.58, yy) + 0.25 * smoothstep(0.68, 0.86, yy));
#endif
    int precip = int(weatherPack * 0.5 + 0.25);
    float cover = clamp((weatherPack - float(precip) * 2.0) / 0.98, 0.0, 1.0);
    float grey = max(smoothstep(0.62, 0.95, cover) * 0.8, precip > 0 ? 0.75 : 0.0);

    // ---- sun, moon and stars ----
    float up = smoothstep(-0.10, 0.02, L.dir.y);
    float s = dot(ray, L.dir);
#if BF_LOOK == 1
    sky += L.glow * (pow(max(s, 0.0), 24.0) * 0.12 + pow(max(s, 0.0), 220.0) * 0.30) * up;
    sky = mix(sky, lkS(1.0, 0.98, 0.90) * 2.4, smoothstep(0.9978, 0.9984, s) * up);
#elif BF_LOOK == 2
    sky = mix(sky, L.glow * 1.10, (pow(max(s, 0.0), 6.0) * 0.38 + pow(max(s, 0.0), 60.0) * 0.45) * up);
    sky = mix(sky, mix(lkS(1.0, 0.95, 0.78) * 2.2, lkS(1.0, 0.80, 0.46) * 1.9, L.dusk), smoothstep(0.9946, 0.9962, s) * up);
#else
    sky = mix(sky, L.glow, (0.30 * smoothstep(0.955, 0.962, s + run * 0.05) + 0.35 * smoothstep(0.984, 0.987, s + run * 0.03)) * up);
    sky = mix(sky, mix(lkS(1.0, 0.95, 0.72), lkS(1.0, 0.62, 0.42), L.dusk) * 1.12, smoothstep(0.9950, 0.9956, s + run * 0.004) * up);
#endif
    if (L.night > 0.01) {
        float m = dot(ray, -L.dir);
        sky += lkS(0.55, 0.65, 0.95) * smoothstep(0.95, 1.0, m) * 0.10 * L.night;
        float craters = smoothstep(0.45, 0.75, noise2((ray.xz + L.dir.xz) * 150.0));
        sky = mix(sky, mix(lkS(0.98, 0.98, 0.94), lkS(0.80, 0.84, 0.92), craters * 0.6) * 1.1, smoothstep(0.9962, 0.9970, m) * L.night);
        float2 g = ray.xz / max(ray.y, 0.12) * 34.0;
        uint2 c = uint2(int2(floor(g)) + 4000);
        float h = lkHash(c.x * 3141u ^ c.y * 16183u);
        float2 at = fract(g) - 0.5;
        sky += (1.0 - smoothstep(0.02, 0.16, length(at))) * step(0.965, h) * smoothstep(0.10, 0.25, ray.y) * L.night * 0.9;
    }

    if (cloudsOn > 0.0 && cover > 0.02 && ray.y > 0.0) {
        float3 c = lkClouds(ray, L.dir, clk, cover);
        if (c.y > 0.0) {
#if BF_LOOK == 1
            float3 lit = lkS(1.00, 1.00, 1.00) * L.day * 1.02 + lkS(1.00, 0.86, 0.76) * L.dusk + lkS(0.34, 0.42, 0.62) * L.night;
            float3 dim = lkS(0.68, 0.81, 0.94) * L.day + lkS(0.72, 0.60, 0.76) * L.dusk + lkS(0.16, 0.22, 0.42) * L.night;
            float k = smoothstep(0.18, 0.78, c.x);
#elif BF_LOOK == 2
            float3 lit = lkS(1.00, 0.95, 0.84) * L.day + lkS(1.00, 0.72, 0.48) * L.dusk + lkS(0.36, 0.30, 0.46) * L.night;
            float3 dim = lkS(0.82, 0.76, 0.76) * L.day + lkS(0.66, 0.42, 0.56) * L.dusk + lkS(0.20, 0.17, 0.34) * L.night;
            float k = smoothstep(0.15, 0.85, c.x);
#else
            float3 lit = lkS(1.00, 0.98, 0.92) * L.day + lkS(1.00, 0.80, 0.70) * L.dusk + lkS(0.38, 0.40, 0.62) * L.night;
            float3 dim = lkS(0.68, 0.76, 0.90) * L.day + lkS(0.70, 0.42, 0.66) * L.dusk + lkS(0.20, 0.22, 0.44) * L.night;
            float k = 0.5 * smoothstep(0.34, 0.39, c.x + run) + 0.5 * smoothstep(0.58, 0.63, c.x + run);
#endif
            float3 cloud = mix(dim, lit, k);
            float sink = 1.0 - exp(-max(ray.y, 0.0) * 16.0);          // low clouds stand further off
            cloud = mix(far, cloud, 0.35 + 0.65 * sink);
            sky = mix(sky, cloud, c.y * cloudsOn * (1.0 - grey) * smoothstep(0.0, 0.03, ray.y));
        }
    }
    if (grey > 0.0) {
        float3 sheet = mix(lkS(0.62, 0.67, 0.75), lkS(0.76, 0.79, 0.84), lkNoise(ray.xz / (max(ray.y, 0.0) + 0.3) * 2.0 + clk * 0.01));
        sky = mix(sky, sheet * (0.10 + 0.90 * (L.day + 0.7 * L.dusk)), grey);
    }
    if (precip == 1) {
        float ph = fract(clk / 45.0);
        sky = mix(sky, float3(0.80, 0.86, 1.0), smoothstep(0.97, 0.99, ph) * smoothstep(1.0, 0.99, ph) * 0.7);
    }
    return sky;
}

fragment float4 skyFmain(SkyVOut in [[stage_in]],
                         constant SkyUniforms& su [[buffer(0)]],
                         constant WaterUniforms& wu [[buffer(1)]]) {
    float3 ray = normalize(su.camFwd.xyz + su.camRight.xyz * (in.ndc.x * su.camUp.w * su.camRight.w)
                           + su.camUp.xyz * (in.ndc.y * su.camRight.w));
    float3 sky = evalSkyColor(ray, su.sunDirTime.xyz, su.sunDirTime.w, wu.wallClockSecs, wu.cloudsOn, wu.weatherPack, in.position.xy);
    return float4(mix(sky, float3(0.015, 0.016, 0.020), clamp(su.camFwd.w, 0.0, 1.0)), 1.0);
}
"""

    /// Trees, plants and other small things.
    static let lookProps = """
// What a small thing is made of, by table row and part. Leaves and ground plants follow the
// ground they grow from.
static float3 lkPropColor(int row, uint part, float3 base, float3 at) {
    float drift = 0.5 + 0.25 * sin(at.x * 0.13 + at.z * 0.05) + 0.25 * sin(at.z * 0.11 - at.y * 0.06);
    if (row == 12) return lkMaterial(5u) * mix(0.86, 1.14, drift);
    if (row == 13) return lkMaterial(27u) * mix(0.88, 1.12, drift);
    if (row == 16) return lkMaterial(48u) * mix(0.86, 1.14, drift);
    if (row == 14) return lkMaterial(21u);
    if (row == 15) return lkMaterial(22u);
    if (row == 17) return lkMaterial(49u);
    if (row == 4)  return lkGrass(at.xz);
    if (row == 6 && part < 2u) return lkMaterial(5u) * (part == 0u ? 1.0 : 1.12);
    if ((row == 0 || row == 1) && part == 0u) return lkGrass(at.xz) * 0.85;
    float3 c = lkLegacy(base);
    float l = lkLuma(c);
    return mix(float3(l), c, 0.90);
}

fragment float4 propFmain(PropVOut in [[stage_in]],
                          constant WaterUniforms& wu [[buffer(2)]],
                          texture3d<uint, access::read> occ [[texture(0)]]) {
    LkLight L = lkLight(wu.sunDirTime.xyz);
    float3 rel = in.wp - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    float3 n = normalize(float3(in.nrm));
    float3 col = float3(in.col);
    int kind = int(in.info.x + 0.5h);           // 1 leaves, 2 needles, 3 trunk, 4 grass, 0 the rest
    float near = 1.0 - smoothstep(50.0, 110.0, dist);
    bool grid = wu.shadowScale > 0.5;

    float3 lit;
    if (kind == 1 || kind == 2) {
        // Leaves are not a smooth ball. Clumps catch the light one by one, the sun fades on its
        // way into the crown, and the edge is made of leaves.
        float3 tilt = lkNoise33(in.wp * 1.7);
        float big = tilt.x, small = 0.5;
        tilt -= 0.5;
        float3 leaf = float3(0.0);
        if (near > 0.0) {                       // each small cell of the crown is one bunch of leaves
            uint3 c = uint3(int3(floor(in.wp * 6.0 + tilt * 2.4)) + 200000);
            uint h = c.x * 73856093u ^ c.y * 19349663u ^ c.z * 83492791u;
            leaf = (lkHash3(h) - 0.5) * near * mix(0.45, 1.0, smoothstep(5.0, 24.0, dist));
            small = 0.5 + leaf.x * 0.8;
#if BF_LOOK == 3
            leaf *= 0.30;                       // paint goes on in dabs, not in leaves
            small = mix(0.5, lkNoise3(in.wp * 3.1), near);
#endif
        }
        float rim = abs(dot(n, ray));
        if (kind == 1 && near > 0.0 && rim < 0.45 && small > 0.30 + rim * 1.5) discard_fragment();
        float3 m = n;
        float sun = 1.0, open = 1.0;
        float3 out = float3(0.0);
        if (grid && dist < 120.0) {
            float3 p = in.wp + tilt * 0.7 + leaf * 1.7;
            float s1 = lkOcc(occ, wu, p + L.dir * 1.3), s2 = lkOcc(occ, wu, p + L.dir * 2.5), s3 = lkOcc(occ, wu, p + L.dir * 4.2);
            sun = 1.0 - (0.46 * s1 + 0.32 * s2 + 0.22 * s3);
            // Which way is out of the crown: away from where the other leaves are.
            const float3 q[4] = { float3(1, 1, 1), float3(-1, 1, -1), float3(1, -1, -1), float3(-1, -1, 1) };
            for (int i = 0; i < 4; ++i) out -= q[i] * lkOcc(occ, wu, p + q[i] * 1.25);
            float3 up = float3(0, 1, 0);
            float u1 = lkOcc(occ, wu, p + up * 1.3), u2 = lkOcc(occ, wu, p + up * 2.6);
            open = 1.0 - (0.34 * u1 + 0.26 * u2);
            float fade = smoothstep(90.0, 120.0, dist);
            sun = mix(sun, 0.70, fade); open = mix(open, 0.80, fade);
        } else { sun = 0.70; open = 0.80; }
        m = kind == 1 ? normalize(n * 0.42 + out * 0.34 + tilt * 0.6 + leaf * 0.7 + float3(0, 0.12, 0)) : normalize(n + tilt * 0.5 + leaf * 0.8);
        float face = clamp((dot(m, L.dir) + 0.45) / 1.45, 0.0, 1.0);
        float through = pow(clamp(dot(ray, L.dir), 0.0, 1.0), 4.0);
#if BF_LOOK == 1
        float3 fresh = lkS(0.74, 0.92, 0.40);
        col *= 0.80 + 0.40 * small;
        lit = L.sky * open * mix(0.62, 1.0, m.y * 0.5 + 0.5) * 1.05 + L.bounce * 0.25;
        col = col * (lit + L.sun * face * sun * 1.20) + fresh * L.sun * (0.05 * face * sun + 0.20 * through * sun * open) * (kind == 1 ? 1.0 : 0.4);
#elif BF_LOOK == 2
        float3 fresh = lkS(0.90, 0.86, 0.38);
        col *= 0.84 + 0.32 * small;
        lit = L.sky * open * mix(0.60, 1.0, m.y * 0.5 + 0.5) + L.bounce * 0.30;
        float edge = pow(1.0 - rim, 3.0) * sun;
        col = col * (lit + L.sun * face * sun * 1.10) + fresh * L.sun * ((0.34 * through + 0.12 * edge) * sun) * (kind == 1 ? 1.0 : 0.5);
#else
        // Three flat greens laid on in dabs.
        float s = face * sun + (small - 0.5) * 0.42 + (big - 0.5) * 0.20;
        s += 0.16 * through * open;
        float a = smoothstep(0.16, 0.28, s), b = smoothstep(0.46, 0.58, s);
        float3 dark = mix(L.sky, float3(lkLuma(L.sky)), 0.35) * mix(1.00, 1.35, open) + L.bounce * 0.5;
        lit = dark + L.sun * (0.34 * a + 0.62 * b);
        col = col * lit + lkS(0.95, 0.92, 0.45) * L.sun * (0.04 * b + 0.08 * smoothstep(0.2, 0.7, through) * a);
#endif
    } else {
        float sun = 1.0, open = 1.0;
        if (grid && dist < 120.0) {
            float3 p = in.wp + float3(0, 0.15, 0);
            if (kind != 3) {
                sun = 1.0 - max(max(lkOcc(occ, wu, p + L.dir * 1.4), lkOcc(occ, wu, p + L.dir * 3.0)),
                                max(lkOcc(occ, wu, p + L.dir * 5.0), lkOcc(occ, wu, p + L.dir * 7.5)));
            } else {
                sun = 1.0 - 0.5 * max(lkOcc(occ, wu, p + L.dir * 1.6), lkOcc(occ, wu, p + L.dir * 3.0))
                          - 0.5 * max(lkOcc(occ, wu, p + L.dir * 5.0), lkOcc(occ, wu, p + L.dir * 8.0));
                open = 0.80;
            }
            sun = mix(sun, 1.0, smoothstep(90.0, 120.0, dist));
        }
        if (kind == 4) {
            // Blades start in the colour of the ground and get lighter toward the tip.
            col *= mix(0.86, 1.34, clamp(float(in.tip) * 1.6, 0.0, 1.0));
            col *= lkLit(L, float3(0, 1, 0), 0.38 + 0.62 * max(L.dir.y, 0.0), sun, 1.0, 0.0, 1.0);
            col += lkS(0.90, 0.92, 0.40) * L.sun * pow(clamp(dot(ray, L.dir), 0.0, 1.0), 4.0) * sun * clamp(float(in.tip), 0.0, 1.0) * 0.35;
        } else {
            if (kind == 3) {
                float bark = lkNoise(float2(atan2(n.x, n.z + 1e-4) * 3.2, in.wp.y * 0.9));
                col *= mix(1.0, 0.74 + 0.52 * bark, near);
            }
            float face = clamp((dot(n, L.dir) + 0.20) / 1.20, 0.0, 1.0);
            col *= lkLit(L, n, face, sun, open, 0.0, 1.0);
        }
    }
    col += float3(in.col) * lkS(0.62, 0.58, 0.60) * 0.16 * L.night;     // small things are not told about lamps
    col = lkGrey(col, float(in.info.y), in.wp, n, dist);
    return float4(mix(col, lkFar(L, ray), lkHaze(dist, in.wp.y)), 1.0);
}
"""

    /// People and animals.
    static let lookEntity = """
fragment float4 efmain(EOut in [[stage_in]],
                       constant EShadowU& es [[buffer(2)]],
                       texture3d<uint, access::read> occ      [[texture(0)]],
                       texture3d<uint, access::read> occCoarse [[texture(1)]]) {
    if (in.sat < 0.0) return float4(in.color, 1.0);
    LkLight L = lkLight(es.sunDirTime.xyz);
    float dist = length(in.rel);
    float3 ray = in.rel / max(dist, 1e-3), n = normalize(in.worldNrm);
    float3 col = lkLegacy(in.color);
    float vis = 1.0;
    if (es.params.x > 0.5 && L.dir.y > -0.05 && dot(n, L.dir) > 0.0)
        vis = entMarchSun(occ, occCoarse, es.voxOrigin.xyz, es.voxDims.xyz, in.worldPos + n * 0.25, L.dir, es.voxOrigin.w);
    float face = clamp((dot(n, L.dir) + 0.25) / 1.25, 0.0, 1.0);
    float3 body = col * lkLit(L, n, face, vis, 1.0, 0.0, 1.0);
    body += col * lkS(0.72, 0.66, 0.64) * 0.20 * L.night;
    // A thin bright edge from the sky so that people and animals stand out.
    float rim = pow(1.0 - clamp(dot(n, -ray), 0.0, 1.0), 3.0) * clamp(n.y * 0.5 + 0.6, 0.0, 1.0);
    body += (L.sky + L.sun * 0.25 * vis) * rim * 0.30;
    body = lkGrey(body, clamp(in.sat, 0.0, 1.0), in.worldPos, n, dist);
    return float4(mix(body, lkFar(L, ray), lkHaze(dist, in.worldPos.y)), 1.0);
}
"""

    /// The last step before the screen.
    static let lookPost = """
// Holds colours up to about 0.7 as they are, then bends the bright ones over softly.
static float3 lkTone(float3 c) {
    c = max(c, 0.0);
    float m = max(c.r, max(c.g, c.b));
    if (m > 0.70) {
        float k = 0.70 + 0.30 * (1.0 - exp(-(m - 0.70) / 0.30 * 0.80));
        c = mix(c * (k / m), float3(k), smoothstep(1.2, 4.0, m) * 0.7);
    }
#if BF_LOOK == 1
    float l = lkLuma(c);
    c = mix(float3(l), c, 1.08);
#elif BF_LOOK == 2
    float l = lkLuma(c);
    c = mix(float3(l), c, 1.04);
    c += lkS(0.24, 0.14, 0.20) * 0.10 * (1.0 - l);
#else
    float l = lkLuma(c);
    c = mix(float3(l), c, 1.10);
    c = mix(c, lkS(0.42, 0.34, 0.60), 0.05 * (1.0 - smoothstep(0.0, 0.25, l)));
#endif
    return clamp(c, 0.0, 1.0);
}
static float3 lkGreyWash(float3 c, float haze, float2 uv) {
    float l = lkLuma(c);
#if BF_LOOK == 1
    haze *= 1.22;
    float3 g = l * lkS(0.90, 0.96, 1.00) * 1.12;
#elif BF_LOOK == 2
    float3 g = l * lkS(1.00, 0.95, 0.87) * 1.08;
#else
    float3 g = mix(l, 0.62, 0.14) * lkS(0.99, 0.97, 0.93) * 1.12;
#endif
    return mix(c, g, clamp(haze, 0.0, 1.0) * 0.72) * (1.0 - haze * 0.10);
}
"""
}
