// What grows and lies on the ground close to the eye: grass, weeds, and small
// stones on bare ground (sbmm-core/src/meadow.rs has the lattices and shapes).
//
// NONE OF IT IS SURVEYED. It is there because a photograph runs out: nearer
// than the camera was there is nothing more in it, and the ground reads as a
// blur painted on a hill. So nothing here is offered under the pointer, none of
// it is in a plan view, and what a cell grows is only what the land cover says
// the ground there is — grass on grass, a few weeds on bare ground, stones on
// waste and gravel, nothing on a road, a roof or the water.
//
// IT IS THE PHOTOGRAPH'S OWN COLOUR. A blade takes the colour the photograph
// has at its root, darker at the foot and lighter at the tip about that same
// mean, so a hillside of it is the hillside in the photograph, given a nap.
//
// A cell is an instance; everything about it — whether anything grows there,
// what, how tall, which way it leans — is worked out here from the cell's own
// number, so the same ground always grows the same grass and nothing is stored.
//
// `common.wgsl`, `light.wgsl` and `source.wgsl` are prepended.

struct Ring {
    base: vec4<i32>,  // xy = the cell the eye is over, counted from the pack origin; zw = that origin's own cell, so that a cell's number is the world's
    a: vec4<f32>,     // x = feet between cells; yz = from how far to how far it stands; w = radians across a pixel
    map: vec4<f32>,   // the ground round the eye: xy = its corner node relative to the pack origin; z = 1 / feet between nodes; w = nodes along a side
}

@group(2) @binding(0) var N: texture_2d<f32>;    // the ground round the eye, feet; far below = none
@group(2) @binding(1) var<uniform> R: Ring;

// four numbers from a cell's own, each 0 to 1 and none like another
fn dice(c: vec2<i32>, salt: u32) -> vec4<f32> {
    var v = vec4<u32>(bitcast<u32>(c.x), bitcast<u32>(c.y), salt, bitcast<u32>(c.x) ^ (bitcast<u32>(c.y) << 7u)) * 1664525u + 1013904223u;
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    v = v ^ (v >> vec4<u32>(16u));
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    return vec4<f32>(v >> vec4<u32>(8u)) / 16777216.0;
}

fn node(i: vec2<i32>) -> f32 { return textureLoad(N, i, 0).r; }

// the ground at a place: xy = the way it rises, feet a foot; z = its height; w = 1 if it is there at all
fn stand(xy: vec2<f32>) -> vec4<f32> {
    let p = (xy - R.map.xy) * R.map.z;
    let i = vec2<i32>(floor(p));
    let top = i32(R.map.w) - 1;
    if (i.x < 0 || i.y < 0 || i.x >= top || i.y >= top) { return vec4<f32>(0.0); }
    let f = p - vec2<f32>(i);
    let a = node(i);
    let b = node(i + vec2<i32>(1, 0));
    let c = node(i + vec2<i32>(0, 1));
    let d = node(i + vec2<i32>(1, 1));
    if (min(min(a, b), min(c, d)) < -1.0e8) { return vec4<f32>(0.0); }
    return vec4<f32>(vec2<f32>(mix(b - a, d - c, f.y), mix(c - a, d - b, f.x)) * R.map.z, mix(mix(a, b, f.x), mix(c, d, f.x), f.y), 1.0);
}

// the photograph at a place, about two feet of it together; w = 0 where none is in memory
fn photo_at(xy: vec2<f32>) -> vec4<f32> {
    let at = xy - S.org.xy;
    let e = page(at, clamp(1.0 - S.img.x, 0.0, S.img.y - 1.0));
    if (e == 0u) { return vec4<f32>(0.0); }
    let psize = 256.0 * exp2(S.img.x + f32(e >> 16u));
    let uv = fract(at / psize);
    return vec4<f32>(textureSampleLevel(P, P_s, vec2<f32>(uv.x, 1.0 - uv.y), i32((e & 0xffffu) - 1u), 0.0).rgb, 1.0);
}

// even lumps some way across, 0 to 1: where grass stands taller and where it is thin
fn lumps(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let c = vec2<i32>(i);
    return mix(mix(dice(c, 91u).x, dice(c + vec2<i32>(1, 0), 91u).x, u.x), mix(dice(c + vec2<i32>(0, 1), 91u).x, dice(c + vec2<i32>(1, 1), 91u).x, u.x), u.y);
}

struct MOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) col: vec3<f32>,
    @location(2) n: vec3<f32>,      // the ground's own facing (a blade is lit as the hill it stands on), or the stone's
    @location(3) root: vec3<f32>,   // where it stands; z = how far up its blade this is
    @location(4) then: f32,         // the light the photograph was taken in, there
}

fn nothing() -> MOut {
    var o: MOut;
    o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    return o;
}

fn light_then(n: vec3<f32>) -> f32 {
    return G.sun.w + (1.0 - G.sun.w) * max(dot(n, G.sun0.xyz), 0.0) / max(G.sun0.z, 0.15);
}

@vertex
fn vs(@location(0) v: vec3<f32>, @location(1) cell: vec2<i32>) -> MOut {
    if (G.solid.w <= 0.0) { return nothing(); }
    let c = R.base.xy + cell;
    let own = c + R.base.zw;
    let r = dice(own, 7u);
    let root = (vec2<f32>(c) + r.xy) * R.a.x;
    // how far off, before the ground is asked anything: most of a ring's square is out of it
    let flat = distance(G.eye.xy, root);
    if (flat > R.a.z || in_cut(root)) { return nothing(); }
    let g = stand(root);
    if (g.w < 0.5) { return nothing(); }
    let foot = vec3<f32>(root, g.z * G.hq.w);
    let d = distance(G.eye.xyz, foot);
    // it grows out of the ground at one end of the ring and back into it at the other, each tuft at a distance of its own
    let edge = 0.86 + 0.14 * r.z;
    var full = smoothstep(R.a.z * edge, R.a.z * edge * 0.80, d);
    if (R.a.y > 0.0) { full *= smoothstep(R.a.y, R.a.y * 1.35, d); }
    full *= G.solid.w;
    if (full <= 0.01) { return nothing(); }

    // what the ground there is; the edge between two kinds is not a ruled line
    let k = bed(root, root + (r.zw - 0.5) * 5.0);
    let photo = photo_at(root);
    if (photo.w < 0.5) { return nothing(); }
    let sum = photo.r + photo.g + photo.b + 1e-4;
    let green = clamp((2.0 * photo.g - photo.r - photo.b) / sum * 9.0, -0.4, 1.0);
    let patches = lumps(vec2<f32>(own) * R.a.x / 11.0) * 0.65 + lumps(vec2<f32>(own) * R.a.x / 3.7) * 0.35;
    var thick = 0.0;   // the share of cells with a tuft in them
    var tall = 0.0;    // feet
    if (k == GRASS) { thick = 0.92 + 0.3 * green; tall = 0.28 + 0.75 * patches * patches; }
    else if (k == WOODS) { thick = 0.40 + 0.3 * green; tall = 0.30 + 0.85 * patches; }
    else if (k == BARE) { thick = 0.05 + 0.45 * max(green, 0.0) + 0.22 * smoothstep(0.55, 0.8, patches); tall = 0.18 + 0.45 * patches; }
    else if (k == WASTE) { thick = 0.012 + 0.30 * max(green - 0.1, 0.0) + 0.06 * smoothstep(0.6, 0.85, patches); tall = 0.16 + 0.40 * patches; }
    else if (k == GRAVEL) { thick = 0.006; tall = 0.2; }
    // pale and grey in the photograph is a path, a slab or a car: nothing grows on it whatever it was mapped as
    let grey = 1.0 - (max(photo.r, max(photo.g, photo.b)) - min(photo.r, min(photo.g, photo.b))) / max(max(photo.r, max(photo.g, photo.b)), 1e-3);
    thick *= 1.0 - smoothstep(0.80, 0.93, grey) * smoothstep(0.16, 0.34, photo.g);
    if (r.w > thick) { return nothing(); }
    // beside a road less will do: where a drive meets it the map of the roads has a gap, and asphalt is grey where grass is not
    if (grey > 0.45 + 0.2 * r.w && by_road(root)) { return nothing(); }

    // one blade of the tuft
    let blade = dice(own, 131u + u32(v.x) * 17u);
    let turn = blade.x * 6.2831853;
    let out_ = vec2<f32>(cos(turn), sin(turn));
    // (a ring's tufts are as broad as its cells are apart)
    let spread = R.a.x * 0.42;
    let up = v.z;
    // How many of the view's pixels it stands: a blade under a pixel or two is not grass but a speck, there in one frame
    // and gone in the next. It sinks into the ground before it is that small, and loses its lights and darks on the way.
    let px = R.a.w * d;
    let stands_px = tall / px;
    full *= smoothstep(2.5, 7.0, stands_px * (1.0 + 0.16 * R.a.x));
    if (full <= 0.01) { return nothing(); }
    let h = tall * (0.50 + 0.80 * blade.y * blade.y + 0.15 * blade.y) * full * (1.0 + 0.16 * R.a.x);
    let from_eye = normalize(root - G.eye.xy);
    // a blade is turned any way, but never quite edge on
    let flat_on = vec2<f32>(-from_eye.y, from_eye.x);
    let side = normalize(flat_on + out_ * 0.7);
    // no thinner than a pixel, or it comes and goes as the eye moves
    let wide = max(0.020 + 0.016 * blade.z, R.a.w * d * 0.75) * (1.0 - 0.75 * up * up) * smoothstep(0.0, 0.35, full);
    let gust = breeze(root + out_) * h * 0.55;
    let bend = out_ * h * (0.18 + 0.50 * blade.w) + gust;
    let plan = root + out_ * spread * sqrt(blade.z) + bend * up * up + side * wide * v.y;
    let g2 = stand(root + out_ * spread * sqrt(blade.z));
    let seat = select(g.z, g2.z, g2.w > 0.5);
    let world = vec3<f32>(plan, (seat - 0.05 + h * up * (1.0 - 0.22 * up * length(bend) / max(h, 0.01))) * G.hq.w);

    let n = normalize(vec3<f32>(-g.xy * G.hq.w, 1.0));
    // the colour: the photograph's, about its own mean from foot to tip; some of it dry
    let dry = blade.w * blade.w * (1.0 - 0.6 * max(green, 0.0));
    let deep = mix(0.93, mix(0.60, 0.86, smoothstep(20.0, 160.0, d)), smoothstep(4.0, 18.0, stands_px));
    var col = photo.rgb * mix(deep, 1.96 - deep, up) * (0.86 + 0.28 * blade.z);
    col *= mix(vec3<f32>(1.0), vec3<f32>(1.16, 1.05, 0.80), dry);
    col *= mix(vec3<f32>(1.0), vec3<f32>(0.92, 1.07, 0.86), max(green, 0.0) * 0.7);
    var o: MOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.col = col;
    o.n = n;
    o.root = vec3<f32>(root, up * h);
    o.then = light_then(n);
    return o;
}

@vertex
fn vs_stone(@location(0) v: vec3<f32>, @location(1) cell: vec2<i32>) -> MOut {
    if (G.solid.w <= 0.0) { return nothing(); }
    let c = R.base.xy + cell;
    let own = c + R.base.zw;
    let r = dice(own, 53u);
    let root = (vec2<f32>(c) + r.xy) * R.a.x;
    if (distance(G.eye.xy, root) > R.a.z || in_cut(root)) { return nothing(); }
    let k = bed(root, root + (r.zw - 0.5) * 5.0);
    var thick = 0.0;
    if (k == WASTE) { thick = 0.62; } else if (k == GRAVEL) { thick = 0.40; } else if (k == BARE) { thick = 0.30; } else if (k == GRASS || k == WOODS) { thick = 0.03; }
    // they lie in drifts
    thick *= 0.25 + 1.5 * lumps(vec2<f32>(own) * R.a.x / 14.0);
    if (r.w > thick) { return nothing(); }
    let g = stand(root);
    let photo = photo_at(root);
    if (g.w < 0.5 || photo.w < 0.5) { return nothing(); }
    let d = distance(G.eye.xyz, vec3<f32>(root, g.z * G.hq.w));
    let s = dice(own, 211u);
    // many small ones and a few the size of a fist or a foot: nothing anyone would log as a boulder
    let size = (0.05 + 0.34 * pow(s.x, 5.0)) * smoothstep(R.a.z, R.a.z * 0.7, d) * G.solid.w;
    // (a stone that is not two pixels across is a speck that comes and goes: it lies in the ground's own grain instead)
    let across = size / max(R.a.w * d, 1e-6);
    if (across < 0.8) { return nothing(); }
    let turn = s.y * 6.2831853;
    let rot = mat2x2<f32>(cos(turn), sin(turn), -sin(turn), cos(turn));
    // each corner in or out by a share of its own, so that no two are the same stone
    let rough = 0.72 + 0.5 * dice(own, 301u + u32((v.x + 2.0) * 37.0) + u32((v.y + 2.0) * 101.0) + u32((v.z + 2.0) * 211.0)).x;
    let shape = vec3<f32>(1.0, 0.62 + 0.38 * s.z, 0.42 + 0.30 * s.w);
    let p = v * shape * rough * size;
    let world = vec3<f32>(root + rot * p.xy, (g.z + p.z + size * 0.12) * G.hq.w);
    var o: MOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    let m = v / shape;
    o.n = normalize(vec3<f32>(rot * m.xy, m.z));
    let lum = dot(photo.rgb, vec3<f32>(0.30, 0.59, 0.11));
    o.col = mix(photo.rgb, mix(photo.rgb, vec3<f32>(lum), 0.35) * (0.80 + 0.75 * s.w) * mix(0.55, 1.0, smoothstep(-0.4, 0.5, v.z)), smoothstep(0.8, 2.6, across));
    o.root = vec3<f32>(root, 0.0);
    // a stone stands in the light, it was not photographed: it is lit by all of it
    o.then = 1.0;
    return o;
}

struct MFrag {
    @location(0) color: vec4<f32>,
    // the second target is the ground's depth: a line laid on the ground is laid over the grass in front of it too, and is not lost in it
    @location(1) depth: vec4<f32>,
}

fn finish(i: MOut, col: vec3<f32>) -> MFrag {
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    var o: MFrag;
    o.color = vec4<f32>(encode(mix(col, haze_to(i.world), veil(i.world, far))), 1.0);
    o.depth = vec4<f32>(dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}

// (w = how much of it there is; rgb = its colour at this hour, as the ground's is)
fn light_now(i: MOut, n: vec3<f32>) -> vec4<f32> {
    let stands = light_at(i.root.xy);
    let sun = past_hills(stands, i.root.z) * past_things(i.world, i.pos.xy);
    let dim = G.sun.w * mix(1.0, stands.y, G.full.w);
    let now = dim + (1.0 - G.sun.w) * sun * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    return vec4<f32>(hue(1.0 - dim / max(now, 0.001)), now);
}

@fragment
fn fs(i: MOut) -> MFrag {
    let n = normalize(i.n);
    let now = light_now(i, n);
    var col = i.col * clamp(now.w / max(i.then, 0.05), 0.22, 1.7) * now.rgb;
    // a blade with the sun behind it lets some through
    let v = normalize(i.world - G.eye.xyz);
    col += i.col * vec3<f32>(0.9, 1.0, 0.45) * pow(max(dot(v, G.sun.xyz), 0.0), 5.0) * 0.55 * smoothstep(0.0, 0.5, i.root.z) * hue(1.0);
    return finish(i, col);
}

@fragment
fn fs_stone(i: MOut) -> MFrag {
    let n = normalize(i.n);
    let now = light_now(i, n);
    return finish(i, i.col * clamp(now.w, 0.18, 1.7) * now.rgb);
}
