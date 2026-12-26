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
// ON IT, both worked out here from the same heights: its contours, two feet
// apart (one from close by, five from far), every tenth foot heavier; and the
// way the water falls, an arrow to a patch of ground, longer where it falls
// faster. While moving water is asked for, a gleam runs down each arrow.
//
// `common.wgsl` is prepended.

struct Water {
    at: vec4<f32>,     // xy = the lattice's south-west node, relative to the pack origin; z = its cell; w = how far the date is between the two rounds
    size: vec4<f32>,   // xy = its nodes each way; z = the layer's opacity; w = what the colour says (0 elevation, 1 depth below ground)
    walled: vec4<f32>, // x = 1: what is cut open is cut to show a wall, which has the water drawn on it, and this is not drawn in front of it
    scale: vec4<f32>,  // xy = the two ends of the colours, feet; z = contour interval, feet; w = feet between arrows (0 = none)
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

// a line `half` pixels wide either side of where `d` pixels is 0
fn line(d: f32, half: f32) -> f32 { return 1.0 - smoothstep(half - 0.5, half + 0.5, abs(d)); }

// the arrow of the patch a place is in: how much of it is here (x), and how brightly it is lit (y)
fn arrow(xy: vec2<f32>, px: f32) -> vec2<f32> {
    let every = W.scale.w;
    if (every <= 0.0) { return vec2<f32>(0.0); }
    // (every other row stands half a patch over, so that they do not line up into streets)
    let row = floor(xy.y / every);
    let off = vec2<f32>(fract(row * 0.5) * every, 0.0);
    let c = (floor((xy + off) / every) + 0.5) * every - off;
    let n = vec2<i32>(floor((c - W.at.xy) / W.at.z + 0.5));
    if (n.x < 2 || n.y < 2 || n.x > i32(W.size.x) - 3 || n.y > i32(W.size.y) - 3) { return vec2<f32>(0.0); }
    let g = vec2<f32>(level(n + vec2<i32>(2, 0)) - level(n - vec2<i32>(2, 0)), level(n + vec2<i32>(0, 2)) - level(n - vec2<i32>(0, 2))) / (4.0 * W.at.z);
    let fall = length(g);
    if (fall < 0.0006) { return vec2<f32>(0.0); }   // as good as level: it has no way
    let d = -g / fall;
    let p = xy - c;
    let u = dot(p, d);
    let v = abs(dot(p, vec2<f32>(-d.y, d.x)));
    // a foot in a thousand is a short arrow, a foot in twenty a long one
    let long = every * mix(0.16, 0.42, clamp((log2(fall) + 10.0) / 6.0, 0.0, 1.0));
    let head = clamp(every * 0.15, px * 5.0, long * 0.9);
    let wide = max(px * 0.95, every * 0.011);
    let shaft = (1.0 - smoothstep(wide - px * 0.5, wide + px * 0.5, v)) * step(-long, u) * step(u, long - head * 0.8);
    let reach = (long - u) / head;   // 0 at the point, 1 at the back of the head
    let tip = step(0.0, reach) * (1.0 - smoothstep(1.0 - px / head, 1.0, reach)) * (1.0 - smoothstep(reach * head * 0.42 - px * 0.5, reach * head * 0.42 + px * 0.5, v));
    var lit = 0.0;
    if (G.solid.y >= 0.0) {
        let t = fract((u + long) / (2.0 * long) * 0.6 - G.solid.y * 0.45 + fract(sin(dot(c, vec2<f32>(0.013, 0.031))) * 43.7));
        lit = smoothstep(0.75, 1.0, t);
    }
    return vec2<f32>(max(shaft, tip), lit);
}

// colour, and how much of it there is
fn face(i: TOut, zx: f32, zy: f32, wx: vec2<f32>, wy: vec2<f32>) -> vec4<f32> {
    let px = max(min(length(wx), length(wy)), 0.001);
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
    let d1 = (fract(i.z / iv + 0.5) - 0.5) / max(per, 1e-6);
    let d10 = (fract(i.z / 10.0 + 0.5) - 0.5) / max(ez / 10.0, 1e-6);
    let real = smoothstep(0.00004, 0.0002, per);
    let thin = line(d1, 0.75) * (1.0 - smoothstep(0.12, 0.34, per)) * 0.75 * real;
    let bold = line(d10, 1.35) * (1.0 - smoothstep(0.3, 1.0, ez / 10.0)) * real;
    let ink = max(thin, bold);
    col = mix(col, vec3<f32>(0.90, 0.97, 1.0), ink);
    a = mix(a, 0.97, ink);
    let w = arrow(i.world.xy, px);
    col = mix(col, mix(vec3<f32>(0.006, 0.020, 0.045), vec3<f32>(0.75, 0.97, 1.0), w.y), w.x * 0.92);
    a = mix(a, 0.95, w.x);
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
    return vec4<f32>(col, a * W.size.z * i.fade);
}

struct TFrag {
    @location(0) color: vec4<f32>,
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: TOut) -> TFrag {
    let zx = dpdx(i.z);
    let zy = dpdy(i.z);
    let wx = dpdx(i.world.xy);
    let wy = dpdy(i.world.xy);
    let c = face(i, zx, zy, wx, wy);
    if (i.fade < 0.02 || screen(i.pos.xy) >= c.a || (W.walled.x > 0.5 && in_cut(i.world.xy))) { discard; }
    var o: TFrag;
    o.color = vec4<f32>(encode(c.rgb), 1.0);
    o.depth = vec4<f32>(-i.vz, 0.0, 0.0, 1.0);
    return o;
}

@fragment
fn ghost_fs(i: TOut) -> @location(0) vec4<f32> {
    let zx = dpdx(i.z);
    let zy = dpdy(i.z);
    let wx = dpdx(i.world.xy);
    let wy = dpdy(i.world.xy);
    let ground = abs(textureLoad(D, vec2<i32>(i.pos.xy), 0).r);
    if (i.fade < 0.02 || ground <= 0.0 || i.vz <= ground * 1.00001 + 0.05) { discard; }
    let c = face(i, zx, zy, wx, wy);
    return vec4<f32>(encode(c.rgb) * c.a, c.a);
}
