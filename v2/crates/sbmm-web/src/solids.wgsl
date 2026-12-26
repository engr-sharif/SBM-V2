// Buildings, standing on the ground: a mesh made when the pack was built
// (sbmm-core/src/solids.rs), every corner a place, the way its face looks and a
// colour. Drawn with the ground, against its depth, as the trees are, and like
// them let in as the view tilts: straight down, the photograph shows every roof.
//
// WHAT A FACE IS OF is drawn here, from where on it a pixel is: boards laid
// level on a wall, shingles or the ribs of a metal roof on a slope. They are
// common ones and quiet, and say nothing of this building. Each is worked out
// as the share of a pixel its mark covers, so it is a line from near, an even
// tone from further, and never a pattern that crawls.
//
// `common.wgsl` is prepended.

struct SOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
    @location(3) what: vec2<f32>,   // what the face is of; how much of the sky is hidden from this place on it
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) rgb: vec4<f32>) -> SOut {
    let world = vec3<f32>(p.xy, p.z * G.hq.w);
    var o: SOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    // a direction on a shape made taller: divided by the stretch
    o.n = normalize(vec3<f32>(n.xy, n.z / G.hq.w));
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    o.what = vec2<f32>(n.w * 127.0, rgb.w);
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
// the share of a stretch `w` long about `u` that a mark takes up, of marks one apart and `d` wide — less what it takes
// up on the whole, so that a face from far is the colour it was given
fn marks(u: f32, w: f32, d: f32) -> f32 {
    let hi = u + w * 0.5;
    let lo = u - w * 0.5;
    return clamp((floor(hi) * d + min(fract(hi), d) - floor(lo) * d - min(fract(lo), d)) / w, 0.0, 1.0) - d;
}

// how light a place on a face is against its own colour. `p` is where it is, heights as they are; `n` the way it faces
fn grain(what: f32, p: vec3<f32>, n: vec3<f32>) -> f32 {
    // along the level of the face, and up it
    let lie = max(length(n.xy), 0.05);
    let along = (p.x * -n.y + p.y * n.x) / lie;
    let up = p.z / lie;
    let w = max(fwidth(vec2<f32>(along, up)), vec2<f32>(1e-3));
    // stains and weather, feet across
    let worn = (noise(p.xy * 0.21 + vec2<f32>(p.z * 0.3, 7.0)) - 0.5) * (1.0 - smoothstep(1.0, 4.0, max(w.x, w.y)));
    if (what < 0.5) { return 1.0 + worn * 0.08; }
    if (what < 1.5) {
        // boards seven inches deep: the dark line under each, and each a touch lighter towards its foot
        let u = up / 0.58;
        let lap = marks(u, w.y / 0.58, 0.12);
        let lean = (0.5 - fract(u)) * (1.0 - smoothstep(0.25, 0.7, w.y / 0.58));
        return 1.0 - 0.20 * lap + 0.05 * lean + worn * 0.05;
    }
    if (what < 2.5) {
        // courses of shingles, every other one half a shingle along, no two quite the same
        let u = up / 0.55;
        let course = floor(u);
        let v = along / 1.05 + fract(course * 0.5) + hash(vec2<f32>(course, 3.0)) * 0.2;
        let near = 1.0 - smoothstep(0.3, 0.9, max(w.y / 0.55, w.x / 1.05));
        let own = (hash(vec2<f32>(floor(v), course)) - 0.5) * near;
        return 1.0 - 0.24 * marks(u, w.y / 0.55, 0.16) + 0.16 * own - 0.10 * marks(v, w.x / 1.05, 0.06) * near + worn * 0.10;
    }
    // ribs a foot and a half apart, down the slope: the lit side of each and the shaded
    let v = along / 1.5;
    return 1.0 + 0.16 * marks(v, w.x / 1.5, 0.09) - 0.20 * marks(v - 0.09, w.x / 1.5, 0.09) + worn * 0.08;
}

struct SFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a building is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: SOut) -> SFrag {
    let dots = screen(i.pos.xy);
    if (dots >= G.solid.x || in_cut(i.world.xy)) { discard; }   // (a roof over the cut goes with the ground)
    let n = normalize(i.n);
    let amb = G.sun.w;
    let stands = light_at(i.world.xy);
    // (a wall is read a foot or two out from itself, or it would stand in its own shadow)
    let sun = past_hills(stands, 6.0) * past_things(i.world + n * 1.5, i.pos.xy);
    let lit = amb * mix(1.0, stands.y, G.full.w) * (1.0 - i.what.y) + (1.0 - amb) * mix(1.0, 1.0 - i.what.y, 0.35) * sun * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    var col = i.col * grain(floor(i.what.x + 0.5), vec3<f32>(i.world.xy, i.world.z / G.hq.w), n) * min(lit, 1.25) * hue(1.0 - amb * mix(1.0, stands.y, G.full.w) * (1.0 - i.what.y) / max(lit, 0.001));
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    var o: SFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    // (how far it is, below zero: no layer is laid on it, and a hole's column behind it is seen through it)
    o.depth = vec4<f32>(-dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}

// the same building as the sun sees it: only its depth is kept
@vertex
fn vs_sun(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) rgb: vec4<f32>) -> @builtin(position) vec4<f32> {
    if (in_cut(p.xy)) { return vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    return G.sun_proj * vec4<f32>(p.xy, p.z * G.hq.w, 1.0);
}
