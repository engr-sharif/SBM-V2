// The ground: one grid mesh, drawn once per patch, displaced and lit on the GPU.
//
// HEIGHTS are the source's own 16-bit integers (sbmm-core/src/pack.rs), one
// 257 x 257 tile per layer of an array texture, read with textureLoad and never
// filtered by a sampler: the ground that is drawn is the ground that is analysed.
//
// LIGHT comes from those same integers, per pixel: the slope of the cell a
// fragment falls in, so a bench or a gully is lit as the lidar has it at every
// level of detail, and a level changing does not change how the ground is lit.
//
// THE PHOTOGRAPH is found through a page table (sbmm-core/src/pages.rs): one
// lookup says which layer of the image array holds the finest loaded picture
// of this spot. It is shown AS PHOTOGRAPHED: the picture already holds the
// light it was taken in, so it is multiplied by (light now) / (light then),
// which is exactly 1 until the sun is moved.
//
// TWO GROUNDS are drawn with this one shader: the survey, and the public
// terrain of the country around it. The country tucks itself UNDER the survey
// wherever the survey has ground (a coverage map says where), so the survey's
// surface is always the one seen, and its lake is drawn as water.
//
// Written to the subset both backends take (WebGPU, and WebGL2 through naga).
// `common.wgsl` is prepended: the frame's globals and the sky.

struct Source {
    hq: vec4<f32>,   // x = zmin; y = step; z = coarsest height level; w = 1 for the country around the survey
    img: vec4<f32>,  // x = finest image level; y = levels in the table; z = table side at the finest level; w = visibility range of a 1-ft level
    org: vec4<f32>,  // xy = this ground's lattice origin, relative to the view's; z = water level, feet (far below = none)
    cov: vec4<f32>,  // xy = the coverage map's south-west node, relative to the view's origin; zw = 1 / its size in feet
}

@group(0) @binding(1) var H: texture_2d_array<u32>;
@group(0) @binding(2) var P: texture_2d_array<f32>;
@group(0) @binding(3) var P_s: sampler;
@group(0) @binding(4) var T: texture_2d<u32>;
@group(0) @binding(5) var<uniform> S: Source;
@group(0) @binding(6) var C: texture_2d<f32>;

fn hq(n: vec2<i32>, layer: u32) -> u32 {
    return textureLoad(H, clamp(n, vec2<i32>(0), vec2<i32>(256)), i32(layer), 0).r;
}

// how far inside the survey a point is: 0 at its edge and beyond, 1 well inside
fn covered(xy: vec2<f32>) -> f32 {
    let uv = (xy - S.cov.xy) * S.cov.zw;
    if (S.hq.w < 0.5 || uv.x <= 0.0 || uv.y <= 0.0 || uv.x >= 1.0 || uv.y >= 1.0) { return 0.0; }
    return textureSampleLevel(C, P_s, uv, 0.0).r;
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) node: vec2<f32>,
    @location(2) morph: f32,
    @location(3) @interpolate(flat) ids: vec2<u32>,
    @location(4) elev: f32,
}

@vertex
fn vs(@location(0) uvs: vec3<f32>, @location(1) tile: vec2<f32>, @location(2) inst: vec4<u32>) -> VOut {
    let uv = uvs.xy;
    let level = inst.z;
    let layer = inst.w;
    let cell = exp2(f32(level));
    let n0 = vec2<i32>(inst.xy) + vec2<i32>(uv);

    // where this vertex is before any morph, to measure its distance from the eye
    let z0 = (S.hq.x + (f32(hq(n0, layer)) - 1.0) * S.hq.y) * G.hq.w;
    let p0 = vec3<f32>(tile + vec2<f32>(n0) * cell, z0);
    let r = S.img.w * cell;
    let m0 = mix(r * 0.5, r, G.hq.z);
    var k = clamp((distance(G.eye.xyz, p0) - m0) / (r - m0), 0.0, 1.0);
    if (f32(level) >= S.hq.z) { k = 0.0; }    // nothing coarser to morph into

    // an odd vertex slides onto its even neighbour: at k = 1 this patch IS the next level
    let odd = fract(vec2<f32>(n0) * 0.5) * 2.0;
    let nm = vec2<f32>(n0) - odd * k;
    let b = vec2<i32>(floor(nm));
    let f = nm - vec2<f32>(b);
    let h = mix(mix(f32(hq(b, layer)), f32(hq(b + vec2<i32>(1, 0), layer)), f.x),
                mix(f32(hq(b + vec2<i32>(0, 1), layer)), f32(hq(b + vec2<i32>(1, 1), layer)), f.x), f.y);
    let elev = S.hq.x + (h - 1.0) * S.hq.y;
    var p = vec3<f32>(tile + nm * cell, elev * G.hq.w);
    // the skirt: a rim hanging under the patch's edge, so that where two levels meet
    // without a morph (a tile still on its way, the edge of the 1-ft window) no sky shows
    p.z -= uvs.z * (4.0 * cell + 4.0) * G.hq.w;
    // the country sinks under the survey: by more where its cells are coarser, since
    // a coarse triangle can stand that much proud of the fine ground it shares nodes with
    p.z -= covered(p.xy) * (3.0 + 0.6 * cell) * G.hq.w;

    var o: VOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.world = p;
    o.node = nm;
    o.morph = k;
    o.ids = vec2<u32>(level, layer);
    o.elev = elev;
    return o;
}

fn ramp(t: f32) -> vec3<f32> {
    let a = vec3<f32>(0.10, 0.17, 0.11);
    let b = vec3<f32>(0.30, 0.28, 0.16);
    let c = vec3<f32>(0.36, 0.27, 0.20);
    let d = vec3<f32>(0.74, 0.72, 0.68);
    if (t < 0.33) { return mix(a, b, t / 0.33); }
    if (t < 0.66) { return mix(b, c, (t - 0.33) / 0.33); }
    return mix(c, d, (t - 0.66) / 0.34);
}

// slope of the bilinear patch over one cell: corner values a b / c d, f inside it
fn slope(a: f32, b: f32, c: f32, d: f32, f: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(mix(b - a, d - c, f.y), mix(c - a, d - b, f.x));
}

// open water: the sky off a still surface, more of it the lower the eye
fn water(world: vec3<f32>) -> vec3<f32> {
    let v = normalize(world - G.eye.xyz);
    let up = max(-v.z, 0.0);
    let fresnel = 0.03 + 0.97 * pow(1.0 - up, 5.0);
    let deep = vec3<f32>(0.012, 0.070, 0.095) * (0.35 + 0.65 * clamp(G.sun.z * 3.0, 0.0, 1.0));
    let r = vec3<f32>(v.xy, -v.z);
    let glint = pow(max(dot(normalize(r), G.sun.xyz), 0.0), 300.0) * 2.0;
    return mix(deep, sky(normalize(r)), fresnel) + vec3<f32>(1.0, 0.92, 0.78) * glint;
}

struct FOut {
    @location(0) color: vec4<f32>,
    // feet along the view to this point of ground: what the layers drawn afterwards find the ground by
    @location(1) depth: vec4<f32>,
}

// The page table's entry for a point of this ground (feet from its lattice origin) at a level
// of the table (0 = the finest): 0 when nothing covers it.
fn page(at: vec2<f32>, li: f32) -> u32 {
    let side = i32(S.img.z) >> u32(li);
    let tc = vec2<i32>(floor(at / (256.0 * exp2(S.img.x + li))));
    if (tc.x < 0 || tc.y < 0 || tc.x >= side || tc.y >= side) { return 0u; }
    return textureLoad(T, tc, i32(li)).r;
}

@fragment
fn fs(i: VOut) -> FOut {
    // screen-space derivatives first: nothing below may sit between them and a discard
    let wdx = dpdx(i.world.xy);
    let wdy = dpdy(i.world.xy);
    // the level is chosen by the footprint's SHORT side; the sampler's anisotropic taps
    // cover the long side, up to 8 to 1, so a road seen at a low angle stays a road
    // (`img.w` is that ratio; 1 on a software renderer, where the extra taps cost a frame)
    let ft_per_px = max(min(length(wdx), length(wdy)), max(length(wdx), length(wdy)) / G.img.w);

    let level = i.ids.x;
    let layer = i.ids.y;
    let cell = exp2(f32(level));
    let nb = clamp(vec2<i32>(floor(i.node)), vec2<i32>(0), vec2<i32>(255));
    let a = hq(nb, layer);
    let b = hq(nb + vec2<i32>(1, 0), layer);
    let c = hq(nb + vec2<i32>(0, 1), layer);
    let d = hq(nb + vec2<i32>(1, 1), layer);
    if (a == 0u || b == 0u || c == 0u || d == 0u) { discard; }   // a cell that touches NoData is not ground
    if (covered(i.world.xy) > 0.995) { discard; }                // well inside the survey, the survey is the ground

    var g = slope(f32(a), f32(b), f32(c), f32(d), i.node - vec2<f32>(nb)) * (S.hq.y / cell);
    if (i.morph > 0.002) {
        // the same slope on the next level's lattice (its nodes are this level's even nodes)
        let n2 = clamp((nb / 2) * 2, vec2<i32>(0), vec2<i32>(254));
        let a2 = hq(n2, layer);
        let b2 = hq(n2 + vec2<i32>(2, 0), layer);
        let c2 = hq(n2 + vec2<i32>(0, 2), layer);
        let d2 = hq(n2 + vec2<i32>(2, 2), layer);
        if (a2 != 0u && b2 != 0u && c2 != 0u && d2 != 0u) {
            let g2 = slope(f32(a2), f32(b2), f32(c2), f32(d2), (i.node - vec2<f32>(n2)) * 0.5) * (S.hq.y / (2.0 * cell));
            g = mix(g, g2, i.morph);
        }
    }
    let n = normalize(vec3<f32>(-g * G.hq.w, 1.0));
    let amb = G.sun.w;
    let now = amb + (1.0 - amb) * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    let then = amb + (1.0 - amb) * max(dot(n, G.sun0.xyz), 0.0) / max(G.sun0.z, 0.15);

    // the photograph, through the page table
    var col = ramp(clamp((i.elev - 1320.0) / 900.0, 0.0, 1.0)) * now;
    if (i.elev <= S.org.z) {
        col = water(i.world);
    } else if (G.misc.w > 0.5) {
        let at = i.world.xy - S.org.xy;
        // The level this pixel should be sampled at, and the page the table has for it: its own,
        // or — when that tile is not in memory — the nearest ancestor that is. An ancestor can be
        // many levels coarser. A pixel of ground seen at a low angle is long, and the level its
        // SHORT side calls for is often in memory when the one its long side calls for is not:
        // then that finer page is the better stand-in, unless it is so much finer it would sparkle.
        let li = clamp(floor(log2(max(ft_per_px, 0.0001))) - S.img.x, 0.0, S.img.y - 1.0);
        let ls = clamp(floor(log2(max(min(length(wdx), length(wdy)), 0.0001))) - S.img.x, 0.0, S.img.y - 1.0);
        var e = page(at, li);
        if (ls < li && (e == 0u || f32(e >> 16u) > li)) {
            let finer = page(at, ls);
            if (finer != 0u && (e == 0u || finer >> 16u < e >> 16u) && li - f32(finer >> 16u) <= 3.0) { e = finer; }
        }
        {
            if (e != 0u) {
                let psize = 256.0 * exp2(S.img.x + f32(e >> 16u));
                let uv = fract(at / psize);
                let pl = i32((e & 0xffffu) - 1u);
                let puv = vec2<f32>(uv.x, 1.0 - uv.y);
                var photo = textureSampleLevel(P, P_s, puv, pl, 0.0).rgb;
                if (G.img.w > 1.5) {
                    photo = textureSampleGrad(P, P_s, puv, pl, vec2<f32>(wdx.x, -wdx.y) / psize, vec2<f32>(wdy.x, -wdy.y) / psize).rgb;
                }
                col = photo * mix(1.0, clamp(now / then, 0.3, 1.7), G.sun0.w);
            }
        }
    }
    if (G.misc.z > 0.5) {
        let t = fract((f32(level) + i.morph) * 0.5);
        col = mix(col, vec3<f32>(t * 2.0, 0.4, 1.0 - t), 0.35);
    }
    // haze builds with distance BEYOND the target, so a plan view has none
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
    var o: FOut;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}
