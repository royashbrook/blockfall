/// Figures (#362): one bending skin per body, and a face that is painted on it. The light is the
/// same as for everything else that moves, see entLit.
extension EntityRenderer {
    static let figureShaders = """
struct FCorner { float3 place; float3 facing; uchar4 bones; float shade; };
// The order of Figure in Figures.swift.
struct Figure {
    float4 colour[12];      // w: 1 glows
    float4 eyes;            // half width, half height, distance from the middle, height on the head
    float4 gaze;            // look sideways, look up, lid (1 open, 0 shut), kind: 0 dark, 1 white with an iris
    float4 brow;            // height above the eye, tilt, thickness, half length
    float4 mouth;           // half width, how much it curves up, how open, height on the head
    float4 head;            // middle of the head as it was modelled, and its size
    float4 at;              // x and z from the camera, how much colour, flash
    float4 coat;            // pattern, how small, from and up to which height
    float4 middle, front;   // of the head: see Figures.swift
    float4 wear, more;
    float4 made, yarn;    // 0 clay, 1 felt, 2 paper; how much of its grain shows; eyes; shine. yarn.w: how strong colours are
};
struct FOut {
    float4 position [[position]];
    float3 worldPos, worldNrm, rel, face;       // face: place on the head, 1 is its size
    float  shade, open;
    uint   who [[flat]], colour [[flat]];
};
struct FigureUniforms { float4x4 viewProj; float4 camPosH; float4 hull, ink; };

vertex FOut figureV(uint vid [[vertex_id]], uint iid [[instance_id]],
                    device const FCorner* corners [[buffer(0)]],
                    constant FigureUniforms& u [[buffer(1)]],
                    device const Figure* figures [[buffer(3)]],
                    device const float4x4* bones [[buffer(4)]],
                    device const uint* draws [[buffer(5)]]) {
    FCorner c = corners[vid];
    uint who = draws[iid];
    device const Figure& f = figures[who];
    float share = float(c.bones.z) / 255.0;
    float4x4 m = bones[who * FIGURE_BONES + c.bones.x] * share + bones[who * FIGURE_BONES + c.bones.y] * (1.0 - share);
    float3 wp = (m * float4(c.place, 1.0)).xyz;
    FOut o;
    // People are lit like the blocks around them: flat sides with soft edges, not like balls.
    float3 facing = f.gaze.w > 1.5 || (c.bones.w & 128) != 0 ? c.facing : sign(c.facing) * pow(abs(c.facing), float3(f.made.x > 1.5 ? 4.0 : 1.8));
    o.worldNrm = normalize((m * float4(facing, 0.0)).xyz);
    float2 hd = f.at.xy;                                    // one drop for the whole body
    hd -= BFE_HORIZON_PERIOD * rint(hd / BFE_HORIZON_PERIOD);
    float dy = -BFE_HORIZON_K * u.camPosH.w * min(dot(hd, hd), BFE_HORIZON_D2CAP);
    o.position = u.viewProj * float4(wp.x, wp.y + dy, wp.z, 1.0);
    o.rel = wp;
    o.worldPos = wp + u.camPosH.xyz;
    o.shade = clamp(0.62 + 0.28 * o.worldNrm.y + 0.10 * o.worldNrm.x, 0.0, 1.0);
    o.open = c.shade;
    o.who = who;
    o.colour = c.bones.w;
    o.face = (c.place - f.head.xyz) / f.head.w;
    return o;
}

// Inside is below zero, one pixel wide at the edge whatever the distance.
static float fgInk(float d) { return 1.0 - smoothstep(-0.7, 0.7, d / max(fwidth(d), 1e-5)); }
static float fgLine(float2 p, float2 a, float2 b) {
    float2 ab = b - a; return length(p - a - ab * clamp(dot(p - a, ab) / dot(ab, ab), 0.0, 1.0));
}

// Soft noise in the model, so it sticks to the figure.
static float fgHash(float3 p) { p = fract(p * float3(0.1031, 0.1030, 0.0973)); p += dot(p, p.yxz + 33.33); return fract((p.x + p.y) * p.z); }
static float fgNoise(float3 p) {
    float3 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    float4 a = float4(fgHash(i), fgHash(i + float3(1,0,0)), fgHash(i + float3(0,1,0)), fgHash(i + float3(1,1,0)));
    float4 b = float4(fgHash(i + float3(0,0,1)), fgHash(i + float3(1,0,1)), fgHash(i + float3(0,1,1)), fgHash(i + float3(1,1,1)));
    a = mix(a, b, f.z); a.xy = mix(a.xy, a.zw, f.y); return mix(a.x, a.y, f.x);
}
// What everybody is made of: fibres and a soft edge for felt, grain and a white cut edge for paper.
static float3 fgStuff(float3 c, float3 p, float3 n, float3 rel, device const Figure& f) {
    if (f.made.x < 0.5) return c;
    float dist = length(rel), near = (1.0 - smoothstep(5.0, 14.0, dist)) * f.made.y;
    float rim = 1.0 - clamp(-dot(n, rel) / max(dist, 1e-3), 0.0, 1.0);
    if (f.made.x < 1.5) {
        if (near > 0.0) {
            // Fibres lie in all directions, so three layers of long, thin noise.
            float a = fgNoise(p * float3(38.0, 150.0, 60.0)), b = fgNoise((p.yzx + 3.0) * float3(130.0, 34.0, 80.0)), tuft = fgNoise(p * 17.0);
            c *= 1.0 + near * (0.34 * (a + b - 1.0) + 0.20 * (tuft - 0.5));
        }
        return mix(c, c * 1.25 + 0.05, rim * rim * f.made.y);                        // fuzz catches the light at the edge
    }
    if (near > 0.0) {
        float sheet = fgNoise(p * float3(26.0, 9.0, 26.0)), fibre = fgNoise(p * 120.0);
        c *= 1.0 + near * (0.16 * (sheet - 0.5) + 0.10 * (fibre - 0.5));
    }
    return c;
}

// The face, painted on the front of the head: cheeks, mouth, eyes, brows.
static float3 fgFace(float3 c, float3 at, device const Figure& f) {
    float2 p = at.xy;
    float side = p.x < 0.0 ? -1.0 : 1.0;
    float2 e = float2(abs(p.x) - f.eyes.z, p.y - f.eyes.w);
    bool paper = f.made.x > 1.5;
    float3 pen = float3(0.13, 0.12, 0.25);
    if (paper) {                                            // two strokes for a cheek, one for the nose
        float2 k = float2(abs(p.x) - f.eyes.z * 1.62, p.y - f.eyes.w + 0.34);
        float hatch = min(fgLine(k, float2(-0.055, -0.045), float2(0.0, 0.045)), fgLine(k, float2(0.015, -0.045), float2(0.070, 0.045))) - 0.013;
        c = mix(c, f.colour[9].rgb * 0.92, fgInk(hatch));
        float2 q = p - float2(0.02, f.eyes.w - 0.20);
        c = mix(c, pen, fgInk(max(abs(length(q / float2(1.0, 0.85)) - 0.062) - 0.013, max(-q.x - 0.035, q.y - 0.036))));
    } else    c = mix(c, f.colour[9].rgb, 0.55 * smoothstep(1.0, 0.15, length((float2(abs(p.x), p.y) - float2(f.eyes.z * 1.55, f.eyes.w - 0.36)) / float2(0.24, 0.17))));

    // A mouth is the space between two bows. Shut, it is a line. Open, it is a round bowl.
    float2 m = p - float2(0.0, f.mouth.w);
    float along = clamp(m.x / f.mouth.x, -1.0, 1.0), gape = smoothstep(0.0, 0.08, f.mouth.z);
    float bow = f.mouth.y * (along * along - 0.5) * (1.0 - 0.72 * gape) + f.more.z * m.x;
    float upper = m.y - bow - 0.018, lower = bow - f.mouth.z * sqrt(max(1.0 - along * along, 0.0)) - 0.018 - m.y;
    float lips = max(max(upper, lower), abs(m.x) - f.mouth.x);
    float3 inside = mix(f.colour[8].rgb, float3(0.86, 0.42, 0.40), gape * smoothstep(-0.35, -0.8, (m.y - bow) / max(f.mouth.z, 0.01)));
    if (f.more.y > 0.5) inside = mix(float3(0.95, 0.94, 0.90), f.colour[8].rgb, fgInk(max(abs(upper + 0.012), abs(lips) - 0.004) - 0.016));
    if (paper && gape < 0.5) inside = pen;
    c = mix(c, inside, fgInk(lips));
    int marks = int(f.more.w + 0.5);
    if ((marks & 2) != 0) {                                 // freckles
        float2 k = float2(abs(p.x) - f.eyes.z * 1.05, p.y - f.eyes.w + 0.26);
        float dots = min(min(length(k - float2(-0.05, 0.02)), length(k - float2(0.03, -0.03))), min(length(k - float2(0.08, 0.04)), length(k - float2(-0.01, 0.07))));
        c = mix(c, c * float3(0.78, 0.66, 0.60), fgInk(dots - 0.016));
    }

    float2 r = f.eyes.xy;
    float lid = f.gaze.z;
    if (f.made.z > 0.5 && lid > 0.12 && (marks & 4) == 0) {
        float2 look = float2(f.gaze.x * side, f.gaze.y);
        if (f.made.z < 1.5) {                               // a small shiny bead, as on a teddy bear
            float size = max(r.x, r.y) * 0.74; float2 q = float2(e.x, e.y / max(lid, 0.3));
            c = mix(c, c * 0.72, fgInk(length(q - float2(0.0, -0.018)) - size * 1.10));       // it presses into the felt
            c = mix(c, mix(float3(0.10, 0.07, 0.07), f.colour[7].rgb, 0.40 * smoothstep(size * 0.4, -size, q.y)), fgInk(length(q) - size));
            c = mix(c, float3(1.0), fgInk(length(q - size * float2(0.30 * side + 0.05, 0.36)) - size * 0.27));
            c = mix(c, float3(1.0), 0.6 * fgInk(length(q - size * float2(-0.30, -0.34)) - size * 0.12));
        } else {                                            // one drop of ink, and a lash drawn over it
            float2 q = e - look * r * 0.18;
            float drop = (length(q / (r * float2(0.62, 0.86 * lid))) - 1.0) * r.x * 0.62;
            float dark = 1.0 - smoothstep(0.30, 0.52, dot(f.colour[0].rgb, float3(0.3, 0.6, 0.1)));
            c = mix(c, float3(0.97, 0.95, 0.90), dark * fgInk(drop - 0.011));
            c = mix(c, float3(0.13, 0.12, 0.25), fgInk(drop));
            c = mix(c, float3(1.0), fgInk(length(q - float2(0.022 * side, 0.030)) - 0.020) * step(0.6, lid));
            float arc = abs(length((e - float2(0.0, -0.05)) / float2(1.0, 1.05)) - r.y * 1.62) - 0.013;
            c = mix(c, float3(0.13, 0.12, 0.25), fgInk(max(arc, r.y * 0.95 - e.y)));
        }
    } else if (lid > 0.12 && (marks & 4) == 0) {
        float ball = (length(e / r) - 1.0) * min(r.x, r.y);
        // The upper lid is a bow that comes down over the eye. Even wide open it rests on the iris.
        float across = e.x / r.x, lidY = r.y * (mix(-0.70, 0.64, lid) - 0.34 * lid * across * across);
        float2 look = float2(f.gaze.x * side, f.gaze.y), i = e - look * r * 0.24 - float2(0.0, r.y * 0.04);
        float ir = min(r.x, r.y) * (f.gaze.w > 0.5 ? f.wear.w : 1.0);
        float3 ball3 = f.gaze.w > 0.5 ? float3(0.93, 0.91, 0.87) : f.colour[7].rgb;
        if (f.gaze.w > 0.5) {
            ball3 = mix(ball3, f.colour[7].rgb, fgInk(length(i) - ir));
            ball3 = mix(ball3, float3(0.07, 0.06, 0.08), fgInk(length(i) - ir * 0.55));
        }
        float2 g = float2(i.x * side - ir * 0.30, i.y - ir * 0.26);
        ball3 = mix(ball3, float3(1.0), fgInk(length(g) - ir * (0.24 + 0.09 * f.more.x)));
        if (f.more.x > 0.5) ball3 = mix(ball3, float3(1.0), fgInk(length(g + ir * float2(0.62, 0.66)) - ir * 0.15));
        c = mix(c, c * 0.92, fgInk(max(ball - 0.012, lidY - e.y)));                     // the lid itself
        c = mix(c, ball3, fgInk(max(ball, e.y - lidY)));
        c = mix(c, f.colour[7].rgb * 0.5, fgInk(max(abs(e.y - lidY) - 0.017, ball - 0.020)));
    } else {                                                // shut: a soft bow, as in sleep or a laugh
        float along = clamp(e.x / r.x, -1.0, 1.0);
        float way = (marks & 4) != 0 ? -1.4 : 1.0;          // laughing eyes bow the other way
        c = mix(c, f.colour[7].rgb * 0.6, fgInk(max(abs(e.y + r.y * 0.10 - way * 0.08 * (along * along - 0.4)) - 0.024, abs(e.x) - r.x * 1.1)));
    }
    float2 b = e - float2(0.0, r.y + f.brow.x);
    b.y += 0.055 * (b.x / f.brow.w) * (b.x / f.brow.w);             // a brow is a bow
    float bd = fgLine(b, float2(-f.brow.w, f.brow.y), float2(f.brow.w, -f.brow.y)) - f.brow.z * (1.0 - 0.35 * abs(b.x) / f.brow.w);
    c = mix(c, f.colour[4].rgb * 0.9, fgInk(bd) * step(0.001, f.brow.z));
    if ((marks & 1) != 0) {                                 // spectacles
        float rim = min(abs(length(e / float2(1.0, 0.94)) - 0.185) - 0.013, max(abs(e.y - 0.02) - 0.012, max(0.185 - length(e), -e.x * 1.0 - 9.0)));
        c = mix(c, float3(0.36, 0.27, 0.18), fgInk(rim));
    }
    return c;
}

// An animal's face: round eyes that look out to the sides (eyes: where, and how big), and nostrils.
static float3 fgSides(float3 c, float3 at, device const Figure& f) {
    float3 p = float3(abs(at.x), at.yz), e = p - f.eyes.xyz;
    // Nostrils and a small smile, at the front where the mouth says: how wide, how much of a bow, how far out, how high.
    if (p.z > f.mouth.z) {
        c = mix(c, f.colour[8].rgb, fgInk(length((p.xy - float2(f.mouth.x * 0.55, f.mouth.w + 0.38)) / float2(1.0, 0.7)) - 0.055));
        float along = min(p.x / f.mouth.x, 1.0);
        c = mix(c, f.colour[8].rgb, fgInk(max(abs(p.y - f.mouth.w - f.mouth.y * (along * along - 0.5)) - 0.028, p.x - f.mouth.x)));
    }
    if (dot(e, e) > 1.0) return c;
    float r = f.eyes.w, lid = f.gaze.z;
    float d = lid > 0.12 ? length(float3(e.x, e.y / max(lid, 0.2), e.z)) - r : max(abs(e.y) - 0.035, length(e) - r);
    c = mix(c, f.colour[7].rgb, fgInk(d));
    if (lid > 0.4) c = mix(c, float3(1.0), fgInk(length(e - float3(0.02, r * 0.38, r * 0.30)) - r * 0.30));
    return c;
}

// Patches of colour 10 with light lines between them, like dry earth. They fade out below and above.
static float3 fgCoat(float3 c, float3 p, device const Figure& f) {
    float3 q = p * f.coat.y, i = floor(q), w = q - i;
    float a = 9.0, b = 9.0;                                 // the nearest two middles
    for (int z = -1; z <= 1; ++z) for (int y = -1; y <= 1; ++y) for (int x = -1; x <= 1; ++x) {
        float3 o = float3(x, y, z), h = fract(sin(float3(dot(i + o, float3(127.1, 311.7, 74.7)), dot(i + o, float3(269.5, 183.3, 246.1)),
                                                        dot(i + o, float3(113.5, 271.9, 124.6)))) * 43758.5453);
        float d = length(o + 0.2 + h * 0.6 - w);
        if (d < a) { b = a; a = d; } else if (d < b) b = d;
    }
    float room = smoothstep(f.coat.z - 0.10, f.coat.z + 0.16, p.y) * (1.0 - smoothstep(f.coat.w - 0.06, f.coat.w, p.y));
    if (f.coat.x > 6.5) return mix(c, f.colour[10].rgb, fgInk(a - 0.26 * room) * step(0.01, room));      // light spots on the back
    return mix(c, f.colour[10].rgb, fgInk((0.15 + 0.5 * (1.0 - room)) - (b - a)) * room);
}

// Woven into the shirt in colour 10: 2 checks, 3 stripes across, 4 dots.
static float3 fgCloth(float3 c, float3 p, device const Figure& f) {
    // Around the body and up. On a sleeve, around the arm and along it, with a seam at the shoulder.
    float2 q = float2(atan2(p.x, p.z) * 0.19, p.y);
    float2 s = float2(abs(p.x) - 0.158, p.y - 0.815);
    if (s.x > 0.022 && p.y > 0.50) q = float2(atan2(p.z, dot(s, float2(0.60, 0.80))) * 0.072, dot(s, float2(0.80, -0.60)));
    q *= f.coat.y;
    float2 w = abs(fract(q) - 0.5);
    float soft = clamp(1.4 - max(fwidth(q.x), fwidth(q.y)) * 2.0, 0.0, 1.0);        // gone before it would flicker
    float ink = 0.0;
    if (f.coat.x > 5.5) {                                   // 6 quilted: slanting seams
        float2 k = abs(fract(float2(q.x + q.y, q.x - q.y) * 0.7) - 0.5);
        ink = fgInk(min(k.x, k.y) - 0.045);
    } else if (f.coat.x < 2.5) ink = 0.42 * (fgInk(w.x - 0.20) + fgInk(w.y - 0.20)) + 0.25 * fgInk(abs(w.y - 0.36) - 0.02);
    else if (f.coat.x < 3.5) ink = fgInk(w.y - 0.22);
    else if (f.coat.x > 4.5) {                              // 5 bark: long lines that waver and break off
        float line = floor(q.x), x = fract(q.x) - 0.5 + 0.20 * sin(q.y * 1.7 + line * 2.3);
        ink = fgInk(abs(x) - 0.085) * smoothstep(-0.55, -0.35, sin(q.y * 1.15 + line * 4.7));
    }
    else ink = fgInk(length(float2(fract(q.x + 0.5 * step(0.5, fract(q.y * 0.5))) - 0.5, fract(q.y) - 0.5)) - 0.20);
    return mix(c, f.colour[10].rgb, clamp(ink, 0.0, 1.0) * soft * f.coat.z);
}

// Clothes over the shirt, below zero inside. All of them are painted, so they cost no corners.
static float fgOver(float3 p, float kind) {
    float x = abs(p.x), y = p.y;
    if (kind < 1.5) {                                       // apron: a skirt and a bib in front, straps and a tie
        float d = min(max(abs(x - 0.086) - 0.019, 0.60 - y), abs(y - 0.572) - 0.013);
        return p.z < 0.0 ? d : min(d, min(max(x - 0.148, y - 0.575), max(x - 0.105, abs(y - 0.640) - 0.085)));
    }
    if (kind < 2.5) return p.z < 0.0 ? 0.44 - y : max(0.036 + max(0.0, y - 0.62) * 0.24 - x, 0.43 + x * 0.2 - y);     // vest
    if (kind < 3.5) return x - 0.112;                       // tabard
    if (kind < 4.5) return abs(y - 0.480) - 0.019;          // belt
    if (kind > 5.5) return max(max(x - 0.150, abs(y - 0.655) - 0.150), -(length(float2(x, y - 0.850)) - 0.085));     // breastplate, on both sides
    return 0.700 + 0.9 * max(0.0, 0.10 - x) * step(0.0, p.z) - y;       // shawl, crossed in front
}
// The sign of the trade on the chest.
static float fgSign(float2 q, float sign) {
    if (sign < 1.5) {                                       // a leaf, leaning
        q = float2(q.x * 0.82 - q.y * 0.57, q.x * 0.57 + q.y * 0.82);
        float side = abs(q.x), blade = length(float2(side + 0.036, q.y - 0.006)) - 0.064;
        return min(max(blade, 0.0035 - side), max(side - 0.0035, abs(q.y + 0.050) - 0.016));
    }
    float r = length(q);
    if (sign < 2.5) return max(r - 0.036 - 0.012 * cos(5.0 * atan2(q.x, q.y)), 0.011 - r);                          // a flower
    if (sign < 3.5) { float2 a = sqrt(abs(q)); return (a.x + a.y - 0.245) * 0.12; }                                 // a spark
    if (sign < 4.5) {                                       // a lantern with its flame
        float2 b = abs(q) - float2(0.022, 0.028);
        float glass = abs(length(max(b, 0.0)) + min(max(b.x, b.y), 0.0) - 0.007) - 0.004;
        return min(min(glass, length(q * float2(1.5, 1.0)) - 0.016), abs(length(q - float2(0.0, 0.043)) - 0.010) - 0.0035);
    }
    float2 low = abs(float2(abs(q.x) - 0.022, q.y + 0.017)) - float2(0.018, 0.013), high = abs(q - float2(0.0, 0.017)) - float2(0.018, 0.013);
    return min(max(low.x, low.y), max(high.x, high.y));     // three stones
}
// What people wear, with drawn lines as on the stone and the wood: hems, seams, soles, strands of hair.
static float3 fgDress(float3 c, float3 p, uint slot, float3 rel, device const Figure& f) {
    float near = 1.0 - smoothstep(5.0, 11.0, length(rel)), d = 1.0;
    if (slot == 1u) {
        float2 s = float2(abs(p.x) - 0.158, p.y - 0.815);
        float down = dot(s, float2(0.80, -0.60));
        if (s.x > 0.022 && p.y > 0.50) {
            float bare = f.wear.y - down;
            c = mix(c, f.colour[0].rgb, fgInk(bare));
            d = min(abs(min(0.372, f.wear.y) - down) - 0.0035, abs(down - 0.020) - 0.003);
        } else {
            d = min(abs(p.y - 0.402), abs(p.y - 0.222)) - 0.0035;      // of the shirt, of a skirt
            if (f.wear.x > 0.5) {
                float over = fgOver(p, f.wear.x);
                c = mix(c, f.colour[5].rgb, fgInk(over));
                d = min(max(d, -over), abs(over) - 0.0038);
                if (f.made.x > 1.5) c = mix(c, f.yarn.rgb, fgInk(max(over, -over - 0.0085)) * near);        // a sheet laid on top shows its cut edge
                if (f.wear.z > 0.5 && p.z > 0.0) c = mix(c, f.colour[6].rgb, fgInk(fgSign(p.xy - float2(0.0, 0.645), f.wear.z)));
            }
        }
    } else if (slot == 2u) {
        d = min(abs(p.y - 0.128) - 0.0035, max(abs(p.z) - 0.003, 0.14 - abs(p.x)));
    } else if (slot == 3u) {
        d = min(abs(p.y - 0.034) - 0.004, max(abs(p.y - 0.090 - p.z * 0.2) - 0.0035, 0.02 - p.z));
    } else if (slot == 4u) {                                // strands from the crown down
        float3 h = p - f.head.xyz;
        float around = atan2(h.x, h.z + 0.02) * 3.4, line = floor(around);
        float x = fract(around) - 0.5 + 0.22 * sin(h.y * 17.0 + line * 2.1);
        d = max(abs(x) - 0.055, h.y - 0.15 - 0.03 * sin(line * 5.3)) * 0.06;
        if (f.made.x > 0.5 && f.made.x < 1.5) {             // hair of wool: thick yarn, twisted
            float yarn = fract(around * 1.7) - 0.5, twist = sin((h.y * 95.0 + yarn * 9.0));
            c *= 1.0 + near * (0.30 * (0.5 - 4.0 * yarn * yarn) + 0.10 * twist);
        }
    }
    if (f.made.x > 0.5 && f.made.x < 1.5 && slot != 4u) {   // felt is sewn: short light stitches along every line
        float along = fract((abs(p.x) * 1.3 + p.y + abs(p.z) * 1.1) * 26.0);
        return mix(mix(c, c * 0.80, fgInk(d - 0.004) * near), f.yarn.rgb, fgInk(d) * near * smoothstep(0.30, 0.36, along) * (1.0 - smoothstep(0.90, 0.96, along)));
    }
    return mix(c, c * 0.55, fgInk(d) * near);
}

fragment float4 figureF(FOut in [[stage_in]], device const Figure* figures [[buffer(3)]], ENT_LIGHT) {
    device const Figure& f = figures[in.who];
    float4 c = f.colour[in.colour & 127u];
    float3 rest = in.face * f.head.w + f.head.xyz;          // where this spot is on the model
    if ((f.coat.x == 1.0 || f.coat.x > 6.5) && (in.colour & 127u) == 0u) c.rgb = fgCoat(c.rgb, rest, f);
    if (f.coat.x > 1.5 && f.coat.x < 6.5 && (in.colour & 127u) == 1u) c.rgb = fgCloth(c.rgb, rest, f);
    uint slot = in.colour & 127u;
    bool person = f.gaze.w < 1.5;
    if (person) c.rgb = fgDress(c.rgb, rest, slot, in.rel, f);
    float open = in.open;
    if ((in.colour & 128u) != 0u) {
        if (f.gaze.w > 1.5) c.rgb = fgSides(c.rgb, in.face, f);
        else if (in.face.z > 0.15) c.rgb = fgFace(c.rgb, in.face, f);
    }
    if ((in.colour & 128u) == 0u || in.face.z < 0.35 || f.gaze.w > 1.5) c.rgb = fgStuff(c.rgb, rest, normalize(in.worldNrm), in.rel, f);
    if (f.yarn.w != 1.0 && slot != 0u) c.rgb = clamp(mix(float3(dot(c.rgb, float3(0.3, 0.6, 0.1))), c.rgb, f.yarn.w), 0.0, 1.0);
    if (f.made.w > 0.0 && (slot == 4u || slot == 3u)) {     // one clean band of light, as if everything had just been washed
        float3 h = slot == 4u ? rest - f.head.xyz : rest - float3(sign(rest.x) * 0.105, 0.06, 0.05);
        float band = slot == 4u ? abs(h.y - 0.128 - 0.020 * cos(atan2(h.x, h.z) * 2.0)) - 0.012 : length((h - float3(0.0, 0.045, 0.045)) / float3(1.5, 1.0, 1.0)) - 0.018;
        if (slot == 4u) {                                   // a long and a short one, on the side of the sun
            float a = atan2(h.x, h.z);
            band = max(band, min(abs(a + 0.62) - 0.34, abs(a + 0.12) - 0.055) * 0.2);
        }
        c.rgb = mix(c.rgb, float3(1.0), f.made.w * 0.55 * fgInk(band));
    }
    // In the Grey everyone is pale and drowsy, and a little of their own colour is left.
    float grey = 1.0 - clamp(f.at.z, 0.0, 1.0);
    c.rgb = mix(c.rgb, float3(0.80, 0.77, 0.80), 0.26 * grey);
    EOut e;
    e.position = in.position;
#if BF_LOOK > 0
    c.rgb = pow(max(c.rgb, 0.0), 1.35);      // the looks light more softly, so clothes keep their colour
#endif
    e.color = mix(c.rgb, float3(1.0, 0.75, 0.70), f.at.w);
    e.shade = in.shade;
    e.sat = c.w > 0.5 ? -1.0 : max(f.at.z, 0.60);
    e.worldPos = in.worldPos; e.worldNrm = in.worldNrm;
    // A face gets one light all over. The edge of a shadow across it looks like a beard.
    float even = (in.colour & 128u) != 0u ? f.middle.w * smoothstep(-1.30, -0.95, in.face.y) * (1.0 - 0.45 * smoothstep(0.92, 1.02, in.face.z)) : 0.0;
    if (even > 0.0) {
        e.worldNrm = normalize(mix(normalize(in.worldNrm), normalize(f.front.xyz + float3(0.0, 0.45, 0.0)), 0.80 * even));
        e.worldPos = mix(in.worldPos, in.worldPos - in.rel + f.middle.xyz, even);
        e.shade = clamp(0.62 + 0.28 * e.worldNrm.y + 0.10 * e.worldNrm.x, 0.0, 1.0);
        open = mix(open, 0.78, 0.80 * even);
    }
#if BF_LOOK > 0
    e.rel = in.rel;
#endif
    if (f.made.x > 1.5) {                                   // paper is flat: one light for the whole figure
        e.worldNrm = normalize(f.front.xyz * 0.5 + float3(0.0, 1.0, 0.0));
        e.worldPos = in.worldPos - in.rel + f.middle.xyz;
        e.shade = 0.92; open = 1.0;
    }
    return entLit(e, open, ENT_PASS);
}

// Ink and torn paper around a figure: the figure once more, blown up, only its far side drawn.
vertex FOut outlineV(uint vid [[vertex_id]], uint iid [[instance_id]],
                     device const FCorner* corners [[buffer(0)]], constant FigureUniforms& u [[buffer(1)]],
                     device const Figure* figures [[buffer(3)]], device const float4x4* bones [[buffer(4)]], device const uint* draws [[buffer(5)]]) {
    FCorner c = corners[vid];
    uint who = draws[iid];
    device const Figure& f = figures[who];
    float share = float(c.bones.z) / 255.0;
    float4x4 m = bones[who * FIGURE_BONES + c.bones.x] * share + bones[who * FIGURE_BONES + c.bones.y] * (1.0 - share);
    // By hand: thicker here, thinner there. Torn paper goes in and out more quickly than a pen.
    float torn = u.hull.x > 0.02 ? 24.0 : 9.0;
    float wide = u.hull.x * (1.0 + u.hull.y * (fgNoise(c.place * torn + 7.0) * 1.5 - 0.75));
    float3 wp = (m * float4(c.place, 1.0)).xyz + normalize((m * float4(c.facing, 0.0)).xyz) * wide;
    FOut o;
    float2 hd = f.at.xy; hd -= BFE_HORIZON_PERIOD * rint(hd / BFE_HORIZON_PERIOD);
    float dy = -BFE_HORIZON_K * u.camPosH.w * min(dot(hd, hd), BFE_HORIZON_D2CAP);
    // It stands behind them by more than an arm is thick, at the same place in the picture. So it shows where somebody
    // ends, and not in the folds of a sleeve, beside the nose or between two locks.
    float3 seen = wp + float3(0.0, dy, 0.0);
    o.position = u.viewProj * float4(seen * (1.0 + 0.30 / max(length(seen), 0.3)), 1.0);
    o.rel = wp; o.worldPos = wp + u.camPosH.xyz; o.worldNrm = float3(0, 1, 0);
    o.face = 0.0; o.shade = 0.92; o.open = 1.0; o.who = who; o.colour = 0u;
    return o;
}
fragment float4 outlineF(FOut in [[stage_in]], device const Figure* figures [[buffer(3)]], constant FigureUniforms& u [[buffer(1)]], ENT_LIGHT) {
    device const Figure& f = figures[in.who];
    EOut e;
    e.position = in.position; e.color = mix(u.ink.rgb, float3(1.0, 0.75, 0.70), f.at.w); e.shade = 0.92; e.sat = max(f.at.z, 0.60);
    e.worldPos = in.worldPos - in.rel + f.middle.xyz; e.worldNrm = normalize(f.front.xyz * 0.5 + float3(0.0, 1.0, 0.0));
#if BF_LOOK > 0
    e.rel = in.rel;
#endif
    return entLit(e, 1.0, ENT_PASS);
}
""".replacingOccurrences(of: "FIGURE_BONES", with: "\(Figure.boneCount)")
}
