// The shaders that paint a look (#362) from its table in Look.swift. They stand in for Classic's
// in RendererShaders.swift and EntityRendererShaders.swift, behind BF_LOOK, so Classic compiles
// the very same text as before. One set serves every look: what differs is only in the table.
extension Renderer {

    /// The sun, the sky and the distance, shared by the land and the people.
    static let lookCommon = """
#ifndef BF_LOOK
#define BF_LOOK 0
#endif
#if BF_LOOK > 0
#define LK_TABLE , constant LkTable& K [[buffer(7)]]
// The table of the chosen look. Look.table in Look.swift fills it, in this order.
struct LkTable {
    float4 sun[3], sky[3], bounce[3], zenith[3], mid[3], horizon[3], glow[3];   // day, sunset, night
    float4 cloudLit[3], cloudDim[3];
    float4 grass[3], deepWater, shallowWater;
    float4 leafSun;     // w: how far a leaf stays green in coloured light
    float4 shade;
    float4 paper;       // w: 1 a page nobody coloured in, 0 a faded photograph
    float4 air;         // haze distance, how suddenly, low mist; w strength of colour
    float4 brush;       // steps of light, hand-cut shadows, strokes, washes in the sky
    float4 cloud;       // pulled wide, soft, billowing, flat paint
    float4 disc;        // cos of the sun's size, glow, sparkle on water, reach of shadows
    float4 trees;       // 0 leaves, 1 wool, 2 paper; how far leaves gather into big shapes; shares of the next two
    float4 otherTrees, rareTrees;
    float4 block[64];   // w: 0 not picked, keeps its Classic colour
};

static float lkLuma(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
static float lkHash(uint v) {
    v ^= v >> 17u; v *= 0xbf324c81u; v ^= v >> 11u; v *= 0x9f34a21du; v ^= v >> 16u;
    return float(v) * (1.0 / 4294967296.0);
}
// Soft noise, worked out. It repeats after 256 steps, as the picture of it does.
static float lkNoise(float2 p) {
    int2 i = int2(floor(p)); float2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
    uint2 u = (uint2(i) & 255u) + 40000u;
    float a = lkHash(u.x * 1597u + u.y * 51749u),        b = lkHash((u.x + 1u) * 1597u + u.y * 51749u);
    float c = lkHash(u.x * 1597u + (u.y + 1u) * 51749u), d = lkHash((u.x + 1u) * 1597u + (u.y + 1u) * 51749u);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
static float3 lkHash3(uint v) {
    v ^= v >> 17u; v *= 0xbf324c81u; v ^= v >> 11u; v *= 0x9f34a21du; v ^= v >> 16u;
    return float3(v & 1023u, (v >> 10u) & 1023u, (v >> 20u) & 1023u) * (1.0 / 1023.0);
}
// The same noise looked up in two small pictures of it, one read instead of four or eight hashes.
// Noises in Look.swift paints them.
struct LkNoises { texture2d<float> even; texture3d<float> deep; };
constexpr sampler lkSoft(filter::linear, address::repeat);
static float lkNoise(LkNoises N, float2 p) {
    float2 i = floor(p), f = p - i; f = f * f * (3.0 - 2.0 * f);
    return N.even.sample(lkSoft, (i - 256.0 * floor(i / 256.0) + f + 0.5) / 256.0, level(0)).r;
}
// Three smooth noises for the price of one.
static float3 lkNoise3(LkNoises N, float3 p) {
    float3 i = floor(p), f = p - i; f = f * f * (3.0 - 2.0 * f);
    return N.deep.sample(lkSoft, (i - 32.0 * floor(i / 32.0) + f + 0.5) / 32.0, level(0)).rgb;
}
// What Classic's tone curve turns a colour into, so every colour that has no pick of its own
// keeps its place in the new light.
static float3 lkClassic(float3 c) {
    float3 x = c * 0.80;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

struct LkLight {
    float3 dir;                       // toward the sun
    float day, dusk, night;           // add up to 1
    float3 sun, sky, bounce, horizon, glow;
};
static float3 lkAt(constant float4* c, thread const LkLight& L) {
    return c[0].rgb * L.day + c[1].rgb * L.dusk + c[2].rgb * L.night;
}
static LkLight lkLight(constant LkTable& K, float3 sunDir) {
    LkLight L;
    L.dir = normalize(-sunDir);
    float e = L.dir.y;
    L.day = smoothstep(0.02, 0.36, e);
    L.night = 1.0 - smoothstep(-0.20, 0.0, e);
    L.dusk = max(0.0, 1.0 - L.day - L.night);
    L.sun = lkAt(K.sun, L) * smoothstep(-0.05, 0.04, e);
    L.sky = lkAt(K.sky, L); L.bounce = lkAt(K.bounce, L);
    L.horizon = lkAt(K.horizon, L); L.glow = lkAt(K.glow, L);
    return L;
}

// The colour of the far distance along a ray. The sky uses the same function at and below
// the horizon, so land and sky meet without a seam and there is no band under the sky.
static float3 lkFar(LkLight L, float3 ray) {
    float2 a = normalize(ray.xz + 1e-5), b = normalize(L.dir.xz + 1e-5);
    float toward = clamp(dot(a, b) * 0.5 + 0.5, 0.0, 1.0);
    toward *= toward * toward * toward * toward;
    return mix(L.horizon, L.glow, toward * mix(0.35, 0.85, L.dusk));
}
// y and eye: how high the place and the eye are. From high up you look through thinner air.
static float lkHaze(constant LkTable& K, float dist, float y, float eye) {
    float air = exp(-max((y + eye) * 0.5 - 24.0, 0.0) / 45.0);
    float a = 1.0 - exp(-pow(dist * air / K.air.x, K.air.y));
    a *= 1.0 + K.air.z * exp(-max(y - 6.0, 0.0) * 0.12);
    return max(min(a, 1.0), smoothstep(225.0, 370.0, dist));
}

// Under water everything goes toward the colour of the water, soon and gently.
static float3 lkUnder(constant LkTable& K, LkLight L) {
    return mix(K.deepWater.rgb, K.shallowWater.rgb, 0.40) * (0.08 + 0.85 * L.day + 0.50 * L.dusk);
}
static float3 lkWet(constant LkTable& K, LkLight L, float3 col, float dist) {
    return mix(lkUnder(K, L), col * float3(0.70, 0.93, 1.00), 0.34 + 0.54 * exp(-0.045 * dist));
}

constant float3 lkLamp = float3(1.50, 1.02, 0.52);

// Sunlight on a surface: facing 0..1 is how squarely it meets the sun, vis how much gets there.
static float3 lkLit(constant LkTable& K, LkLight L, float3 n, float facing, float vis,
                    float skyLight, float blockLight, float ao) {
    float s = facing * vis;
    float steps = 0.46 * smoothstep(0.06, 0.16, s) + 0.54 * smoothstep(0.46, 0.60, s);
    s = mix(s, steps, K.brush.x);
    ao = mix(mix(0.50, 1.0, ao), mix(0.62, 1.0, smoothstep(0.25, 0.70, ao)), K.brush.x);
    float3 amb = mix(L.bounce, L.sky, n.y * 0.5 + 0.5) * (abs(n.x) > 0.7 ? 0.92 : 1.0);
    float open = skyLight * sqrt(skyLight);
    float3 lamp = lkLamp * blockLight * blockLight * (1.0 - 0.75 * open * L.day);
    return (amb * (0.04 + 0.96 * open) + lamp) * ao + L.sun * s * mix(0.75, 1.0, ao);
}

// Light from the sky (x) and from lamps (y) at a place near the player. LampLight in Look.swift
// fills the box. Beyond it the answer is what the caller already knows.
static float2 lkPlace(texture3d<float> box, constant float4& at, float3 p, float2 beyond) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    if (at.w < 0.5) return beyond;
    float3 q = p - at.xyz;
    q.xz -= 32768.0 * floor((q.xz + 16384.0) / 32768.0);      // the world goes around
    float3 size = float3(64.0, 32.0, 64.0), in = min(q, size - q);
    float inside = smoothstep(1.0, 5.0, min(in.x, min(in.y, in.z)));
    return inside > 0.0 ? mix(beyond, box.sample(smooth, q / size).rg, inside) : beyond;
}

// The Grey: the finished colour drained onto the look's paper.
static float3 lkGrey(constant LkTable& K, float3 c, float sat) {
    float s = sat * sqrt(sat);
    if (s > 0.995) return c;
    float l = sqrt(clamp(lkLuma(c), 0.0, 1.0));       // about as bright as it looks
    l = mix(0.24 + 0.66 * l, 0.30 + 0.58 * l, K.paper.w);
    float3 g = l * l * K.paper.rgb;
    return mix(g, c, s);
}
#else
#define LK_TABLE
#endif
"""

    /// What each block is made of.
    static let lookMaterial = """
static float3 lkMaterial(constant LkTable& K, uint m) {
    float4 pick = K.block[min(m, 63u)];
    return pick.w > 0.0 && m < 64u ? pick.rgb : lkClassic(materialColor(m));
}
// The ground that fills the screen drifts between its greens over tens of blocks.
static float3 lkGreens(constant LkTable& K, float a, float b) {
    float3 c = mix(K.grass[0].rgb, K.grass[1].rgb, smoothstep(0.2, 0.8, a));
    return mix(c, K.grass[2].rgb, smoothstep(0.55, 0.85, b) * 0.65);
}
// Worked out for the blades, corner by corner, and looked up for the ground: the same green.
static float3 lkGrass(constant LkTable& K, float2 xz) { return lkGreens(K, lkNoise(xz * 0.045), lkNoise(xz * 0.013 + 7.0)); }
static float3 lkGrass(LkNoises N, constant LkTable& K, float2 xz) {
    return lkGreens(K, lkNoise(N, xz * 0.045), lkNoise(N, xz * 0.013 + 7.0));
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

// How much sun reaches a point: Classic's march through the world, let run further.
static float lkSunVis(LkNoises N, constant LkTable& K, texture3d<uint, access::read> occ, texture3d<uint, access::read> coarse,
                      constant WaterUniforms& wu, LkLight L, float3 wp, float3 n, float dist) {
    if (wu.shadowScale < 0.5 || L.dir.y < -0.05) return 1.0;
    float far = 1.0 - smoothstep(96.0, 124.0, dist);     // the grid ends about 128 blocks out
    if (far <= 0.0) return 1.0;
    float3 p = wp + n * 0.25;
    if (K.brush.y > 0.0) {
        // A shadow edge cut by hand: the point it is taken at wanders a little. It stays in its
        // own block of air, or it would find shade inside the next wall.
        float2 q = abs(n.y) > 0.5 ? wp.xz : float2(wp.x + wp.z, wp.y);
        float w = (lkNoise(N, q * 2.2) - 0.5) * 0.46 * K.brush.y, w2 = (lkNoise(N, q * 2.2 + 31.0) - 0.5) * 0.46 * K.brush.y;
        float3 to = p + (abs(n.y) > 0.5 ? float3(w, 0, w2) : float3(w * (1.0 - abs(n.x)), w2, w * (1.0 - abs(n.z))));
        p = clamp(to, floor(p) + 0.03, floor(p) + 0.97);
    }
    float len = max(wu.voxOrigin.w, K.disc.w);
    return mix(1.0, marchSunOcclusion(occ, coarse, wu.voxOrigin.xyz, wu.voxDims.xyz, p, L.dir, len), far);
}

// A colour as it is in a picture, as light.
static float3 lkInk(float3 c) { return c * (c * (c * 0.305306011 + 0.682171111) + 0.012522878); }

// The picture a pack has for this side of this block, or no (#369). One picture is one side of one block.
struct LkPictures { constant ushort4* layers; texture2d_array<float> stack; };
static bool lkPicture(LkPictures P, float3 wp, uint face, uint mat, bool far, thread float3& col) {
    if (mat > 63u) return false;                           // a block that came later, plain until somebody draws it
    ushort4 sides = P.layers[mat];
    uint l = face == 2u ? sides.x : (face == 3u ? sides.z : sides.y);
    if (l == 0u) return false;
    uint first = (l & 4095u) - 1u, many = (l >> 12) + 1u;
    float2 uv = face < 2u ? float2(face == 0u ? -wp.z : wp.z, -wp.y) : (face > 3u ? float2(face == 4u ? wp.x : -wp.x, -wp.y) : wp.xz);
    float2 dx = dfdx(uv), dy = dfdy(uv);
    // Several pictures of the same thing are mixed, every block keeps its own.
    int3 block = int3(floor(wp - LK_NORMAL[min(face, 5u)] * 0.5));
    if (many > 1u && !far) first += min(uint(voxelHash(block) * float(many)), many - 1u);
    constexpr sampler s(filter::linear, mip_filter::linear, address::repeat, max_anisotropy(4));
    col = lkInk(far ? P.stack.sample(s, uv, first, level(7.0)).rgb : P.stack.sample(s, uv, first, gradient2d(dx, dy)).rgb);
    return true;
}

static float4 lkLand(LkNoises N, LkPictures P, VOut in, constant WaterUniforms& wu, constant WindUniforms& wind, constant LkTable& K,
                     constant float4& boxAt, texture3d<uint, access::read> occ,
                     texture3d<uint, access::read> occCoarse, texture3d<float> box) {
    uint mat = in.material;
    bool farLod = in.lod > 0.5;
    bool glows = (mat==7u||mat==32u||mat==34u||mat==35u||mat==40u);
    float3 n = LK_NORMAL[min(in.faceNorm, 5u)];
    float3 rel = in.worldPos - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    LkLight L = lkLight(K, wu.sunDirTime.xyz);

    // ---- colour: the hand-drawn surfaces stay, on a new palette ----
    float3 detail = float3(1.0), col;
    bool drawn = lkPicture(P, in.worldPos, in.faceNorm, mat, farLod, col);
    if (drawn) {
        // Meadows drift between the greens of light.txt, or they would all be one carpet.
        if (mat == 1u && n.y > 0.5) col *= clamp(lkGrass(N, K, in.worldPos.xz) / max(K.grass[0].rgb, 0.02), 0.6, 1.6);
    } else {
        if (!farLod) detail = blockDetail(in.worldPos, in.faceNorm, mat, dist);
        col = in.color * detail;
    }
    if (mat == 1u && !drawn) {
        float3 grass = lkGrass(N, K, in.worldPos.xz);
        if (n.y > 0.5 || farLod) {
            col = grass * detail;
        } else {
            float3 bank = lkMaterial(K, 2u) * blockDetail(in.worldPos, in.faceNorm, 2u, dist);
            float along = abs(n.x) > 0.5 ? in.worldPos.z : in.worldPos.x;
            // Turf rolls over the edge in wide soft folds and leaves a little shade under itself.
            float fold = abs(sin(along * 2.1 + lkNoise(N, float2(along * 0.5, 3.0)) * 4.0));
            float hang = 0.60 + 0.16 * (1.0 - sqrt(fold)) + 0.06 * lkNoise(N, float2(along * 1.3, 0.7));
            float up = fract(in.worldPos.y);
            float soft = 0.05 + dist * 0.0022;            // wider than a pixel however far it is
            bank *= 1.0 - 0.28 * smoothstep(hang - 0.20, hang, up);
            col = mix(bank, grass * mix(0.82, 1.0, smoothstep(hang, 1.0, up)), smoothstep(hang, hang + soft, up));
        }
    }
    if (K.brush.z > 0.0 && !drawn) {                      // brush strokes, long and faint, along the surface
        float2 q = abs(n.y) > 0.5 ? in.worldPos.xz : float2(in.worldPos.x + in.worldPos.z, in.worldPos.y);
        float near = K.brush.z * (1.0 - smoothstep(16.0, 60.0, dist));
        if (near > 0.0) col *= 1.0 + near * 0.16 * (lkNoise(N, float2(q.x * 0.9 + q.y * 0.5, q.y * 5.0 - q.x * 2.2)) - 0.5);
    }
    if (glows) {
        col = (drawn ? col : lkClassic(in.color * detail)) * 1.9;
    } else {
        float facing = dot(n, L.dir);
        float open = smoothstep(0.20, 0.70, in.lk.x);
        float vis = 0.0;
        if (facing > 0.0 && open > 0.0)
            vis = farLod ? 1.0 : lkSunVis(N, K, occ, occCoarse, wu, L, in.worldPos, n, dist) * open;
        if (wu.shadowScale > 1.5) return float4(float3(facing > 0.0 ? vis : 0.0), 1.0);
        // Level ground still catches a low sun, or every evening would be dark underfoot.
        float lift = n.y > 0.5 ? max(facing, 0.0) * 0.62 + 0.38 : max(facing, 0.0);
        // Lamp light flows over the ground instead of going from block to block.
        float lamp = lkPlace(box, boxAt, in.worldPos + n * 0.5, in.lk).y;
        col *= lkLit(K, L, n, lift, vis, in.lk.x, lamp, in.ao);
        if (wind.rainStrength > 0.01) col *= 1.0 - wind.rainStrength * (n.y > 0.5 ? 0.18 : 0.06);
    }
    col = lkGrey(K, col, groundColour(in.sat, in.worldPos.xz, wu));   // #364 with what torches brought back

    if (wu.underwater > 0.5) return float4(lkWet(K, L, col, dist), 1.0);
    return float4(mix(col, lkFar(L, ray), lkHaze(K, dist, in.worldPos.y, in.worldPos.y - rel.y)), 1.0);
}

// Land alone, from landVmain. A shader that never leaves out a pixel lets the chip skip what is hidden.
fragment float4 landFmain(VOut in [[stage_in]], constant WaterUniforms& wu [[buffer(2)]],
                          constant WindUniforms& wind [[buffer(3)]], constant LkTable& K [[buffer(7)]],
                          constant float4& boxAt [[buffer(8)]], texture3d<uint, access::read> occ [[texture(0)]],
                          texture3d<uint, access::read> occCoarse [[texture(1)]], texture3d<float> box [[texture(7)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]],
                          constant ushort4* layers [[buffer(9)]], texture2d_array<float> stack [[texture(10)]]) {
    return lkLand({ evenNoise, deepNoise }, { layers, stack }, in, wu, wind, K, boxAt, occ, occCoarse, box);
}
// The same for the checks, which draw land and water with one pipeline.
fragment float4 fmain(VOut in [[stage_in]], constant WaterUniforms& wu [[buffer(2)]],
                      constant WindUniforms& wind [[buffer(3)]], constant LkTable& K [[buffer(7)]],
                      constant float4& boxAt [[buffer(8)]], texture3d<uint, access::read> occ [[texture(0)]],
                      texture3d<uint, access::read> occCoarse [[texture(1)]], texture3d<float> box [[texture(7)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]],
                          constant ushort4* layers [[buffer(9)]], texture2d_array<float> stack [[texture(10)]]) {
    if (in.material == 9u || in.material == 25u || in.material == 26u) discard_fragment();
    return lkLand({ evenNoise, deepNoise }, { layers, stack }, in, wu, wind, K, boxAt, occ, occCoarse, box);
}

// ---- water: see-through at the edge, deeper colour further in, foam where it meets land ----
static float3 lkSky(LkNoises N, constant LkTable& K, float3 ray, float3 sd, float clk, float cloudsOn, float weatherPack);

fragment float4 waterFmain(VOut in [[stage_in]],
                           constant WaterUniforms& wu [[buffer(2)]],
                           constant WindUniforms& wind [[buffer(3)]],
                           constant LkTable& K [[buffer(7)]],
                           texture3d<uint, access::read> occ    [[texture(0)]],
                           texture3d<uint, access::read> occCoarse [[texture(1)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]]) {
    LkNoises N = { evenNoise, deepNoise };
    LkLight L = lkLight(K, wu.sunDirTime.xyz);
    float3 rel = in.worldPos - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    if (in.material == 25u || in.material == 26u) {
        float3 tint = in.material == 26u ? float3(0.17, 0.64, 0.71) : float3(0.71, 0.89, 0.98);
        float a = in.material == 26u ? 0.50 : 0.26;
        // Every hand has its own pane: a clean shine, a sewn hem, or a strip of paper around it.
        float2 uv = fract(in.faceNorm < 2u ? in.worldPos.zy : in.faceNorm > 3u ? in.worldPos.xy : in.worldPos.xz), b = min(uv, 1.0 - uv);
        float rim = min(b.x, b.y), pixel = dist * 0.0013, mark = 1.0 - smoothstep(20.0, 45.0, dist);
        float shine = smoothstep(0.05, 0.05 + pixel + 0.01, 0.11 - abs(abs(uv.x + uv.y - 0.86) - 0.13) - (uv.x + uv.y > 0.86 ? 0.045 : 0.0));
        if (K.trees.x > 1.5) shine = max(shine * 0.5, 1.0 - smoothstep(0.055, 0.065 + pixel, rim + 0.02 * (lkNoise(N, uv * 21.0) - 0.5)));
        else if (K.trees.x > 0.5) shine = (1.0 - smoothstep(0.016, 0.026 + pixel, abs(rim - 0.085))) * step(0.42, fract((b.x < b.y ? uv.y : uv.x) * 6.0));
        tint = mix(tint, float3(1.0, 0.99, 0.95), shine * mark); a = mix(a, 0.80, shine * mark * 0.8);
        return float4(tint * (0.25 + 0.75 * in.lk.x) * (0.25 + 0.75 * L.day + 0.6 * L.dusk), a);
    }
    if (in.material != 9u) discard_fragment();
    bool top = in.faceNorm == 2u;
    float t = wu.wallClockSecs;
    float2 xz = in.worldPos.xz;
    if (wu.underwater > 0.5) {
        // The surface from below: clear straight up, closed further off, with light dancing on it.
        float2 w = float2(lkNoise(N, xz * 1.3 + t * 0.35), lkNoise(N, xz * 1.3 + 40.0 - t * 0.28));
        float dance = 1.0 - smoothstep(0.02, 0.16, abs(w.x - w.y));
        float up = clamp(ray.y, 0.0, 1.0);
        float3 c = lkUnder(K, L) * (0.95 + 0.35 * up) + L.sun * 0.22 * dance * exp(-0.05 * dist);
        return float4(c, top ? mix(0.94, 0.48, smoothstep(0.10, 0.75, up)) : 0.35);
    }

    float near = 1.0 - smoothstep(60.0, 112.0, dist);
    float depth = 1.0, foam = 0.0;
    if (near > 0.0) {
        float3 p = float3(xz.x, floor(in.worldPos.y - 0.2) + 0.5, xz.y);
        // How deep, from the ground under the four nearest columns, so the bed has no hard steps.
        float2 cc = floor(xz - 0.5) + 0.5, cf = smoothstep(0.0, 1.0, fract(xz - 0.5));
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
            float lap = 0.13 + 0.07 * sin(t * 1.3 + xz.x * 0.8 + xz.y * 0.6) + 0.22 * (lkNoise(N, xz * 3.0 + t * 0.2) - 0.5);
            foam = (1.0 - smoothstep(lap, lap + 0.07 + dist * 0.004, bank)) * near;
        }
    }
    float vis = top ? lkSunVis(N, K, occ, occCoarse, wu, L, in.worldPos, float3(0, 1, 0), dist) : 0.6;
    float3 col = mix(K.shallowWater.rgb, K.deepWater.rgb, depth) * (L.sky * 1.15 + L.sun * 0.72 * vis)
               * (0.15 + 0.85 * in.lk.x);
    float alpha = mix(0.34, 0.80, depth);
    if (top) {
        // Ripples that calm down before they would be smaller than a pixel.
        float big = 1.0 - smoothstep(24.0, 90.0, dist), small = 1.0 - smoothstep(10.0, 40.0, dist);
        float2 a = xz * 0.9 + float2(t * 0.35, t * 0.20), b = xz * 2.3 - float2(t * 0.30, t * 0.42);
        const float e = 0.18;
        float2 slope = big * (lkNoise(N, a) - float2(lkNoise(N, a + float2(e, 0)), lkNoise(N, a + float2(0, e))));
        if (small > 0.0) slope += 0.4 * small * (lkNoise(N, b) - float2(lkNoise(N, b + float2(e, 0)), lkNoise(N, b + float2(0, e))));
        float3 n = normalize(float3(slope.x * 0.48, 1.0, slope.y * 0.48));
        float3 r = reflect(ray, n); r.y = max(r.y, 0.02); r = normalize(r);
        float fres = 1.0 - max(dot(-ray, n), 0.0);
        fres = 0.03 + 0.97 * fres * fres * fres * fres * fres;
        // By night the sky is left out: it is brighter around the moon, and the water would
        // go pale on that side only.
        float reflAmt = clamp(fres + 0.05, 0.0, 0.75) * wu.reflectScale * (1.0 - L.night);
        // Looking down the mirror is too faint to show a cloud.
        float3 skyRefl = lkSky(N, K, r, wu.sunDirTime.xyz, t, smoothstep(0.09, 0.16, reflAmt), wu.weatherPack);
        skyRefl *= min(1.0, 1.1 / max(max(skyRefl.r, max(skyRefl.g, skyRefl.b)), 1e-3));
        col = mix(col, skyRefl, reflAmt);
        alpha = max(alpha, clamp(fres + 0.05, 0.0, 0.75));
        float glint = max(dot(r, L.dir), 0.0);
        float g2 = glint * glint, g8 = g2 * g2 * g2 * g2, g32 = g8 * g8 * g8 * g8;
        float shine = clamp((g32 * g32 * g32 * 1.4 + g32 * 0.35) * K.disc.z * vis * (1.0 - L.night), 0.0, 1.0);
        col = mix(col, min(L.glow * 1.5, 1.6), shine * 0.8);
        alpha = clamp(alpha + shine * 0.5, 0.0, 1.0);
        // The hand shows on the water too: rows of stitches, strokes of a brush, or thin bows of light.
        float seen = (1.0 - smoothstep(26.0, 64.0, dist)) * (1.0 - foam);
        if (seen > 0.0 && K.trees.w >= 0.0) {
            float pixel = dist * 0.0016, mark;
            float patch = lkNoise(N, xz * 0.22 + float2(t * 0.02, 7.0));
            if (K.trees.x > 1.5) {
                float stroke = lkNoise(N, float2(xz.x * 0.30 + t * 0.10, xz.y * 5.0 + 0.7 * sin(xz.x * 0.35)));
                mark = 0.50 * smoothstep(0.66, 0.70 + pixel, stroke) * smoothstep(0.38, 0.50, patch) - 0.28 * (1.0 - smoothstep(0.26, 0.31 + pixel, stroke));
            } else if (K.trees.x > 0.5) {
                float v = xz.y * 0.85 + 0.30 * sin(xz.x * 0.8 + t * 0.5), row = floor(v);
                mark = (1.0 - smoothstep(0.022, 0.040 + pixel, abs(v - row - 0.5))) * smoothstep(0.40, 0.46, fract(xz.x * 1.5 + row * 0.37 + t * 0.05)) * smoothstep(0.44, 0.52, patch) * 0.55;
            } else {
                float w = lkNoise(N, xz * 1.15 + float2(t * 0.16, -t * 0.11));
                mark = (1.0 - smoothstep(0.010, 0.022 + pixel, abs(w - 0.60))) * smoothstep(0.42, 0.60, patch) * 0.65;
            }
            mark *= seen;
            col = mix(col, mark > 0.0 ? float3(0.97, 0.97, 0.93) * (L.sky * 1.1 + L.sun * 0.7 * vis) : K.deepWater.rgb * (L.sky + L.sun * 0.5 * vis), abs(mark));
            alpha = mix(alpha, 0.90, abs(mark) * 0.8);
        }
        col = mix(col, float3(0.91, 0.96, 1.0) * (L.sky * 1.2 + L.sun * 0.75 * vis), foam * 0.90);
        alpha = mix(alpha, 0.92, foam);
    }
    float sat = clamp(in.sat, 0.85, 1.0);                // one sea everywhere, as in Classic
    col = mix(lkLuma(col) * K.paper.rgb, col, sat);
    float haze = lkHaze(K, dist, in.worldPos.y, in.worldPos.y - rel.y);
    return float4(mix(col, lkFar(L, ray), haze), mix(alpha, 1.0, haze));
}

struct SkyUniforms { float4 sunDirTime; float4 camRight; float4 camUp; float4 camFwd; };
struct SkyVOut { float4 position [[position]]; float2 ndc; };
vertex SkyVOut skyVmain(uint vid [[vertex_id]], constant SkyUniforms& su [[buffer(0)]]) {
    float2 pos = vid == 0u ? float2(-1, -1) : (vid == 1u ? float2(3, -1) : float2(-1, 3));
    SkyVOut o; o.position = float4(pos, 1.0, 1.0); o.ndc = pos; return o;   // drawn last, behind everything
}

// One cloud: puffs on a flat base that run into each other, roughened twice. Above 0 is inside.
static float lkCloud(LkNoises N, float2 p, uint id, float billow) {
    float sum = 0.0;
    for (uint i = 0u; i < 8u; ++i) {
        float a = float(i) / 7.0 * 2.0 - 1.0;                         // -1..1 along the base
        float q = lkHash(id * 31u + i * 977u), q2 = lkHash(id * 57u + i * 1613u);
        float rad = mix(0.24, 0.64, (1.0 - a * a) * (0.45 + 0.55 * q));
        float2 d = p - float2(a * 1.25 + (q2 - 0.5) * 0.18, -0.30 + rad * 0.62 + (1.0 - abs(a)) * 0.30 * q2);
        sum += exp((rad * rad - dot(d, d)) * 14.0);
    }
    float f = log(sum) / 14.0;
    float2 s = p + float2(float(id % 97u) * 1.7, float(id % 61u) * 2.3);
    f += billow * (0.20 * (lkNoise(N, s * 3.1) - 0.5) + 0.11 * (lkNoise(N, s * 7.3) - 0.5) + 0.05 * (lkNoise(N, s * 15.0) - 0.5));
    return min(f, (p.y + 0.40 + billow * 0.10 * (lkNoise(N, s * 2.3 + 9.0) - 0.5)) * 0.8);
}
// Clouds stand around the sky in three rings. x is how lit, y how solid.
static float2 lkClouds(LkNoises N, constant LkTable& K, float3 ray, float3 sun, float clk, float cover) {
    float az = atan2(ray.x, ray.z) / 6.2831853 + 0.5;
    float sunAz = atan2(sun.x, sun.z) / 6.2831853 + 0.5;
    float2 toSun = normalize(float2(0.9 * sin(6.2831853 * (sunAz - az)), max(sun.y, 0.0) - ray.y + 0.55));
    float2 best = float2(0.0);
    const float ringEl[3] = { 0.085, 0.25, 0.50 };
    const float ringN[3]  = { 19.0, 11.0, 7.0 };
    const float ringR[3]  = { 0.085, 0.125, 0.150 };
    for (int r = 2; r >= 0; --r) {
        if (abs(ray.y - ringEl[r]) > ringR[r] * 2.2) continue;
        float many = ringN[r];
        float u = az * many + clk * 0.0012 * many * (0.4 + 0.3 * float(r));
        float ring = 6.2831853 / many * sqrt(max(1.0 - ray.y * ray.y, 0.05));   // width of one cell
        float cell = floor(u);
        for (int k = -1; k <= 1; ++k) {
            float c = cell + float(k);
            uint id = uint((int(c) % int(many) + int(many)) % int(many)) + uint(r) * 71u;
            if (lkHash(id * 7919u + 13u) > 0.30 + cover * 0.75) continue;
            float j1 = lkHash(id * 104729u + 3u), j2 = lkHash(id * 1299709u + 5u), j3 = lkHash(id * 15485863u + 11u);
            float size = ringR[r] * mix(0.62, 1.15, j1);
            float2 p = float2((u - (c + 0.5 + (j2 - 0.5) * 0.4)) * ring / K.cloud.x,
                              ray.y - (ringEl[r] + (j3 - 0.5) * ringR[r] * 0.9)) / size;
            if (abs(p.x) > 2.4 || p.y > 1.7 || p.y < -0.8) continue;
            float f = lkCloud(N, p, id, K.cloud.z);
            float solid = smoothstep(0.0, K.cloud.y, f);
            if (solid <= best.y) continue;
            // Lit where there is less cloud on the way to the sun.
            float through = lkCloud(N, p + toSun * 0.24, id, K.cloud.z);
            best = float2(clamp(0.52 + 1.5 * (f - through) + 0.20 * p.y, 0.0, 1.0), solid);
        }
    }
    return best;
}

static float3 lkSky(LkNoises N, constant LkTable& K, float3 ray, float3 sd, float clk, float cloudsOn, float weatherPack) {
    LkLight L = lkLight(K, sd);
    float3 mid = lkAt(K.mid, L), zenith = lkAt(K.zenith, L), far = lkFar(L, ray);
    float y = max(ray.y, 0.0), run = 0.0;
    if (K.brush.w > 0.0)      // washes of paint that run into each other unevenly
        run = K.brush.w * ((lkNoise3(N, ray * float3(3.0, 9.0, 3.0)).x - 0.5) * 0.10
                         + (lkNoise3(N, ray * float3(9.0, 34.0, 9.0)).x - 0.5) * 0.035);
    float yy = max(y + run * smoothstep(0.0, 0.10, y), 0.0);
    float2 even = float2(smoothstep(0.0, 0.28, yy), smoothstep(0.14, 0.88, yy));
    float2 laid = float2(0.55 * smoothstep(0.035, 0.075, yy) + 0.45 * smoothstep(0.12, 0.20, yy),
                         0.40 * smoothstep(0.27, 0.36, yy) + 0.35 * smoothstep(0.46, 0.58, yy) + 0.25 * smoothstep(0.68, 0.86, yy));
    float2 k = mix(even, laid, K.brush.w);
    float3 sky = mix(mix(far, mid, k.x), zenith, k.y);

    int precip = int(weatherPack * 0.5 + 0.25);
    float cover = clamp((weatherPack - float(precip) * 2.0) / 0.98, 0.0, 1.0);
    float grey = max(smoothstep(0.62, 0.95, cover) * 0.8, precip > 0 ? 0.75 : 0.0);

    // ---- sun, moon and stars ----
    float up = smoothstep(-0.10, 0.02, L.dir.y);
    float s = max(dot(ray, L.dir), 0.0);
    float s2 = s * s, s6 = s2 * s2 * s2, s24 = s6 * s6 * s6 * s6;
    float rings = 0.45 * smoothstep(0.955, 0.962, s + run * 0.05) + 0.45 * smoothstep(0.984, 0.987, s + run * 0.03);
    sky = mix(sky, L.glow * 1.10, K.disc.y * up * mix(s6 * 0.40 + s24 * s24 * 0.50, rings, K.brush.w));
    float edge = (1.0 - K.disc.x) * 0.18;
    sky = mix(sky, mix(float3(1.0, 0.92, 0.70) * 2.2, float3(1.0, 0.60, 0.22) * 1.8, L.dusk),
              smoothstep(K.disc.x - edge, K.disc.x + edge, s + run * 0.004) * up);
    if (L.night > 0.01) {
        float m = dot(ray, -L.dir);
        sky += float3(0.26, 0.38, 0.89) * smoothstep(0.95, 1.0, m) * 0.10 * L.night;
        float craters = smoothstep(0.45, 0.75, noise2((ray.xz + L.dir.xz) * 150.0));
        sky = mix(sky, mix(float3(1.05, 1.05, 0.95), float3(0.67, 0.75, 0.92), craters * 0.6),
                  smoothstep(0.9962, 0.9970, m) * L.night);
        // Stars sit on the dome itself, so they stay round and keep still as you turn.
        float3 a = abs(ray); float2 g = a.y >= max(a.x, a.z) ? ray.xz / a.y : (a.x > a.z ? ray.yz / a.x : ray.xy / a.z);
        g = g * 46.0 + (a.y >= max(a.x, a.z) ? 500.0 : (a.x > a.z ? 900.0 : 1300.0));
        uint2 c = uint2(int2(floor(g)) + 4000);
        uint h = c.x * 3141u ^ c.y * 16183u;
        float2 at = fract(g) - 0.5 - (lkHash3(h + 5u).xy - 0.5) * 0.5;
        sky += (1.0 - smoothstep(0.05, 0.17, length(at))) * step(0.955, lkHash(h)) * smoothstep(0.06, 0.22, ray.y)
             * (1.0 - smoothstep(0.9956, 0.9962, m)) * L.night * (0.35 + 0.65 * lkHash(h + 9u));
    }

    if (cloudsOn > 0.0 && cover > 0.02 && ray.y > 0.0) {
        float2 c = lkClouds(N, K, ray, L.dir, clk, cover);
        if (c.y > 0.0) {
            float flat = 0.5 * smoothstep(0.34, 0.40, c.x + run) + 0.5 * smoothstep(0.58, 0.64, c.x + run);
            float3 cloud = mix(lkAt(K.cloudDim, L), lkAt(K.cloudLit, L), mix(smoothstep(0.12, 0.88, c.x), flat, K.cloud.w * 0.8));
            cloud = mix(far, cloud, 1.0 - 0.65 * exp(-ray.y * 16.0));      // low clouds stand further off
            sky = mix(sky, cloud, c.y * cloudsOn * (1.0 - grey) * smoothstep(0.0, 0.03, ray.y));
        }
    }
    if (grey > 0.0) {
        float3 sheet = mix(float3(0.34, 0.41, 0.52), float3(0.54, 0.59, 0.67), lkNoise(N, ray.xz / (max(ray.y, 0.0) + 0.3) * 2.0 + clk * 0.01));
        sky = mix(sky, sheet * (0.06 + 0.94 * (L.day + 0.7 * L.dusk)), grey);
    }
    if (precip == 1) {
        float ph = fract(clk / 45.0);
        sky = mix(sky, float3(0.80, 0.86, 1.0), smoothstep(0.97, 0.99, ph) * smoothstep(1.0, 0.99, ph) * 0.7);
    }
    return sky;
}

fragment float4 skyFmain(SkyVOut in [[stage_in]],
                         constant SkyUniforms& su [[buffer(0)]],
                         constant WaterUniforms& wu [[buffer(1)]],
                         constant LkTable& K [[buffer(7)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]]) {
    LkNoises N = { evenNoise, deepNoise };
    float3 ray = normalize(su.camFwd.xyz + su.camRight.xyz * (in.ndc.x * su.camUp.w * su.camRight.w)
                           + su.camUp.xyz * (in.ndc.y * su.camRight.w));
    float3 sky = lkSky(N, K, ray, su.sunDirTime.xyz, wu.wallClockSecs, wu.cloudsOn, wu.weatherPack);
    return float4(mix(sky, float3(0.015, 0.016, 0.020), clamp(su.camFwd.w, 0.0, 1.0)), 1.0);
}
"""

    /// Trees, plants and other small things.
    static let lookProps = """
// What a small thing is made of, by table row and part. Leaves and ground plants follow the
// ground they grow from.
static float3 lkPropColor(constant LkTable& K, int row, uint part, float3 base, float3 at) {
    float drift = 1.0 + 0.07 * sin(at.x * 0.13 + at.z * 0.05) + 0.07 * sin(at.z * 0.11 - at.y * 0.06);
    if (base.x < 0.0) {                     // see PlantKit: grass, a leaf, a bloom or the cap of a mushroom
        if (base.x > -1.5) return lkGrass(K, at.xz) * base.y;
        if (base.x > -2.5) return lkMaterial(K, 5u) * base.y;
    }
    if (row == 12 || row == 13) {
        // Trees of other colours stand in places of their own, about as wide as a crown.
        float2 q = floor((at.xz + 3.0 * sin(at.zx * 0.17)) / 12.0);
        float h = lkHash(uint(int(q.x) + 9000) * 1597u + uint(int(q.y) + 9000) * 51749u);
        if (h < K.trees.z) return K.otherTrees.rgb * drift;
        if (h > 1.0 - K.trees.w) return K.rareTrees.rgb * drift;
    }
    if (row == 12) return lkMaterial(K, 5u) * drift;
    if (row == 13) return lkMaterial(K, 27u) * drift;
    if (row == 16) return lkMaterial(K, 48u) * drift;
    if (row == 14) return lkMaterial(K, 21u);
    if (row == 15) return lkMaterial(K, 22u);
    if (row == 17) return lkMaterial(K, 49u);
    if (row == 4)  return lkGrass(K, at.xz);
    if (row == 6 && part < 2u) return lkMaterial(K, 5u) * (part == 0u ? 1.0 : 1.12);
    if ((row == 0 || row == 1) && part == 0u) return lkGrass(K, at.xz) * 0.85;
    float3 c = lkClassic(base);
    return mix(float3(lkLuma(c)), c, 0.90);
}

// Leaf balls of two by two by two blocks move together and become one big ball; on paper four by two by four, a flat sheet. `lp` is the corner in its block;
// `nm` comes back as the way from the middle of the big ball to the corner, and `at` as that middle.
static void lkBunch(constant LkTable& K, float3 block, thread float3& lp, thread float3& nm, thread float3& at) {
    float pull = K.trees.y, story = floor(block.y * 0.5);
    float2 shift = float2(fract(story * 0.5) * 2.0, fract(floor(story * 0.5) * 0.5) * 2.0);      // every story lies over the joints of the last
    float wide = K.trees.x > 1.5 ? 4.0 : 2.0;
    shift *= wide * 0.5;
    float3 mid = float3((floor((block.xz + shift) / wide) + 0.5) * wide - shift, story * 2.0 + 1.0).xzy - block;
    mid = mix(float3(0.5), mid, min(pull * 1.2, 1.0));
    // Never further than this out of its own block: whoever aims at a leaf has to hit it.
    const float reach = 1.08;
    lp = 0.5 + clamp(0.42 * pull * (mid - 0.5) + (lp - 0.5) * (1.0 + 0.13 * pull), -reach, reach);
    nm = lp - mid; at = block + mid;
}

static float4 lkProp(LkNoises N, PropVOut in, constant WaterUniforms& wu, constant LkTable& K, texture3d<uint, access::read> occ,
                     constant float4& boxAt, texture3d<float> box, bool ragged, LkPictures P) {
    LkLight L = lkLight(K, wu.sunDirTime.xyz);
    float3 rel = in.wp - UW_CAM_POS(wu);
    float dist = length(rel);
    float3 ray = rel / max(dist, 1e-3);
    float3 n = normalize(float3(in.nrm));
    float3 col = float3(in.col);
    int kind = int(in.info.x + 0.5h);          // 1 leaves, 2 needles, 3 trunk, 4 grass, 0 the rest
    bool grid = wu.shadowScale > 0.5;
    float2 here = lkPlace(box, boxAt, in.wp + n * 0.4, float2(1.0, 0.0));

    if (kind == 1 || kind == 2) {
        // Leaves are not a smooth ball. Clumps catch the light one by one, the sun fades on its
        // way into the crown, and the edge is made of leaves.
        bool wool = K.trees.x > 0.5 && K.trees.x < 1.5, sheet = K.trees.x > 1.5, plain = !wool && !sheet;
        float3 tilt = float3(0.0), leaf = float3(0.0);
        if (dist < 92.0 && plain) tilt = (lkNoise3(N, in.wp * 1.7) - 0.5) * (1.0 - smoothstep(70.0, 92.0, dist));
        // Bunches of leaves. Further off they are bigger, and gone before they would be smaller
        // than a pixel and sparkle.
        float near = 1.0 - smoothstep(14.0, 40.0, dist), mid = 1.0 - smoothstep(48.0, 92.0, dist);
        float gap = 0.0;
        float close = 1.0 - smoothstep(5.0, 13.0, dist);
        if (close > 0.0 && plain) {
            // Within reach the leaves are small, round and apart from each other.
            float3 at = in.wp * 13.0 + tilt * 4.6;
            gap = close * smoothstep(0.34, 0.66, length(fract(at) - 0.5));
            uint3 c = uint3(int3(floor(at)) + 200000);
            leaf = (lkHash3(c.x * 73856093u ^ c.y * 19349663u ^ c.z * 83492791u) - 0.5) * close * 0.42;
        }
        if (near > 0.0 && close < 1.0 && plain) {
            leaf += (lkNoise3(N, in.wp * 9.5 + tilt * 3.0) - 0.5) * 1.3 * near * (1.0 - close) * mix(0.45, 1.0, smoothstep(5.0, 24.0, dist));
        }
        if (near < 1.0 && mid > 0.0 && plain) {
            leaf += (lkNoise3(N, in.wp * 2.3 + tilt * 1.6) - 0.5) * 1.2 * (1.0 - near) * mid;
        }
        float small = 0.5 + leaf.x * 0.8;
        float rim = abs(dot(n, ray));
        float3 mid0 = kind == 1 ? in.wp - float3(in.nrm) : floor(in.wp);      // the middle of this bunch
        float own = plain ? 0.5 : lkNoise(N, floor(mid0.xz * 2.0 + 0.5) * 3.7 + floor(mid0.y * 2.0 + 0.5) * 1.3);
        if (sheet && kind == 1) { n = normalize(float3(in.nrm) * float3(0.52, 1.0, 0.52)); rim = abs(dot(n, ray)); }
        float white = 0.0, sew = 0.0;
        if (wool) {
            // A pompon: threads that stand out from the middle of the ball, and a fluffy edge.
            float3 q = n * 15.0 + in.wp * mix(7.0, 2.0, smoothstep(2.0, 9.0, dist));         // finer wool within reach
            float threads = 0.5, fluff = 0.5;
            if (near > 0.0) { float3 t = lkNoise3(N, q); threads = t.x; leaf = (t - 0.5) * 0.30 * near; }
            if (close > 0.0 || ragged) fluff = lkNoise3(N, n * 34.0 + in.wp * 5.0).y;
            small = 0.5 + (threads - 0.5) * 1.5 * near + (fluff - 0.5) * 0.7 * close + (own - 0.5) * 0.55;
            if (kind == 1) {
                // Stuffed and sewn: two seams run over the top, the felt pulls in along them, and the thread shows.
                float c0, s0 = sincos(own * 20.0, c0), u0 = n.x * c0 + n.z * s0, v0 = n.z * c0 - n.x * s0;
                float apart = min(abs(u0), abs(v0)) * length(float3(in.nrm));
                float pixel = dist * 0.0013, seam = 1.0 - smoothstep(0.0, 0.20 + pixel, apart);
                sew = (1.0 - smoothstep(0.016 + pixel * 0.5, 0.034 + pixel, apart)) * (1.0 - smoothstep(45.0, 90.0, dist));
                if (sew > 0.0 && dist < 30.0) {              // further off the stitches run into one thread
                    float along = atan2(abs(u0) < abs(v0) ? v0 : u0, n.y);
                    sew *= mix(0.55, smoothstep(0.24, 0.30, abs(fract(along * 4.5) - 0.5)), 1.0 - smoothstep(12.0, 30.0, dist));
                } else sew *= 0.55;
                small -= 0.55 * seam * seam;
            }
            if (ragged && rim < 0.26 * (1.0 - smoothstep(12.0, 26.0, dist)) * smoothstep(2.0, 6.0, dist) && fluff > 0.46 + rim * 1.6) discard_fragment();
        } else if (sheet) {
            // Every bunch is a disc of paper: one colour, a few dry strokes of the brush, a white cut edge.
            float2 u = float2(dot(in.wp, float3(0.8, 0.35, -0.6)), in.wp.y * 0.8 - in.wp.x * 0.3);
            float strokes = near > 0.0 ? lkNoise(N, float2(u.x * 1.5, u.y * 13.0)) : 0.5;
            float tone = lkNoise(N, mid0.xz * 0.30 + mid0.y * float2(0.13, -0.21));        // a few balls together make a sheet
            small = 0.5 + 0.6 * (floor(clamp(tone * 1.6 - 0.3, 0.0, 0.99) * 4.0) / 3.0 - 0.5) + (own - 0.5) * 0.7 + (strokes - 0.5) * 0.65 * near;
            // The cut edge is as wide as a finger near by, and never thinner than a pixel until far off.
            float wide = kind == 1 ? sqrt(clamp(0.012 + dist * 0.0013, 0.0, 0.14)) + 0.06 * (strokes - 0.5) * near : 0.26;
            white = (1.0 - smoothstep(wide, wide + 0.04, rim)) * (kind == 1 ? smoothstep(-0.55, -0.25, n.y) : 1.0) * (1.0 - smoothstep(75.0, 130.0, dist));
            // Where the same crown goes on behind the edge it only shows as a fold.
            if (kind == 1 && grid && white > 0.0) {
                float more = lkOcc(occ, wu, in.wp + n * 0.9 + ray * 1.1);
                if (more < 0.5) more = lkOcc(occ, wu, in.wp + n * 1.5 + ray * 2.6);
                white *= mix(1.0, 0.10, more);
            }
        } else if (ragged && kind == 1) {
            float cut = 1.0 - smoothstep(12.0, 26.0, dist);
            if (rim < 0.45 * cut && small > 0.30 + rim * 1.5) discard_fragment();
        }
        float3 out = float3(0.0);
        float sun = 0.70, open = 0.80;
        if (grid && dist < 120.0) {
            float3 p = in.wp + tilt * 0.7 + leaf * 1.7;
            if (sheet && kind == 1) p = mid0 + float3(0, 0.35, 0);          // a piece of paper has the same light all over
            // Further off the last step into the crown is taken to be like the one before.
            float s1 = 0.0, s2 = 0.0, s3 = 0.0, deep = 1.0 - smoothstep(34.0, 50.0, dist);
            if (L.night < 1.0) {
                s1 = lkOcc(occ, wu, p + L.dir * 1.3); s2 = s3 = lkOcc(occ, wu, p + L.dir * 2.5);
                if (deep > 0.0) s3 = mix(s3, lkOcc(occ, wu, p + L.dir * 4.2), deep);
            }
            if (wool && kind == 1) deep *= 1.0 - smoothstep(16.0, 26.0, dist);
            float u1 = lkOcc(occ, wu, p + float3(0, 1.3, 0)), u2 = u1;
            if (deep > 0.0) u2 = mix(u1, lkOcc(occ, wu, p + float3(0, 2.6, 0)), deep);
            // Which way is out of the crown: away from where the other leaves are.
            float round = wool ? 1.0 - smoothstep(14.0, 26.0, dist) : 1.0 - smoothstep(36.0, 60.0, dist);
            if (round > 0.0 && !sheet) {
                const float3 q[4] = { float3(1, 1, 1), float3(-1, 1, -1), float3(1, -1, -1), float3(-1, -1, 1) };
                for (int i = 0; i < 4; ++i) out -= q[i] * lkOcc(occ, wu, p + q[i] * 1.25) * round;
            }
            float fade = smoothstep(80.0, 120.0, dist);
            sun = mix(1.0 - (0.46 * s1 + 0.32 * s2 + 0.22 * s3), sun, fade);
            open = mix(1.0 - (0.34 * u1 + 0.26 * u2), open, fade);
        }
        float3 m = sheet && kind == 1 ? normalize(float3(own - 0.5, 0.75, 0.5 - own)) : kind == 1 ? normalize(n * 0.42 + out * 0.34 + tilt * 0.6 + leaf * 0.7 + float3(0, 0.12, 0))
                             : normalize(n + tilt * 0.5 + leaf * 0.8);
        float lit = clamp((dot(m, L.dir) + 0.45) / 1.45, 0.0, 1.0) * sun;
        // Paint keeps the shape of the crown and only gathers the light into three tones.
        if (wool) m = normalize(n * 0.95 + out * 0.26 + leaf * 0.6 + float3(0, 0.10, 0));
        lit = wool ? clamp((dot(m, L.dir) + 0.45) / 1.45, 0.0, 1.0) * mix(sun, 1.0, 0.15) : lit;
        float tones = 0.12 + 0.36 * smoothstep(0.14, 0.24, lit) + 0.40 * smoothstep(0.44, 0.56, lit);
        lit = mix(lit, tones, sheet ? 1.0 : K.brush.x * 0.6);
        float through = clamp(dot(ray, L.dir), 0.0, 1.0);
        through *= through; through *= through;
        // Shade under leaves is dim, not blue: it is the sky seen through a roof of green.
        float3 amb = mix(L.sky, float3(lkLuma(L.sky)), max(0.30, K.leafSun.w)) * open * mix(0.62, 1.0, m.y * 0.5 + 0.5) * 1.08 + L.bounce * 0.28;
        // How far a leaf stays green in coloured light.
        float3 beam = mix(L.sun, float3(lkLuma(L.sun)), K.leafSun.w);
        col *= (0.82 + 0.36 * small) * (1.05 - 0.34 * gap);
        float edge = (1.0 - rim) * (1.0 - rim) * (1.0 - rim) * (sheet ? 0.0 : 1.0);
        col = mix(col, float3(0.95, 0.94, 0.88), white);
        col = mix(col, float3(0.96, 0.88, 0.70), sew * 0.85);
        float3 lamp = lkLamp * here.y * here.y * (1.0 - 0.75 * L.day) * (0.55 + 0.45 * small);
        col = col * (amb + beam * lit * 1.18 + lamp)
            + (1.0 - white) * K.leafSun.rgb * L.sun * sun * (through * open + 0.18 * lit + 0.20 * edge) * (kind == 1 ? 1.0 : 0.45);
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
            float tip = clamp(float(in.tip), 0.0, 1.0);
            col *= mix(0.86, 1.34, min(tip * 1.6, 1.0)) * lkLit(K, L, float3(0, 1, 0), 0.38 + 0.62 * max(L.dir.y, 0.0), sun, here.x, here.y, 1.0);
            float through = clamp(dot(ray, L.dir), 0.0, 1.0); through *= through;
            col += K.leafSun.rgb * L.sun * through * through * sun * tip;
        } else {
            bool bark = false;
            if (kind == 3) {                                 // a trunk is round: its picture goes around it three times
                uint log = in.info.x > 3.18h ? 49u : in.info.x > 3.06h ? 22u : 21u;
                ushort l = n.y > 0.7 ? P.layers[log].x : P.layers[log].y;
                if (l != 0) {
                    constexpr sampler s(filter::linear, mip_filter::linear, address::repeat);
                    float2 uv = n.y > 0.7 ? in.wp.xz : float2(atan2(n.x, n.z) * 0.4774648, -in.wp.y);
                    col = lkInk(P.stack.sample(s, uv, (uint(l) & 4095u) - 1u, level(log2(max(dist * 0.24, 1.0)))).rgb);
                    bark = true;
                }
            }
            if (kind == 3 && !bark) col *= mix(1.0, 0.74 + 0.52 * lkNoise(N, float2(atan2(n.x, n.z + 1e-4) * 3.2, in.wp.y * 0.9)),
                                      1.0 - smoothstep(30.0, 80.0, dist));
            float turn = clamp((dot(n, L.dir) + 0.20) / 1.20, 0.0, 1.0);
            if (kind == 0 && K.trees.x > 1.5) {                 // paper: flat, with a white edge
                float edge = 1.0 - smoothstep(0.34, 0.42, abs(dot(n, ray)));
                col = mix(col, float3(0.96, 0.95, 0.90), edge * float(in.tip) * (1.0 - smoothstep(18.0, 34.0, dist)));
                turn = 0.35 + 0.45 * step(0.0, dot(n, L.dir));
            } else if (kind == 0 && K.trees.x > 0.5) {          // felt: short fibres
                col *= 1.0 + 0.5 * (lkNoise3(N, in.wp * 38.0).x - 0.5) * (1.0 - smoothstep(4.0, 12.0, dist));
            }
            col *= lkLit(K, L, n, turn, sun, open * here.x, here.y, 1.0);
        }
    }
    col += float3(in.col) * float3(0.34, 0.30, 0.32) * 0.10 * max(L.night, 1.0 - here.x);
    col = lkGrey(K, col, float(in.info.y));
    if (wu.underwater > 0.5) return float4(lkWet(K, L, col, dist), 1.0);
    return float4(mix(col, lkFar(L, ray), lkHaze(K, dist, in.wp.y, in.wp.y - rel.y)), 1.0);
}
fragment float4 propFmain(PropVOut in [[stage_in]], constant WaterUniforms& wu [[buffer(2)]],
                          constant LkTable& K [[buffer(7)]], texture3d<uint, access::read> occ [[texture(0)]],
                          constant float4& boxAt [[buffer(8)]], texture3d<float> box [[texture(7)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]],
                          constant ushort4* layers [[buffer(9)]], texture2d_array<float> stack [[texture(10)]]) {
    return lkProp({ evenNoise, deepNoise }, in, wu, K, occ, boxAt, box, false, { layers, stack });
}
// Leaves close by, with an edge made of leaves. Only for them: a shader that can leave out a
// pixel makes the graphics chip paint every leaf that hides behind another one.
fragment float4 propRaggedFmain(PropVOut in [[stage_in]], constant WaterUniforms& wu [[buffer(2)]],
                                constant LkTable& K [[buffer(7)]], texture3d<uint, access::read> occ [[texture(0)]],
                                constant float4& boxAt [[buffer(8)]], texture3d<float> box [[texture(7)]], texture2d<float> evenNoise [[texture(8)]],
                          texture3d<float> deepNoise [[texture(9)]],
                          constant ushort4* layers [[buffer(9)]], texture2d_array<float> stack [[texture(10)]]) {
    return lkProp({ evenNoise, deepNoise }, in, wu, K, occ, boxAt, box, true, { layers, stack });
}
"""

    /// People and animals.
    static let lookEntity = """
// open: how much of the sky a spot sees past the rest of the body.
static float4 entLit(EOut in, float open, constant EShadowU& es, texture3d<uint, access::read> occ,
                     texture3d<uint, access::read> occCoarse, constant LkTable& K, constant float4& boxAt,
                     texture3d<float> box) {
    if (in.sat < 0.0) return float4(in.color, 1.0);
    LkLight L = lkLight(K, es.sunDirTime.xyz);
    float dist = length(in.rel);
    float3 ray = in.rel / max(dist, 1e-3), n = normalize(in.worldNrm);
    float3 col = lkClassic(in.color);
    float vis = 1.0;
    if (es.params.x > 0.5 && L.dir.y > -0.05 && dot(n, L.dir) > 0.0)
        vis = entMarchSun(occ, occCoarse, es.voxOrigin.xyz, es.voxDims.xyz, in.worldPos + n * 0.25, L.dir, es.voxOrigin.w);
    float2 here = lkPlace(box, boxAt, in.worldPos + n * 0.4, float2(1.0, 0.0));
    float3 body = col * lkLit(K, L, n, clamp((dot(n, L.dir) + 0.25) / 1.25, 0.0, 1.0), vis, here.x, here.y, open);
    // Nobody is ever only a black shape, at night or in a cave.
    body += col * float3(0.50, 0.44, 0.46) * mix(0.25, 0.46, L.night) * max(L.night, 1.0 - here.x);
    // A thin bright edge from the sky so that people and animals stand out.
    float rim = 1.0 - clamp(dot(n, -ray), 0.0, 1.0);
    body += (L.sky + L.sun * 0.25 * vis) * rim * rim * rim * clamp(n.y * 0.5 + 0.6, 0.0, 1.0) * 0.30 * here.x;
    body += float3(0.36, 0.46, 0.68) * L.night * rim * rim * (0.35 + 0.65 * clamp(n.y + 0.4, 0.0, 1.0)) * 0.32;      // and from the moon
    body = lkGrey(K, body, clamp(in.sat, 0.0, 1.0));
    return float4(mix(body, lkFar(L, ray), lkHaze(K, dist, in.worldPos.y, in.worldPos.y - in.rel.y)), 1.0);
}
"""

    /// The last step before the screen.
    static let lookPost = """
// Holds colours up to about 0.7 as they are, then bends the bright ones over softly.
static float3 lkTone(constant LkTable& K, float3 c) {
    c = max(c, 0.0);
    float m = max(c.r, max(c.g, c.b));
    if (m > 0.70) {
        float k = 0.70 + 0.30 * (1.0 - exp(-(m - 0.70) / 0.30 * 0.80));
        c = mix(c * (k / m), float3(k), smoothstep(1.2, 4.0, m) * 0.7);
    }
    float l = lkLuma(c);
    c = mix(float3(l), c, K.air.w) + K.shade.rgb * (1.0 - smoothstep(0.0, 0.6, l));
    return clamp(c, 0.0, 1.0);
}
static float3 lkGreyWash(constant LkTable& K, float3 c, float haze) {
    haze = clamp(haze, 0.0, 1.0);
    return mix(c, lkLuma(c) * K.paper.rgb, min(haze * 0.85, 1.0)) * (1.0 - haze * 0.10);
}
"""
}
