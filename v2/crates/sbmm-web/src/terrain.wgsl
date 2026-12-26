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
// THE GROUND CUT OPEN. A model of what is under the ground (the TEM's resistivity, gridded) is
// kept as a block of colour: across it the plan, down it the depth below ground. Inside the cut's
// rectangle the survey's surface is lowered — by a depth, or to an elevation — and wears the
// block where it now is: the floor of the cut is the slice at that depth, and its sides, which
// are the cells that span the rectangle's edge, are the model down through the ground. Nothing
// is fetched or worked out to move the cut or deepen it: both are numbers in the frame's globals.
@group(1) @binding(0) var V: texture_3d<f32>;
@group(1) @binding(1) var V_s: sampler;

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
    @location(5) down: f32,   // feet this point of the ground was lowered by the cut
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

    // the cut: the survey's own ground, inside the rectangle, lowered by a depth or to an elevation
    var down = 0.0;
    if (S.hq.w < 0.5 && in_cut(p.xy)) {
        if (G.cut2.y < 1.5) { down = G.cut2.x; } else { down = max(elev - G.cut2.x, 0.0); }
        p.z -= down * G.hq.w;
    }

    var o: VOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.world = p;
    o.down = down;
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

// A colour scale of six stops, as the current app draws it: 0 = slope (0 to 45
// degrees), 1 = elevation (low to high). The stops are the legend's own, so they
// are mixed as the legend mixes them and only then taken into the light's space.
fn scale(which: i32, t: f32) -> vec3<f32> {
    var s: array<vec3<f32>, 6>;
    if (which == 0) {
        s = array<vec3<f32>, 6>(vec3<f32>(46.0, 89.0, 58.0), vec3<f32>(122.0, 168.0, 82.0), vec3<f32>(222.0, 199.0, 84.0), vec3<f32>(226.0, 133.0, 62.0), vec3<f32>(204.0, 66.0, 57.0), vec3<f32>(131.0, 54.0, 122.0));
    } else {
        s = array<vec3<f32>, 6>(vec3<f32>(38.0, 84.0, 105.0), vec3<f32>(64.0, 130.0, 109.0), vec3<f32>(141.0, 166.0, 92.0), vec3<f32>(216.0, 187.0, 122.0), vec3<f32>(190.0, 138.0, 96.0), vec3<f32>(236.0, 232.0, 227.0));
    }
    let f = clamp(t, 0.0, 1.0) * 5.0;
    let k = min(i32(floor(f)), 4);
    return pow(mix(s[k], s[k + 1], f - f32(k)) / 255.0, vec3<f32>(2.2));
}

// the colour of a compass bearing, degrees: the wheel at 55 % saturation and lightness
fn wheel(deg: f32) -> vec3<f32> {
    let k = (vec3<f32>(0.0, 8.0, 4.0) + deg / 30.0) % 12.0;
    let a = 0.55 * 0.45;
    return pow(vec3<f32>(0.55) - a * max(vec3<f32>(-1.0), min(min(k - 3.0, 9.0 - k), vec3<f32>(1.0))), vec3<f32>(2.2));
}

// slope of the bilinear patch over one cell: corner values a b / c d, f inside it
fn slope(a: f32, b: f32, c: f32, d: f32, f: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(mix(b - a, d - c, f.y), mix(c - a, d - b, f.x));
}

// The ground's gradient AT a node, in height steps per cell: central differences, one-sided at
// a tile's edge and beside NoData. Mixed between a cell's four corners it is continuous across
// cells, which the slope of one cell's own patch is not — a colour that means a slope must not
// show the lattice it was read from.
// `by` is the lattice's spacing in this tile's nodes: 1 for the tile's own level, 2 for the
// next level's (whose nodes are this one's even nodes), which a morphing patch is on its way to.
fn grad_at(n: vec2<i32>, layer: u32, by: i32) -> vec2<f32> {
    let c = f32(hq(n, layer));
    var l = f32(hq(n + vec2<i32>(-by, 0), layer));
    var r = f32(hq(n + vec2<i32>(by, 0), layer));
    var d = f32(hq(n + vec2<i32>(0, -by), layer));
    var u = f32(hq(n + vec2<i32>(0, by), layer));
    var span = vec2<f32>(2.0);
    if (n.x - by < 0 || l == 0.0) { l = c; span.x -= 1.0; }
    if (n.x + by > 256 || r == 0.0) { r = c; span.x -= 1.0; }
    if (n.y - by < 0 || d == 0.0) { d = c; span.y -= 1.0; }
    if (n.y + by > 256 || u == 0.0) { u = c; span.y -= 1.0; }
    return vec2<f32>(r - l, u - d) / (max(span, vec2<f32>(1.0)) * f32(by));
}

// that gradient at a point of the tile: mixed between the four nodes of the cell `n`, `f` inside it
fn grad_in(n: vec2<i32>, f: vec2<f32>, layer: u32, by: i32) -> vec2<f32> {
    return mix(mix(grad_at(n, layer, by), grad_at(n + vec2<i32>(by, 0), layer, by), f.x),
               mix(grad_at(n + vec2<i32>(0, by), layer, by), grad_at(n + vec2<i32>(by, by), layer, by), f.x), f.y);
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
    let ew = fwidth(i.elev);   // feet of height across a pixel: what a contour's width is measured in
    let dw = fwidth(i.down);   // and feet of a cut's depth across one: what a rule down its side is measured in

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

    let wear = i32(G.wear.x + 0.5);
    let fc = i.node - vec2<f32>(nb);
    var g = slope(f32(a), f32(b), f32(c), f32(d), fc) * (S.hq.y / cell);
    if (wear != 0) {
        // a reading of the ground's shape: its gradient, continuous from cell to cell
        g = grad_in(nb, fc, layer, 1) * (S.hq.y / cell);
    }
    if (i.morph > 0.002) {
        // the same slope on the next level's lattice (its nodes are this level's even nodes)
        let n2 = clamp((nb / 2) * 2, vec2<i32>(0), vec2<i32>(254));
        let a2 = hq(n2, layer);
        let b2 = hq(n2 + vec2<i32>(2, 0), layer);
        let c2 = hq(n2 + vec2<i32>(0, 2), layer);
        let d2 = hq(n2 + vec2<i32>(2, 2), layer);
        if (a2 != 0u && b2 != 0u && c2 != 0u && d2 != 0u) {
            var g2 = slope(f32(a2), f32(b2), f32(c2), f32(d2), (i.node - vec2<f32>(n2)) * 0.5) * (S.hq.y / (2.0 * cell));
            if (wear != 0) { g2 = grad_in(n2, (i.node - vec2<f32>(n2)) * 0.5, layer, 2) * (S.hq.y / cell); }
            g = mix(g, g2, i.morph);
        }
    }
    let n = normalize(vec3<f32>(-g * G.hq.w, 1.0));
    let amb = G.sun.w;
    let now = amb + (1.0 - amb) * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    let then = amb + (1.0 - amb) * max(dot(n, G.sun0.xyz), 0.0) / max(G.sun0.z, 0.15);

    // the photograph, through the page table
    var col = ramp(clamp((i.elev - 1320.0) / 900.0, 0.0, 1.0)) * now;
    // a colour that MEANS a value takes the relief lightly: level ground is exactly the legend's colour
    let shade = mix(1.0, clamp(now, 0.42, 1.28), 0.5);
    if (i.elev <= S.org.z) {
        col = water(i.world);
    } else if (wear == 1) {
        col = vec3<f32>(0.50, 0.50, 0.48) * min(now, 1.9);
    } else if (wear == 2) {
        col = scale(0, degrees(atan(length(g))) / 45.0) * shade;
    } else if (wear == 3) {
        // the way the ground falls: 0 north, 90 east. Ground within a degree of level has no facing worth
        // a colour (on a 1-ft survey it is the survey's own noise), and takes one by three degrees
        let facing = degrees(atan2(-g.x, -g.y));
        col = mix(vec3<f32>(0.22), wheel(facing + 360.0), smoothstep(0.0175, 0.052, length(g))) * shade;
    } else if (wear == 4) {
        col = scale(1, (i.elev - G.wear.z) / max(G.wear.w - G.wear.z, 1.0)) * shade;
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
    if (G.wear.y > 0.0 && i.elev > S.org.z) {
        // contours: a line where the height crosses a multiple of the interval, a pixel wide whatever
        // the slope, every fifth one heavier; they thin out where they would run together, and level
        // ground that happens to sit ON a multiple is not a line
        let iv = G.wear.y;
        let per = ew / iv;                                              // intervals crossed in a pixel
        let d1 = abs(fract(i.elev / iv + 0.5) - 0.5) / max(per, 1e-6);  // pixels to the nearest line
        let d5 = abs(fract(i.elev / (iv * 5.0) + 0.5) - 0.5) / max(per * 0.2, 1e-6);
        let real = smoothstep(0.0004, 0.002, per);
        let a1 = (1.0 - smoothstep(0.35, 1.05, d1)) * (1.0 - smoothstep(0.10, 0.30, per)) * 0.42;
        let a5 = (1.0 - smoothstep(0.75, 1.55, d5)) * (1.0 - smoothstep(0.50, 1.50, per)) * 0.72;
        var ink = vec3<f32>(0.035, 0.025, 0.015);
        if (wear == 0 && G.misc.w > 0.5) { ink = vec3<f32>(0.96, 0.86, 0.60); }   // on the photograph a light line reads; on a colour scale a dark one
        col = mix(col, ink, max(a1, a5) * real);
    }
    var cut = false;
    if (i.down > 0.02) {
        // lowered ground wears what is there: the model at this depth, or soil where the model does not reach
        cut = true;
        let full = max(select(max(i.elev - G.cut2.x, 0.0), G.cut2.x, G.cut2.y < 1.5), 0.02);
        let uvw = vec3<f32>((i.world.xy - G.vol.xy) / max(G.vol.zw - G.vol.xy, vec2<f32>(1.0)), i.down / max(G.cut2.z, 1.0));
        var m = vec4<f32>(0.0);
        if (uvw.x > 0.0 && uvw.y > 0.0 && uvw.x < 1.0 && uvw.y < 1.0 && uvw.z < 1.0) {
            m = textureSampleLevel(V, V_s, vec3<f32>(uvw.x, 1.0 - uvw.y, uvw.z), 0.0);
        }
        let soil = mix(vec3<f32>(0.205, 0.160, 0.115), vec3<f32>(0.080, 0.064, 0.050), clamp(i.down / 240.0, 0.0, 1.0));
        var body = soil;
        if (m.a > 0.004) { body = mix(soil, pow(m.rgb / m.a, vec3<f32>(2.2)), m.a); }
        // a side is a little darker than the floor, and ruled every 50 ft down, so the two read as two faces
        let side = 1.0 - smoothstep(0.93, 0.99, i.down / full);
        let per = max(dw, 1e-4);
        let rule = (1.0 - smoothstep(0.6, 1.6, abs(fract(i.down / 50.0 + 0.5) - 0.5) * 50.0 / per)) * side * (1.0 - smoothstep(4.0, 12.0, per));
        col = mix(body * mix(1.0, 0.80, side), vec3<f32>(0.0), rule * 0.45);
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
    // what is laid on the ground is not laid in the cut: there the distance is written below zero, which every
    // layer reads as "no ground here" — and a hole's column, which is seen through the ground, reads as ground
    // all the same: what a cut's floor hides of it is drawn over the floor
    if (cut) { o.depth = vec4<f32>(-o.depth.x, 0.0, 0.0, 1.0); }
    return o;
}
