// The ground: one grid mesh, drawn once per patch, displaced and lit on the GPU.
//
// HEIGHTS are the survey's own 16-bit integers (sbmm-core/src/pack.rs), one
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
// Written to the subset both backends take (WebGPU, and WebGL2 through naga).

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,   // xyz relative to the pack origin; w = visibility range of a 1-ft level
    hq: vec4<f32>,    // x = zmin; y = step; z = morph start (0..1); w = vertical scale
    sun: vec4<f32>,   // xyz = towards the sun now; w = share of the light that is ambient
    sun0: vec4<f32>,  // xyz = towards the sun in the photograph; w = 1 to relight
    misc: vec4<f32>,  // x = coarsest height level; y = 1 when the target is not sRGB; z = tint by level; w = 1 when imagery is on
    img: vec4<f32>,   // x = finest image level; y = levels in the table; z = table side at the finest level; w = anisotropy (1 = off)
}

@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var H: texture_2d_array<u32>;
@group(0) @binding(2) var P: texture_2d_array<f32>;
@group(0) @binding(3) var P_s: sampler;
@group(0) @binding(4) var T: texture_2d<u32>;

fn hq(n: vec2<i32>, layer: u32) -> u32 {
    return textureLoad(H, clamp(n, vec2<i32>(0), vec2<i32>(256)), i32(layer), 0).r;
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) node: vec2<f32>,
    @location(2) morph: f32,
    @location(3) @interpolate(flat) ids: vec2<u32>,
}

@vertex
fn vs(@location(0) uv: vec2<f32>, @location(1) tile: vec2<f32>, @location(2) inst: vec4<u32>) -> VOut {
    let level = inst.z;
    let layer = inst.w;
    let cell = exp2(f32(level));
    let n0 = vec2<i32>(inst.xy) + vec2<i32>(uv);

    // where this vertex is before any morph, to measure its distance from the eye
    let z0 = (G.hq.x + (f32(hq(n0, layer)) - 1.0) * G.hq.y) * G.hq.w;
    let p0 = vec3<f32>(tile + vec2<f32>(n0) * cell, z0);
    let r = G.eye.w * cell;
    let m0 = mix(r * 0.5, r, G.hq.z);
    var k = clamp((distance(G.eye.xyz, p0) - m0) / (r - m0), 0.0, 1.0);
    if (f32(level) >= G.misc.x) { k = 0.0; }    // nothing coarser to morph into

    // an odd vertex slides onto its even neighbour: at k = 1 this patch IS the next level
    let odd = fract(vec2<f32>(n0) * 0.5) * 2.0;
    let nm = vec2<f32>(n0) - odd * k;
    let b = vec2<i32>(floor(nm));
    let f = nm - vec2<f32>(b);
    let h = mix(mix(f32(hq(b, layer)), f32(hq(b + vec2<i32>(1, 0), layer)), f.x),
                mix(f32(hq(b + vec2<i32>(0, 1), layer)), f32(hq(b + vec2<i32>(1, 1), layer)), f.x), f.y);
    let p = vec3<f32>(tile + nm * cell, (G.hq.x + (h - 1.0) * G.hq.y) * G.hq.w);

    var o: VOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.world = p;
    o.node = nm;
    o.morph = k;
    o.ids = vec2<u32>(level, layer);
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

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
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

    var g = slope(f32(a), f32(b), f32(c), f32(d), i.node - vec2<f32>(nb)) * (G.hq.y / cell);
    if (i.morph > 0.002) {
        // the same slope on the next level's lattice (its nodes are this level's even nodes)
        let n2 = clamp((nb / 2) * 2, vec2<i32>(0), vec2<i32>(254));
        let a2 = hq(n2, layer);
        let b2 = hq(n2 + vec2<i32>(2, 0), layer);
        let c2 = hq(n2 + vec2<i32>(0, 2), layer);
        let d2 = hq(n2 + vec2<i32>(2, 2), layer);
        if (a2 != 0u && b2 != 0u && c2 != 0u && d2 != 0u) {
            let g2 = slope(f32(a2), f32(b2), f32(c2), f32(d2), (i.node - vec2<f32>(n2)) * 0.5) * (G.hq.y / (2.0 * cell));
            g = mix(g, g2, i.morph);
        }
    }
    let n = normalize(vec3<f32>(-g * G.hq.w, 1.0));
    let amb = G.sun.w;
    let now = amb + (1.0 - amb) * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    let then = amb + (1.0 - amb) * max(dot(n, G.sun0.xyz), 0.0) / max(G.sun0.z, 0.15);

    // the photograph, through the page table
    var col = ramp(clamp((i.world.z / G.hq.w - G.hq.x - 20.0) / 900.0, 0.0, 1.0)) * now;
    if (G.misc.w > 0.5) {
        let li = clamp(floor(log2(max(ft_per_px, 0.0001))) - G.img.x, 0.0, G.img.y - 1.0);
        let side = i32(G.img.z) >> u32(li);
        let tc = vec2<i32>(floor(i.world.xy / (256.0 * exp2(G.img.x + li))));
        if (tc.x >= 0 && tc.y >= 0 && tc.x < side && tc.y < side) {
            let e = textureLoad(T, tc, i32(li)).r;
            if (e != 0u) {
                let psize = 256.0 * exp2(G.img.x + f32(e >> 16u));
                let uv = fract(i.world.xy / psize);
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
    if (G.misc.y > 0.5) { col = pow(col, vec3<f32>(1.0 / 2.2)); }
    return vec4<f32>(col, 1.0);
}
