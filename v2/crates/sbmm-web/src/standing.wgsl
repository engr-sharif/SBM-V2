// Fences and power poles (sbmm-core/src/standing.rs says where each stands and
// what is only a common one).
//
// THIN ROUND THINGS — a post, a rail, a pole from far — are RODS: a line with a
// radius, drawn as a strip that faces the eye and is shaded as if it were
// round. A rod wide enough to be a shape is drawn with the ground, against its
// depth, as a building is. A thinner one is not left to whichever pixels its
// strip happens to touch, which would crawl along it as the view moves: it is
// drawn afterwards, over the picture, as much of each pixel as it covers,
// asking the ground's own distance what hides it. So a fence far away thins
// out, and does not sparkle.
//
// THE WIRE between the posts is never a shape. It is drawn the same second way:
// the share of a pixel its mesh covers, worked out from how much of the mesh
// the pixel spans — the wires themselves from beside it, and from further off
// the even wash they come to. Seen along itself a fence is denser, as one is.
//
// A POLE seen from near is a mesh of its own, drawn with the ground. The wires
// from pole to pole are rods, in pieces short enough to hang.
//
// All of it is let in as the view tilts, as the trees and the buildings are.
//
// `common.wgsl` and `light.wgsl` are prepended.

@group(0) @binding(1) var D: texture_2d<f32>;   // feet along the view to what each pixel shows; under 0 = something that is not ground; 0 = nothing

const NEAR_PX: f32 = 3.0;      // a rod at least this wide, in pixels, is a shape
const FENCE_FT: f32 = 4.5;
const MESH_FT: f32 = 0.2357;   // sbmm-core's: from wire to wire along the top
const WIRE: f32 = 0.085;       // how much of that a wire takes up
const POLE_FT: f32 = 0.84;     // how wide a pole is
const COMMON_FT: f32 = 34.0;   // and how high its mesh is: sbmm-core's POLE_FT
const WASHED: vec2<f32> = vec2<f32>(1.2, 5.0);   // feet across a pixel over which the wash goes

// feet across one pixel at a point (relative to the pack origin)
fn px_ft(at: vec3<f32>) -> f32 {
    return max(dot(at - G.eye.xyz, G.cam_f.xyz), G.fog.y) * 2.0 * length(G.cam_u.xyz) / G.fog.w;
}

const GONE: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

struct ROut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) side: vec3<f32>,     // across the strip
    @location(2) toward: vec3<f32>,   // out of it, to the eye
    @location(3) q: vec4<f32>,        // feet from its middle; its radius; feet above its ground; feet across a pixel
    @location(4) k: vec2<f32>,        // feet along the view; what it is of
}

// one corner of a rod's strip: `c.x` along it, `c.y` across. `slack` = pixels added to its half width
fn rod(c: vec2<f32>, a: vec4<f32>, b: vec4<f32>, m: vec3<f32>, slack: f32) -> ROut {
    let s = vec3<f32>(1.0, 1.0, G.hq.w);
    let at = mix(a.xyz, b.xyz, c.x) * s;
    let axis = normalize((b.xyz - a.xyz) * s);
    let r = mix(a.w, b.w, c.x);
    let ft = px_ft(at);
    let side = normalize(cross(axis, at - G.eye.xyz) + vec3<f32>(1e-6, 0.0, 0.0));
    let d = c.y * (r + slack * ft);
    let world = at + side * d;
    var o: ROut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.side = side;
    var out = cross(side, axis);
    if (dot(out, G.eye.xyz - at) < 0.0) { out = -out; }
    o.toward = out;
    o.q = vec4<f32>(d, r, mix(m.x, m.y, c.x), ft);
    o.k = vec2<f32>(dot(world - G.eye.xyz, G.cam_f.xyz), m.z);
    if (in_cut(a.xy) || in_cut(b.xy)) { o.pos = GONE; }
    return o;
}

// is a rod wide enough to be a shape here? The whole of it is or is not; a pole's two go by the pole
fn wide(a: vec4<f32>, b: vec4<f32>, m: vec3<f32>) -> bool {
    let mid = (a.xyz + b.xyz) * 0.5;
    if (m.z > 0.5 && m.z < 2.5) { return POLE_FT > NEAR_PX * px_ft(vec3<f32>(mid.xy, (mid.z - (m.x + m.y) * 0.5) * G.hq.w)); }
    return a.w + b.w > NEAR_PX * px_ft(vec3<f32>(mid.xy, mid.z * G.hq.w));
}

@vertex
fn vs_near(@location(0) c: vec2<f32>, @location(1) a: vec4<f32>, @location(2) b: vec4<f32>, @location(3) m: vec3<f32>) -> ROut {
    var o = rod(c, a, b, m, 0.0);
    // (a pole that near has a shape of its own)
    if ((m.z > 0.5 && m.z < 2.5) || !wide(a, b, m)) { o.pos = GONE; }
    return o;
}

@vertex
fn vs_far(@location(0) c: vec2<f32>, @location(1) a: vec4<f32>, @location(2) b: vec4<f32>, @location(3) m: vec3<f32>) -> ROut {
    var o = rod(c, a, b, m, 0.75);
    if (wide(a, b, m)) { o.pos = GONE; }
    return o;
}

// what light falls on a thing that stands: `n` the way it faces, `up` feet above the ground, `gloss` how much it shines
struct Fall { body: vec3<f32>, shine: vec3<f32> }
fn lit(world: vec3<f32>, n: vec3<f32>, up: f32, frag: vec2<f32>, gloss: f32) -> Fall {
    let amb = G.sun.w;
    let stands = light_at(world.xy);
    // (read a foot or so out towards the sun, or a thin thing would stand in its own shadow)
    let sun = past_hills(stands, up) * past_things(world + G.sun.xyz * 1.4, frag);
    let h = normalize(G.sun.xyz + normalize(G.eye.xyz - world));
    let dim = amb * mix(1.0, stands.y, G.full.w);
    let body = dim + (1.0 - amb) * sun * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    return Fall(min(body, 1.25) * hue(1.0 - dim / max(body, 0.001)), gloss * sun * pow(max(dot(n, h), 0.0), 24.0) * hue(1.0));
}

fn hazed(col: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let far = max(distance(G.eye.xyz, world) - G.cam_f.w, 0.0);
    return mix(col, haze_to(world), veil(world, far));
}

fn made_of(k: f32) -> vec3<f32> {
    if (k > 2.5) { return vec3<f32>(0.115, 0.115, 0.118); }   // a wire, weathered
    if (k > 1.5) { return vec3<f32>(0.150, 0.118, 0.088); }   // a crossarm
    if (k > 0.5) { return vec3<f32>(0.155, 0.122, 0.092); }   // a trunk
    return vec3<f32>(0.36, 0.375, 0.39);                      // galvanised steel
}

fn rounded(i: ROut) -> vec3<f32> {
    let q = clamp(i.q.x / i.q.y, -1.0, 1.0);
    let n = normalize(i.side * q + i.toward * sqrt(1.0 - q * q));
    let l = lit(i.world, n, max(i.q.z, 0.0), i.pos.xy, 0.35 * step(i.k.y, 0.5));
    return hazed(made_of(i.k.y) * l.body + l.shine, i.world);
}

struct RFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a fence is not ground, and says so
    @location(1) depth: vec4<f32>,
}

fn solid(col: vec3<f32>, world: vec3<f32>) -> RFrag {
    var o: RFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(-dot(world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_near(i: ROut) -> RFrag {
    if (screen(i.pos.xy) >= G.solid.x) { discard; }
    return solid(rounded(i), i.world);
}

// is what is `vz` feet along the view hidden at this pixel by what is drawn there?
fn hidden(frag: vec2<f32>, vz: f32) -> bool {
    let d = abs(found(textureLoad(D, there(frag), 0).r));
    return d > 0.0 && vz > d * 1.0004 + 0.06;
}

// how much of a pixel `w` feet across, `x` feet from the middle of a band, the band from `lo` to `hi` covers
fn covers(x: f32, w: f32, lo: f32, hi: f32) -> f32 {
    return clamp((min(x + w * 0.5, hi) - max(x - w * 0.5, lo)) / w, 0.0, 1.0);
}

@fragment
fn fs_far(i: ROut) -> @location(0) vec4<f32> {
    var a = covers(i.q.x, i.q.w, -i.q.y, i.q.y) * G.solid.x;
    // (a fence's posts go as its wire does: what is past that is not sent here, standing.rs)
    if (i.k.y < 0.5) { a *= 1.0 - smoothstep(3.0, WASHED.y, i.q.w); }
    if (a < 0.004 || hidden(i.pos.xy, i.k.x)) { discard; }
    return vec4<f32>(encode(rounded(i)) * a, a);   // premultiplied
}

// ------------------------------------------------------------------ the wire

struct WOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) at: vec2<f32>,       // feet along the fence (from a multiple of its mesh), and up it
    @location(2) n: vec2<f32>,        // square to it, on the plan
}

@vertex
fn vs_wire(@location(0) c: vec2<f32>, @location(1) a: vec4<f32>, @location(2) b: vec4<f32>) -> WOut {
    let up = (c.y * 0.5 + 0.5) * FENCE_FT;
    let world = vec3<f32>(mix(a.xy, b.xy, c.x), (mix(a.z, b.z, c.x) + up) * G.hq.w);
    var o: WOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.at = vec2<f32>(a.w + c.x * b.w, up);
    let d = b.xy - a.xy;
    o.n = vec2<f32>(d.y, -d.x) / max(length(d), 1e-3);
    if (in_cut(a.xy) || in_cut(b.xy)) { o.pos = GONE; }
    return o;
}

// the share of a stretch `w` long about `u` that a mark takes up, of marks one apart and `d` wide
fn marks(u: f32, w: f32, d: f32) -> f32 {
    let hi = u + w * 0.5;
    let lo = u - w * 0.5;
    return clamp((floor(hi) * d + min(fract(hi), d) - floor(lo) * d - min(fract(lo), d)) / w, 0.0, 1.0);
}

@fragment
fn fs_wire(i: WOut) -> @location(0) vec4<f32> {
    // the two ways the wires run, each one apart
    let u = vec2<f32>(i.at.x + i.at.y, i.at.x - i.at.y) / MESH_FT;
    let w = max(fwidth(u), vec2<f32>(1e-3));
    let high = max(fwidth(i.at.y), 1e-3);
    let v = G.eye.xyz - i.world;
    let ft = px_ft(i.world);
    var c = 1.0 - (1.0 - marks(u.x, w.x, WIRE)) * (1.0 - marks(u.y, w.y, WIRE));
    // along itself more wire is in the way of the same look
    let facing = abs(dot(normalize(v), vec3<f32>(i.n, 0.0)));
    c = 1.0 - pow(1.0 - c, 1.0 / clamp(facing, 0.22, 1.0));
    let a = c * covers(i.at.y, high, 0.12, FENCE_FT) * (1.0 - smoothstep(WASHED.x, WASHED.y, ft)) * G.solid.x;
    if (a < 0.004 || hidden(i.pos.xy, dot(-v, G.cam_f.xyz))) { discard; }
    // a wire is round and shows the sun something from either side
    let up = normalize(vec3<f32>(i.n * sign(dot(v.xy, i.n)), 0.8));
    let l = lit(i.world, up, i.at.y, i.pos.xy, 0.12);
    return vec4<f32>(encode(hazed(vec3<f32>(0.40, 0.415, 0.43) * l.body + l.shine, i.world)) * a, a);
}

// ------------------------------------------------------------------ the foot of a wall

// A building keeps some of the sky off the ground beside it. The photograph was taken from over the roofs, whose eaves
// hide the foot of the walls: what it has there is a blur of roof and yard. So a box is drawn along each wall, its far
// side only, and the ground seen in it — where that is, the ground's own distance says — is darker the nearer the wall.
const REACH: f32 = 4.0;

struct Foot {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) ends: vec4<f32>,
    @location(2) @interpolate(flat) n: vec2<f32>,
}

@vertex
fn vs_foot(@builtin(vertex_index) i: u32, @location(1) ends: vec4<f32>, @location(2) m: vec4<f32>) -> Foot {
    // the corners of a box, two triangles a side, each counter-clockwise from outside: a bit an axis
    var box = array<u32, 36>(0u, 2u, 3u, 0u, 3u, 1u, 4u, 5u, 7u, 4u, 7u, 6u, 0u, 1u, 5u, 0u, 5u, 4u, 2u, 6u, 7u, 2u, 7u, 3u, 0u, 4u, 6u, 0u, 6u, 2u, 1u, 3u, 7u, 1u, 7u, 5u);
    let k = box[i];
    let c = vec3<f32>(f32(k & 1u), f32((k >> 1u) & 1u), f32((k >> 2u) & 1u));
    let l = max(distance(ends.xy, ends.zw), 0.1);
    let u = (ends.zw - ends.xy) / l;
    // (right-handed: along the wall, into the building, up)
    let xy = ends.xy + u * mix(-REACH, l + REACH, c.x) - m.zw * mix(-REACH, 0.3, c.y);
    let world = vec3<f32>(xy, mix(m.x - 1.0, m.y + 2.0, c.z) * G.hq.w);
    var o: Foot;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.ends = ends;
    o.n = m.zw;
    if (in_cut(ends.xy) || in_cut(ends.zw) || px_ft(vec3<f32>(xy, m.y * G.hq.w)) > 1.5) { o.pos = GONE; }
    return o;
}

@fragment
fn fs_foot(i: Foot) -> @location(0) vec4<f32> {
    let d = found(textureLoad(D, there(i.pos.xy), 0).r);
    let v = i.world - G.eye.xyz;
    let far = dot(v, G.cam_f.xyz);
    if (d <= 0.0 || far <= 0.0 || d > far) { discard; }
    let at = G.eye.xy + v.xy * (d / far);
    let l = max(distance(i.ends.xy, i.ends.zw), 0.1);
    let u = (i.ends.zw - i.ends.xy) / l;
    let q = at - i.ends.xy;
    let out = dot(q, i.n);
    if (out < -0.2) { discard; }
    let along = dot(q, u);
    let away = length(vec2<f32>(max(max(-along, along - l), 0.0), max(out, 0.0)));
    let a = (0.30 * exp(-away / 0.55) + 0.26 * exp(-away / 1.7)) * (1.0 - smoothstep(REACH * 0.6, REACH, away)) * (1.0 - smoothstep(0.6, 1.5, px_ft(vec3<f32>(at, i.world.z)))) * G.solid.x;
    return vec4<f32>(0.0, 0.0, 0.0, a);
}

// ------------------------------------------------------------------ a pole from near

struct POut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) p: vec3<f32>,        // where on the pole, about its foot
    @location(3) what: f32,
}

@vertex
fn vs_pole(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) what: f32, @location(3) at: vec4<f32>, @location(4) tall: f32) -> POut {
    let c = cos(at.w);
    let s = sin(at.w);
    let rot = mat2x2<f32>(c, s, -s, c);
    // (the mesh is as high as a pole commonly is: what is at its top goes to the top of this one)
    let up = p.z + select(0.0, tall - COMMON_FT, p.z > COMMON_FT * 0.5);
    let world = vec3<f32>(at.xy + rot * p.xy, (at.z + up) * G.hq.w);
    var o: POut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.n = normalize(vec3<f32>(rot * n.xy, n.z / G.hq.w));
    o.p = p;
    o.what = what;
    if (in_cut(at.xy) || POLE_FT <= NEAR_PX * px_ft(vec3<f32>(at.xy, at.z * G.hq.w))) { o.pos = GONE; }
    return o;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1137));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * (r.x + 0.71));
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

@fragment
fn fs_pole(i: POut) -> RFrag {
    if (screen(i.pos.xy) >= G.solid.x) { discard; }
    let n = normalize(i.n);
    var col = made_of(1.0);
    var gloss = 0.0;
    // the grain, running with the wood: gone before a pixel spans it
    let fine = 1.0 - smoothstep(0.02, 0.09, px_ft(i.world));
    if (i.what < 0.5) {
        let g = noise(vec2<f32>(atan2(i.p.y, i.p.x) * 9.0 + 40.0, i.p.z * 0.35)) * 0.65 + noise(vec2<f32>(atan2(i.p.y, i.p.x) * 23.0 + 90.0, i.p.z * 0.8)) * 0.35;
        // weathered grey up its length, darker where it goes into the ground
        col = mix(col, vec3<f32>(0.185, 0.165, 0.142), clamp(i.p.z / 26.0, 0.0, 1.0)) * mix(1.0, 0.62 + 0.76 * g, fine) * mix(0.68, 1.0, smoothstep(0.0, 5.0, i.p.z));
    } else if (i.what < 1.5) {
        let g = noise(vec2<f32>(i.p.x * 0.7 + 20.0, (i.p.z + i.p.y) * 22.0));
        col = made_of(2.0) * mix(1.0, 0.7 + 0.6 * g, fine);
    } else if (i.what < 2.5) {
        col = vec3<f32>(0.33, 0.35, 0.36);
        gloss = 0.5;
    } else {
        col = vec3<f32>(0.17, 0.175, 0.18);
        gloss = 0.15;
    }
    let l = lit(i.world, n, max(i.p.z, 0.0), i.pos.xy, gloss);
    return solid(hazed(col * l.body + l.shine, i.world), i.world);
}

// ------------------------------------------------------------------ as the sun sees them

// A rod's own shadow: no thinner than its map can hold, and none at all where that would make a rail's shadow a wall's.
// Wire has none, a fence's or a pole's: what it takes from the light is less than the eye finds on grass.
@vertex
fn vs_sun(@location(0) c: vec2<f32>, @location(1) a: vec4<f32>, @location(2) b: vec4<f32>, @location(3) m: vec3<f32>) -> @builtin(position) vec4<f32> {
    let texel = 2.0 * G.shades.z / max(length(vec3<f32>(G.sun_proj[0].x, G.sun_proj[1].x, G.sun_proj[2].x)), 1e-9);
    let r = mix(a.w, b.w, c.x);
    if (m.z > 2.5 || texel > 5.0 * max(max(a.w, b.w), 0.095) || in_cut(a.xy) || in_cut(b.xy)) { return GONE; }
    let s = vec3<f32>(1.0, 1.0, G.hq.w);
    let at = mix(a.xyz, b.xyz, c.x) * s;
    let side = normalize(cross((b.xyz - a.xyz) * s, G.sun.xyz) + vec3<f32>(1e-6, 0.0, 0.0));
    return G.sun_proj * vec4<f32>(at + side * c.y * max(r, texel * 0.55), 1.0);
}
