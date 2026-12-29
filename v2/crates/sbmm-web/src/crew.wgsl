// Two engineers on the bench over the Herman Impoundment, brick toys both, and what they have about them
// (sbmm-core/src/crew.rs says where every part of them is). They are for the fun of it: nothing of them is surveyed.
//
// The mesh is in the toy's own millimetres, each corner on one of its parts; a part is a matrix, made afresh for the
// moment. What is painted on a part — a vest's bands, a face — is worked out here from where on it a pixel is.
//
// `common.wgsl` and `light.wgsl` are prepended.

const PARTS: u32 = 22u;
struct Crew {
    // a part: three rows, its own millimetres to feet from the pack's origin
    part: array<vec4<f32>, 66>,
    eyes: vec4<f32>,    // xy = how far each one's eyes are open
    at: vec4<f32>,      // x = how lit the lamps on the hats are; y = how much of them is there at all
    foot: array<vec4<f32>, 2>,  // where each stands, and the reach of the shadow at the feet
}
@group(2) @binding(0) var<uniform> C: Crew;
@group(0) @binding(1) var D: texture_2d<f32>;   // feet along the view to what each pixel shows; under 0 = something that is not ground; 0 = nothing

struct COut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) rgb: vec3<f32>,
    @location(3) own: vec3<f32>,     // where on its part, millimetres
    @location(4) facing: vec3<f32>,  // the way it faces, on its part
    @location(5) @interpolate(flat) what: f32,
}

@vertex
fn vs_crew(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) rgb: vec3<f32>, @location(3) what: f32, @location(4) part: u32) -> COut {
    let a = C.part[part * 3u];
    let b = C.part[part * 3u + 1u];
    let c = C.part[part * 3u + 2u];
    let h = vec4<f32>(p, 1.0);
    let world = vec3<f32>(dot(a, h), dot(b, h), dot(c, h));
    var o: COut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.n = vec3<f32>(dot(a.xyz, n), dot(b.xyz, n), dot(c.xyz, n));
    o.rgb = rgb;
    o.own = p;
    o.facing = n;
    o.what = what;
    return o;
}

// 1 within `half` of nothing, its edge a pixel wide: `d` is how far off this is, `w` how far across a pixel is
fn within(d: f32, half: f32, w: f32) -> f32 { return 1.0 - smoothstep(half - 0.6 * w, half + 0.6 * w, d); }

// a vest: silver bands down the front and round the middle, a shirt at the neck, a zip, a badge
fn vest(rgb: vec3<f32>, p: vec3<f32>, n: vec3<f32>, w: f32) -> vec4<f32> {
    let silver = vec3<f32>(0.62, 0.66, 0.68);
    let edge = vec3<f32>(0.85, 0.80, 0.05);
    var c = rgb;
    var shine = 0.0;
    let front = step(0.5, abs(n.y));
    let round = within(abs(p.z - 4.3), 1.0, w);
    let wide = within(abs(p.z - 4.3), 1.5, w);
    let down = within(abs(abs(p.x) - 3.9 + p.z * 0.07), 0.85, w) * front;
    let downs = within(abs(abs(p.x) - 3.9 + p.z * 0.07), 1.25, w) * front;
    c = mix(c, mix(rgb * 0.62, edge, 0.35), max(wide, downs));
    c = mix(c, silver, max(round, down));
    shine = max(round, down);
    if (n.y > 0.5) {
        // the shirt in the neck of it, and the zip
        c = mix(c, vec3<f32>(0.045, 0.085, 0.19) * 1.1, within(abs(p.x), max((p.z - 8.6) * 0.62, 0.0), w) * step(8.6, p.z));
        c = mix(c, vec3<f32>(0.06), within(abs(p.x), 0.16, w) * step(p.z, 8.7) * 0.85);
        // a badge, with a face on it too small to see
        let b = abs(p.xz - vec2<f32>(-4.0, 7.4));
        let card = within(max(b.x * 1.2, b.y), 1.25, w);
        c = mix(c, vec3<f32>(0.88), card);
        c = mix(c, vec3<f32>(0.10, 0.25, 0.55), card * within(abs(p.z - 8.2), 0.35, w));
    }
    return vec4<f32>(c, shine);
}

fn blob(p: vec2<f32>, r: vec2<f32>, w: f32) -> f32 { return within((length(p / r) - 1.0) * min(r.x, r.y), 0.0, w); }

// a face: `who` 0 or 1. The front of a head is unrolled: across it in millimetres, and up it from the chin
fn face(rgb: vec3<f32>, p: vec3<f32>, who: u32, w: f32) -> vec3<f32> {
    if (p.y < 0.2 || abs(length(p.xy) - 5.1) > 0.5) { return rgb; }
    let q = vec2<f32>(atan2(p.x, p.y) * 5.15, p.z);
    var c = rgb;
    let ink = vec3<f32>(0.012, 0.010, 0.010);
    let brow = select(vec3<f32>(0.022, 0.012, 0.008), vec3<f32>(0.34, 0.35, 0.36), who == 1u);
    let open = select(C.eyes.x, C.eyes.y, who == 1u);
    let m = vec2<f32>(abs(q.x), q.y);
    // eyes, a light in each; shut, a line
    c = mix(c, ink, blob(m - vec2<f32>(1.75, 5.35), vec2<f32>(0.62, max(0.80 * open, 0.12)), w));
    c = mix(c, vec3<f32>(1.0), blob(vec2<f32>(m.x - 1.75 - sign(q.x) * 0.2, q.y - 5.65), vec2<f32>(0.21, 0.21), w) * step(0.6, open));
    // brows: one of them is a sceptic
    let up = select(0.0, 0.35, (who == 1u) == (q.x > 0.0));
    let arch = 6.75 + up - 0.16 * (m.x - 1.75) * (m.x - 1.75);
    c = mix(c, brow, within(abs(q.y - arch), select(0.24, 0.32, who == 1u), w) * within(abs(m.x - 1.75), 1.05, w));
    // a smile
    let curve = 2.55 + 0.13 * q.x * q.x;
    c = mix(c, ink, within(abs(q.y - curve), 0.20, w) * within(m.x, 2.05, w));
    if (who == 1u) {
        // the years: a line at the corner of each eye and beside the smile
        let lines = within(abs(q.y - 5.2 - (m.x - 3.1) * 0.35), 0.09, w) * within(abs(m.x - 3.2), 0.5, w)
            + within(abs(m.x - 2.75 - 0.10 * (q.y - 3.4)), 0.10, w) * within(abs(q.y - 3.35), 0.55, w);
        c = mix(c, rgb * 0.45, min(lines, 1.0));
    }
    return c;
}

struct CFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: they are no ground, and the wells behind them are not seen through them
    @location(1) depth: vec4<f32>,
}

// `gloss`: how much it shines, as moulded plastic does
fn shown(rgb: vec3<f32>, world: vec3<f32>, n: vec3<f32>, frag: vec2<f32>, gloss: f32, glow: vec3<f32>) -> CFrag {
    let eye = normalize(G.eye.xyz - world);
    let amb = G.sun.w;
    let stands = light_at(world.xy);
    let sun = past_hills(stands, 5.0) * past_things(world + G.sun.xyz * 1.4, frag);
    // the sky over them, and what the pale ground throws back up
    let sky = 0.72 + 0.28 * n.z;
    let bounce = vec3<f32>(0.10, 0.085, 0.06) * max(-n.z, 0.0);
    let dim = amb * mix(1.0, stands.y, G.full.w) * sky * 1.34;
    let lit = dim + (1.0 - amb) * sun * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    let h = normalize(G.sun.xyz + eye);
    // (an edge rounder than a pixel is wide would glint in dots)
    let turns = dot(dpdx(n), dpdx(n)) + dot(dpdy(n), dpdy(n));
    let shines = gloss / (1.0 + 12.0 * turns);
    let fresnel = pow(1.0 - max(dot(n, eye), 0.0), 4.0);
    var col = (rgb * (min(lit, 1.3) + bounce)) * hue(1.0 - dim / max(lit, 0.001));
    col += shines * (sun * pow(max(dot(n, h), 0.0), 70.0) * 0.55 * hue(1.0) + fresnel * 0.16 * haze() * dim);
    col += glow;
    let far = max(distance(G.eye.xyz, world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(world), veil(world, far));
    var o: CFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(off(dot(world - G.eye.xyz, G.cam_f.xyz)), 0.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_crew(i: COut) -> CFrag {
    let w = max(max(length(dpdx(i.own)), length(dpdy(i.own))), 1e-4);
    if (screen(i.pos.xy) >= C.at.y || in_cut(i.world.xy)) { discard; }
    var rgb = i.rgb;
    var gloss = 1.0;
    var glow = vec3<f32>(0.0);
    if (i.what > 4.5) {
        // paper: the turns of the roll at its ends, the drawing's lines showing through along it
        gloss = 0.1;
        rgb = mix(rgb, vec3<f32>(0.25, 0.32, 0.45), 0.35 * within(abs(fract(i.own.z * 0.21) - 0.5), 0.05, w * 0.21) * within(abs(i.own.x), 0.8, w));
    } else if (i.what > 3.5) {
        glow = vec3<f32>(1.0, 0.86, 0.55) * C.at.x * 1.4;
    } else if (i.what > 1.5) {
        rgb = face(rgb, i.own, u32(i.what - 1.5), w);
    } else if (i.what > 0.5) {
        let v = vest(rgb, i.own, i.facing, w);
        rgb = v.rgb;
        // (a band sends a light back the way it came)
        glow = vec3<f32>(0.8, 0.86, 0.9) * v.w * C.at.x * 0.18;
        gloss = 0.35 + 0.6 * v.w;
    }
    return shown(rgb, i.world, normalize(i.n), i.pos.xy, gloss, glow);
}

// ------------------------------------------------------------------ the drawing

struct PaperOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn vs_paper(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) uv: vec2<f32>) -> PaperOut {
    var o: PaperOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.world = p;
    o.n = n;
    o.uv = uv;
    return o;
}

// how deep a place on the drawing is, its contours are of: a pit with a bench round it, and a hill in the corner
fn relief(p: vec2<f32>) -> f32 {
    let a = p - vec2<f32>(1.25, 1.02);
    let r = length(a * vec2<f32>(0.85, 1.25)) + 0.07 * sin(atan2(a.y, a.x) * 3.0 + 0.6) + 0.03 * sin(atan2(a.y, a.x) * 7.0);
    let b = length(p - vec2<f32>(0.15, 1.85));
    return smoothstep(0.12, 0.95, r) * 7.0 + 3.6 * exp(-b * b * 3.0);
}

// a drawing, printed: a border, a block for the title, contours, a section line, a north arrow. Of nowhere in particular
fn printed(uv: vec2<f32>, w: f32) -> vec3<f32> {
    let p = uv * vec2<f32>(3.0, 2.0);
    let paper = vec3<f32>(0.88, 0.88, 0.85);
    let ink = vec3<f32>(0.03, 0.04, 0.06);
    var c = paper;
    let q = min(p, vec2<f32>(3.0, 2.0) - p);
    let e = min(q.x, q.y);
    // (a line thinner than a pixel is paler, not gone)
    let fine = clamp(0.012 / w, 0.0, 1.0);
    let line = max(0.008, w * 0.5);
    let plan = step(0.10, e) * step(p.x, 2.42);
    let z = relief(p);
    let dz = max(fwidth(z), 1e-4);
    let near = abs(fract(z + 0.5) - 0.5) / dz;
    let fifth = abs(fract(z / 5.0 + 0.5) - 0.5) * 5.0 / dz;
    c = mix(c, vec3<f32>(0.30, 0.20, 0.10), plan * (1.0 - smoothstep(0.4, 1.4, near)) * 0.75 * fine);
    c = mix(c, vec3<f32>(0.20, 0.12, 0.05), plan * (1.0 - smoothstep(0.9, 2.0, fifth)) * 0.8 * fine);
    // water in the bottom of it
    c = mix(c, vec3<f32>(0.35, 0.62, 0.80), plan * (1.0 - smoothstep(0.95 - dz, 0.95 + dz, z)) * 0.75);
    // a line cut through it, in red, and its ends
    let cut = abs((p.y - 0.62) - (p.x - 0.35) * 0.33);
    let along = step(0.35, p.x) * step(p.x, 2.2);
    c = mix(c, vec3<f32>(0.72, 0.05, 0.04), within(cut, line * 1.3, w) * along * step(0.25, fract(p.x * 4.0)));
    c = mix(c, vec3<f32>(0.72, 0.05, 0.04), max(within(abs(length(p - vec2<f32>(0.35, 0.62)) - 0.06), line, w), within(abs(length(p - vec2<f32>(2.2, 1.2305)) - 0.06), line, w)));
    // the border, the title's block and what is written in it, the north arrow
    c = mix(c, ink, within(abs(e - 0.10), line * 1.6, w));
    c = mix(c, ink, within(abs(p.x - 2.42), line, w) * step(0.10, e));
    if (p.x > 2.42 && e > 0.10) {
        let t = (p.y - 0.10) / 0.12;
        c = mix(c, ink, within(abs(fract(t / 3.0) - 0.5) * 0.36, line * 0.7, w) * 0.8 * step(p.y, 1.25));
        let word = step(2.47, p.x) * step(p.x, 2.47 + 0.36 * (0.5 + 0.5 * fract(sin(floor(t) * 12.9898) * 43758.5)));
        c = mix(c, ink, word * within(abs(fract(t) - 0.5) * 0.12, 0.018, w) * 0.6 * step(p.y, 1.25));
        c = mix(c, vec3<f32>(0.05, 0.20, 0.48), within(max(abs(p.x - 2.66), abs(p.y - 0.24)) , 0.07, w));
        let a = p - vec2<f32>(2.66, 1.58);
        c = mix(c, ink, within(abs(length(a) - 0.15), line, w));
        c = mix(c, ink, within(abs(a.x), max((0.13 - a.y) * 0.22, 0.0), w) * step(-0.13, a.y) * step(a.y, 0.13));
    }
    return c;
}

@fragment
fn fs_paper(i: PaperOut, @builtin(front_facing) front: bool) -> CFrag {
    let ft = i.uv * vec2<f32>(3.0, 2.0);
    let w = max(max(length(dpdx(ft)), length(dpdy(ft))), 1e-5);
    let face = printed(i.uv, w);
    if (screen(i.pos.xy) >= C.at.y || in_cut(i.world.xy)) { discard; }
    let eye = G.eye.xyz - i.world;
    var n = normalize(i.n);
    // the print is on the side its corners were given for; from the other it shows through, faintly
    let over = dot(n, eye) > 0.0;
    if (!over) { n = -n; }
    let back = mix(vec3<f32>(0.84, 0.84, 0.81), face, 0.12);
    var o = shown(select(back, face, over), i.world, n, i.pos.xy, 0.0, vec3<f32>(0.0));
    return o;
}

// ------------------------------------------------------------------ the shade at their feet

// Two soft patches on the ground: under each, close; and away from the sun, as long as the sun is low.
struct ShadeOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) q: vec2<f32>,                       // feet from the foot of it: along the shadow, and across
    @location(1) @interpolate(flat) long: vec2<f32>, // how long the shadow is, and how wide a body
    @location(2) world: vec3<f32>,
}

@vertex
fn vs_shade(@location(0) p: vec3<f32>, @location(1) q: vec2<f32>, @location(2) long: vec2<f32>) -> ShadeOut {
    var o: ShadeOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.q = q;
    o.long = long;
    o.world = p;
    return o;
}

@fragment
fn fs_shade(i: ShadeOut) -> @location(0) vec4<f32> {
    // (on the ground where it is seen, and on nothing that stands in front of it)
    let there_is = found(textureLoad(D, there(i.pos.xy), 0).r);
    let far = dot(i.world - G.eye.xyz, G.cam_f.xyz);
    if (there_is <= 0.0 || far > there_is + 0.8 + far * 0.004 || in_cut(i.world.xy)) { discard; }
    let wide = i.long.y;
    // near: a round of dark under the boots
    let close = 0.42 * exp(-dot(i.q, i.q) / (wide * wide * 0.55));
    // far: a long soft-sided shape, sharper at the foot than at the head
    let along = clamp(i.q.x, 0.0, i.long.x);
    let soft = mix(0.10, 0.34, along / max(i.long.x, 0.1)) * wide;
    let d = length(vec2<f32>(i.q.x - along, i.q.y)) - wide * mix(0.52, 0.42, along / max(i.long.x, 0.1));
    let stands = light_at(i.world.xy);
    let thrown = (1.0 - smoothstep(-soft, soft, d)) * (1.0 - G.sun.w) * 0.72 * past_hills(stands, 0.0);
    return vec4<f32>(0.0, 0.0, 0.0, clamp(1.0 - (1.0 - close) * (1.0 - thrown), 0.0, 0.85) * C.at.y);
}
