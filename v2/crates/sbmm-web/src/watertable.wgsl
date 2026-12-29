// The water table: the surface through the water standing in the shallow
// wells, under the ground (sbmm-core/src/wells.rs `Pair`).
//
// TWO ROUNDS OF READINGS lie in one texture and the date is a number between
// them, so the table rises and falls without anything being worked out or
// handed over again: every height here is a mix of two.
//
// SEEN THROUGH THE GROUND. Where the ground is cut open it is drawn with the
// ground, against its depth, through a screen of dots as every see-through
// surface is. Everywhere else it lies UNDER the ground: it is laid over the
// picture afterwards, on what the ground hides of it (the ground wrote how far
// it is at each pixel), strongly enough that the ground above reads as glass
// over it. It is fainter the farther it is from a well, by the share each node
// carries, and is not there at all past the wells' hull and its margin.
//
// ON IT its contours, worked out here from the same heights, smooth between the
// nodes (`fine`): of the water's elevation, or of its depth when that is what the
// colour says; as far apart as `sbmm-core/src/wells.rs` `interval` says for how
// near it is looked at, some of them heavier; named along them by the page's letters. The ways the water
// goes down it are drawn after (`ways.wgsl`).
//
// `common.wgsl` is prepended.

struct Water {
    at: vec4<f32>,     // xy = the lattice's south-west node, relative to the pack origin; z = its cell; w = how far the date is between the two rounds
    size: vec4<f32>,   // xy = its nodes each way; z = the layer's opacity; w = what the colour says (0 elevation, 1 depth below ground)
    walled: vec4<f32>, // y = the feet between the heavy contours; z = 1: near enough that a contour is to be smooth between the nodes; x = 1: what is cut open is cut to show a wall, which has the water drawn on it, and this is not drawn in front of it
    scale: vec4<f32>,  // xy = the two ends of the colours, feet; z = contour interval, feet
}

@group(0) @binding(1) var D: texture_2d<f32>;
@group(0) @binding(2) var<uniform> W: Water;
@group(0) @binding(3) var T: texture_2d<f32>;   // a node: the elevation on each round, how strongly it is drawn on each (packed), the ground

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) z: f32,      // the water, feet
    @location(2) deep: f32,   // feet of ground over it
    @location(3) fade: f32,
    @location(4) vz: f32,
}

fn node(i: vec2<i32>) -> vec4<f32> {
    return textureLoad(T, clamp(i, vec2<i32>(0), vec2<i32>(W.size.xy) - vec2<i32>(1)), 0);
}
fn level(i: vec2<i32>) -> f32 {
    let t = node(i);
    return mix(t.x, t.y, W.at.w);
}

@vertex
fn vs(@builtin(vertex_index) k: u32) -> TOut {
    let nx = u32(W.size.x);
    let i = vec2<i32>(i32(k % nx), i32(k / nx));
    let t = node(i);
    let z = mix(t.x, t.y, W.at.w);
    let world = vec3<f32>(W.at.xy + vec2<f32>(i) * W.at.z, z * G.hq.w);
    var o: TOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.z = z;
    o.deep = clamp(t.w - z, 0.0, 400.0);
    o.fade = mix(fract(t.z) * 2.0, floor(t.z) / 255.0, W.at.w);
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    return o;
}

// the colours: the page's legend has the same five stops (`gwater.ts`)
fn ramp(t: f32) -> vec3<f32> {
    var s: array<vec3<f32>, 5>;
    if (W.size.w < 0.5) {
        s = array<vec3<f32>, 5>(vec3<f32>(16.0, 52.0, 110.0), vec3<f32>(22.0, 100.0, 168.0), vec3<f32>(38.0, 158.0, 200.0), vec3<f32>(110.0, 208.0, 214.0), vec3<f32>(222.0, 246.0, 236.0));
    } else {
        s = array<vec3<f32>, 5>(vec3<f32>(246.0, 226.0, 150.0), vec3<f32>(132.0, 204.0, 150.0), vec3<f32>(44.0, 150.0, 170.0), vec3<f32>(34.0, 90.0, 158.0), vec3<f32>(38.0, 38.0, 102.0));
    }
    let f = clamp(t, 0.0, 1.0) * 4.0;
    let k = min(i32(floor(f)), 3);
    return pow(mix(s[k], s[k + 1], f - f32(k)) / 255.0, vec3<f32>(2.2));
}

// the four shares of a cubic through four nodes in a row (Catmull and Rom's), `t` of the way from the second to the third
fn shares(t: f32) -> vec4<f32> {
    return vec4<f32>(((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t);
}
// what the lines are of at a place — the water's elevation, or how deep it is — smooth across the nodes, and a node's
// own at the node; where there is no ground near for a depth, as the corners of the piece have it
fn fine(i: TOut) -> f32 {
    if (W.walled.z < 0.5) { return select(i.z, i.deep, W.size.w > 0.5); }
    let q = (i.world.xy - W.at.xy) / W.at.z;
    let c = floor(q);
    let u = shares(q.x - c.x);
    let v = shares(q.y - c.y);
    var z = 0.0;
    var g = 0.0;
    var low = 0.0;
    for (var b = 0; b < 4; b++) {
        for (var a = 0; a < 4; a++) {
            let t = node(vec2<i32>(c) + vec2<i32>(a - 1, b - 1));
            let w = u[a] * v[b];
            z += mix(t.x, t.y, W.at.w) * w;
            g += t.w * w;
            low = min(low, t.w);
        }
    }
    if (W.size.w < 0.5) { return z; }
    return select(g - z, i.deep, low < -1.0e5);
}

// a line `half` pixels wide either side of where `d` pixels is 0
fn line(d: f32, half: f32) -> f32 { return 1.0 - smoothstep(half - 0.5, half + 0.5, abs(d)); }

// colour, and how much of it there is
fn face(i: TOut, level_of: f32, zx: f32, zy: f32, wx: vec2<f32>, wy: vec2<f32>) -> vec4<f32> {
    let ez = max(length(vec2<f32>(zx, zy)), 1e-6);
    // which way it faces, its relief made ten times what it is: a water table is flat to the eye
    let q = vec2<i32>(floor((i.world.xy - W.at.xy) / W.at.z + 0.5));
    let g = vec2<f32>(level(q + vec2<i32>(1, 0)) - level(q - vec2<i32>(1, 0)), level(q + vec2<i32>(0, 1)) - level(q - vec2<i32>(0, 1))) / (2.0 * W.at.z);
    let n = normalize(vec3<f32>(-g * 10.0, 1.0));
    var t = (i.z - W.scale.x) / max(W.scale.y - W.scale.x, 0.1);
    if (W.size.w > 0.5) { t = i.deep / max(W.scale.y, 1.0); }
    var col = ramp(t) * (0.62 + 0.46 * max(dot(n, normalize(vec3<f32>(-0.5, 0.6, 0.75))), 0.0));
    // a little of the sky off it, the lower the eye
    let v = normalize(i.world - G.eye.xyz);
    let up = abs(v.z);
    col = mix(col, vec3<f32>(0.62, 0.80, 0.92), 0.30 * pow(1.0 - up, 4.0));
    var a = 0.66;
    // contours, thinned out where they would run together
    let iv = W.scale.z;
    let per = ez / iv;
    let every = max(W.walled.y, iv);
    let d1 = (fract(level_of / iv + 0.5) - 0.5) / max(per, 1e-6);
    let d10 = (fract(level_of / every + 0.5) - 0.5) / max(ez / every, 1e-6);
    let real = smoothstep(0.00004, 0.0002, per);
    let thin = line(d1, 0.75) * (1.0 - smoothstep(0.12, 0.34, per)) * 0.75 * real;
    let bold = line(d10, 1.35) * (1.0 - smoothstep(0.12, 0.34, ez / every)) * real;
    let ink = max(thin, bold);
    col = mix(col, vec3<f32>(0.90, 0.97, 1.0), ink);
    a = mix(a, 0.97, ink);
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    return vec4<f32>(col, a * W.size.z * i.fade);
}

struct TFrag {
    @location(0) color: vec4<f32>,
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: TOut) -> TFrag {
    let line_of = fine(i);
    let zx = dpdx(line_of);
    let zy = dpdy(line_of);
    let wx = dpdx(i.world.xy);
    let wy = dpdy(i.world.xy);
    let c = face(i, line_of, zx, zy, wx, wy);
    if (i.fade < 0.02 || screen(i.pos.xy) >= c.a || (W.walled.x > 0.5 && in_cut(i.world.xy))) { discard; }
    var o: TFrag;
    o.color = vec4<f32>(encode(c.rgb), 1.0);
    o.depth = vec4<f32>(-i.vz, 0.0, 0.0, 1.0);
    return o;
}

@fragment
fn ghost_fs(i: TOut) -> @location(0) vec4<f32> {
    let line_of = fine(i);
    let zx = dpdx(line_of);
    let zy = dpdy(line_of);
    let wx = dpdx(i.world.xy);
    let wy = dpdy(i.world.xy);
    let ground = abs(found(textureLoad(D, there(i.pos.xy), 0).r));
    if (i.fade < 0.02 || ground <= 0.0 || i.vz <= ground * 1.00001 + 0.05) { discard; }
    let c = face(i, line_of, zx, zy, wx, wy);
    return vec4<f32>(encode(c.rgb) * c.a, c.a);
}
