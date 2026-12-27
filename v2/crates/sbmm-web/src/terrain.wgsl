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
// `common.wgsl` is prepended (the frame's globals and the sky), `light.wgsl` and
// `source.wgsl` (this ground's own bindings, and its page table), `fabric.wgsl`, `roads.wgsl`.

// THE GROUND CUT OPEN. A model of what is under the ground (the TEM's resistivity, gridded) is
// kept as a block of colour: across it the plan, down it the depth below ground. Inside the cut's
// rectangle the survey's surface is lowered — by a depth, or to an elevation — and wears the
// block where it now is: the floor of the cut is the slice at that depth, and its sides, which
// are the cells that span the rectangle's edge, are the model down through the ground. Nothing
// is fetched or worked out to move the cut or deepen it: both are numbers in the frame's globals.
@group(2) @binding(0) var V: texture_3d<f32>;
@group(2) @binding(1) var V_s: sampler;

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

// Rain on water: rings going out from where drops fell, seen from near; from further off they are only its roughness.
fn drops(xy: vec2<f32>, px: f32) -> vec2<f32> {
    var s = vec2<f32>(0.0);
    let seen = 1.0 - smoothstep(0.03, 0.14, px);
    for (var k = 0; k < 3 && seen > 0.0; k++) {
        let g = xy / 1.3 + f32(k) * vec2<f32>(0.37, 0.71);
        let own = grain(floor(g) * 7.3 + f32(k) * 19.0);
        let t = G.rain.y * 1.3 + 3.0 * own.z + f32(k) * 0.33;
        let hit = fract(vec2<f32>(own.z * 91.7 + floor(t) * 0.618, own.x * 57.1 + floor(t) * 0.414));
        let to = (fract(g) - mix(vec2<f32>(0.3), vec2<f32>(0.7), hit)) * 1.3;
        let d = max(length(to), 0.001);
        let age = fract(t);
        let x = (d - age * 0.36) / 0.045;
        s += to / d * sin(x * 3.0) * exp(-x * x) * (1.0 - age) * (1.0 - age) * 0.55 * seen * step(hit.x, G.rain.x + 0.25);
    }
    return s;
}

// How a breath of wind tilts a water surface: a few trains of ripples, each left out where it is finer than a
// pixel (its light is then in the average). They run when moving water is asked for, and are still when not.
fn ripples(xy: vec2<f32>, px: f32) -> vec2<f32> {
    let t = max(G.solid.y, 0.0);
    var s = vec2<f32>(0.0);
    var len = 2.6;
    var a = 0.6;
    for (var k = 0; k < 6; k++) {
        let d = vec2<f32>(cos(a), sin(a));
        // (the feet a train is long wander, so that the lines of one do not run straight across a lake)
        let w = dot(xy, d) + 0.9 * len * sin(dot(xy, vec2<f32>(-d.y, d.x)) / (len * 2.7) + f32(k));
        let seen = 1.0 - smoothstep(0.18, 0.5, px / len);
        s += d * cos(6.2831853 * (w / len) - t * sqrt(200.0 / len)) * seen * 0.020;
        len *= 1.83;
        a += 2.1;
    }
    // the wind comes down on it in patches: ruffled here, all but still there, and they drift
    let paw = grain(xy / 210.0 - vec2<f32>(0.9, 0.44) * t * 0.012).z + 0.5 * grain(xy / 67.0 + 31.0 - vec2<f32>(0.9, 0.44) * t * 0.03).z;
    s *= mix(0.30, 1.65, smoothstep(-0.22, 0.30, paw));
    if (RAINS) {
        if (G.rain.x > 0.0) { s += drops(xy, px); }
    }
    return s;
}

// What of the site a ray off the water meets — a hill, or what stands on it — in the photograph's own colour: the ray is
// walked over the map of the survey's ground (and its trees), longer steps the further it has gone, and the step that
// ended under something is halved until it is found. a = 0: nothing, it goes on to the sky.
fn across(start: vec3<f32>, r: vec3<f32>) -> vec4<f32> {
    if (G.mir.z <= 0.0 || G.solid.x <= 0.0) { return vec4<f32>(0.0); }
    var t = 9.0;
    var clear = 0.0;
    var hit = vec2<f32>(0.0);
    var found = false;
    // how near the ray came to what it missed, as a share of how far it had gone: the edge of what is mirrored is as soft
    // as the water is rough
    var least = 1.0;
    var nearest = t;
    var by = vec2<f32>(0.0);
    // (the low bank a step from the water is not in it: it would be all there is along the whole shore)
    let bank = start.z / G.hq.w - 1700.0 + 3.0;
    for (var k = 0; k < 26; k++) {
        let p = start + r * t;
        let uv = (p.xy - G.mir.xy) * G.mir.zw;
        let z = p.z / G.hq.w - 1700.0;
        if (uv.x <= 0.0 || uv.y <= 0.0 || uv.x >= 1.0 || uv.y >= 1.0 || z > 700.0) { break; }
        hit = textureSampleLevel(M, L_s, uv, 0.0).rg;
        if (hit.y > bank) {
            if (z < hit.y) { found = true; break; }
            if ((z - hit.y) / t < least) { least = (z - hit.y) / t; nearest = t; by = hit; }
        }
        clear = t;
        t = t * 1.24 + 3.0;
    }
    let share = select(1.0 - smoothstep(0.0, 0.035, least), 1.0, found);
    if (share <= 0.0) { return vec4<f32>(0.0); }
    var over = t;
    if (!found) { over = nearest; hit = by; }
    for (var k = 0; k < 5 && found; k++) {
        let m = 0.5 * (clear + over);
        let p = start + r * m;
        let h = textureSampleLevel(M, L_s, (p.xy - G.mir.xy) * G.mir.zw, 0.0).rg;
        if (p.z / G.hq.w - 1700.0 < h.y) { over = m; hit = h; } else { clear = m; }
    }
    let p = start + r * over;
    let at = p.xy - S.org.xy;
    let e = page(at, clamp(3.0 - S.img.x, 0.0, S.img.y - 1.0));
    var c = vec3<f32>(0.10, 0.12, 0.05);
    if (e != 0u) {
        let uv = fract(at / (256.0 * exp2(S.img.x + f32(e >> 16u))));
        c = textureSampleLevel(P, P_s, vec2<f32>(uv.x, 1.0 - uv.y), i32((e & 0xffffu) - 1u), 0.0).rgb;
    }
    // the side of a tree that is mirrored is the side away from the sky
    let up = p.z / G.hq.w - 1700.0 - hit.x;
    c *= mix(0.80, 0.50, smoothstep(1.0, 5.0, up)) * (0.35 + 0.65 * clamp(G.sun.z * 3.0, 0.0, 1.0)) * hue(0.6);
    return vec4<f32>(mix(c, haze_to(p), 1.0 - exp(-over * 0.00006)), share);
}

// what comes off a water surface at a place: rgb = the sky in it and the sun's glint; a = how much of what is seen that is
fn mirror(world: vec3<f32>, px: f32, sunlit: f32) -> vec4<f32> {
    let v = normalize(world - G.eye.xyz);
    let n = normalize(vec3<f32>(-ripples(world.xy, px), 1.0));
    let up = max(-dot(v, n), 0.02);
    let fresnel = 0.02 + 0.98 * pow(1.0 - up, 5.0);
    var r = reflect(v, n);
    r.z = abs(r.z);
    let glint = pow(max(dot(r, G.heaven.xyz), 0.0), 420.0) * 3.0 * sunlit;
    var there = vec4<f32>(0.0);
    if (FINE) { there = across(world, normalize(r)); }
    return vec4<f32>(mix(sky(r) + vec3<f32>(1.0, 0.92, 0.78) * hue(1.0) * glint, there.rgb, there.a), fresnel);
}

// open water, whose bed is never seen: the sky off its surface, more of it the lower the eye
fn water(world: vec3<f32>, px: f32) -> vec3<f32> {
    // (towards the survey's edge, which on this side is the shore, the bottom comes up and the water is greener)
    let shoal = smoothstep(0.0, 1.0, covered(world.xy));
    let deep = mix(vec3<f32>(0.012, 0.070, 0.095), vec3<f32>(0.060, 0.120, 0.095), shoal) * (0.35 + 0.65 * clamp(G.sun.z * 3.0, 0.0, 1.0)) * hue(0.0);
    let m = mirror(world, px, 1.0);
    return mix(deep, m.rgb, m.a);
}

struct FOut {
    @location(0) color: vec4<f32>,
    // feet along the view to this point of ground: what the layers drawn afterwards find the ground by
    @location(1) depth: vec4<f32>,
}

// even noise, -0.5 to 0.5, one lump to a unit; and which way it rises
fn grain(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = speck(i);
    let b = speck(i + vec2<f32>(1.0, 0.0));
    let c = speck(i + vec2<f32>(0.0, 1.0));
    let d = speck(i + vec2<f32>(1.0, 1.0));
    return vec3<f32>(du * vec2<f32>(mix(b - a, d - c, u.y), mix(c - a, d - b, u.x)), mix(mix(a, b, u.x), mix(c, d, u.x), u.y) - 0.5);
}
fn speck(i: vec2<f32>) -> f32 {
    let p = fract((i % 512.0) * vec2<f32>(0.1031, 0.1030));
    let q = p + dot(p, p.yx + 33.33);
    return fract((q.x + q.y) * q.x * 7.13);
}

// THE NAP OF THE GROUND, as what the photograph is multiplied by: about 1, whatever the kind and however near, so that
// the ground is no lighter or darker for it. `texel` is the feet a pixel of the photograph is across, `px` one of the
// view's. What each kind is made of is in fabric.wgsl; a road has a look of its own (roads.wgsl).
fn nap(xy: vec2<f32>, px: f32, texel: f32, photo: vec3<f32>) -> f32 {
    // (the land cover is two feet a cell: the edge between two kinds wanders across it, and is not a staircase)
    let w = textureSampleLevel(X, X_s, xy / 17.0, HUMPS, 3.0).xy - 0.5;
    var k = kind(xy + w * 9.0);
    // (what was mapped as bare has grown over where the photograph is green)
    if ((k == WASTE || k == BARE) && green(photo) + w.x * 1.6 > 0.5) { k = GRASS; }
    return road_look(k, xy, px, texel, photo);
}

fn nap_of(k: u32, xy: vec2<f32>, px: f32, texel: f32) -> f32 {
    if (k <= 1u || k == ROOF) { return 1.0; }
    var fine = EARTH;
    var other = EARTH;
    var wide = HUMPS;
    var rough = 0.34;
    var toned = 0.75;
    var broad = 0.70;
    if (k == GRASS) { fine = LYING; other = LYING; wide = CLUMPS; rough = 0.24; toned = 0.95; broad = 0.38; }   // (clumps, and no more than that: any stronger and dry grass is a field of cobbles)
    else if (k == WOODS) { fine = LEAVES; other = LEAVES; wide = CLUMPS; rough = 0.24; toned = 1.0; broad = 0.40; }
    else if (k == WASTE) { other = ROCK; rough = 0.30; toned = 0.62; broad = 0.75; }
    else if (k == PAVED) { fine = TARMAC; other = TARMAC; rough = 0.16; toned = 0.8; broad = 0.12; }
    return shaded(made_of(fine, other, wide, xy, px, texel, rough, toned, broad));
}

// The photograph at a place, from one page of it. Read between its pixels evenly while it is being
// made smaller; where it is being made LARGER — the eye is nearer than the camera was — by the curve
// through four of them each way (Catmull-Rom), which keeps an edge an edge where the even way smears it.
fn picture(e: u32, at: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>) -> vec3<f32> {
    if (FINE) {
        if (G.img.w >= 1.5) { return finely(e, at, wdx, wdy); }
    }
    let uv = fract(at / (256.0 * exp2(S.img.x + f32(e >> 16u))));
    return textureSampleLevel(P, P_s, vec2<f32>(uv.x, 1.0 - uv.y), i32((e & 0xffffu) - 1u), 0.0).rgb;
}
fn finely(e: u32, at: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>) -> vec3<f32> {
    let psize = 256.0 * exp2(S.img.x + f32(e >> 16u));
    let uv = fract(at / psize);
    let pl = i32((e & 0xffffu) - 1u);
    let puv = vec2<f32>(uv.x, 1.0 - uv.y);
    let long = max(length(wdx), length(wdy)) * 256.0 / psize;   // the page's pixels across one of the view's
    if (long > 0.75) {
        return textureSampleGrad(P, P_s, puv, pl, vec2<f32>(wdx.x, -wdx.y) / psize, vec2<f32>(wdy.x, -wdy.y) / psize).rgb;
    }
    let p = puv * 256.0;
    let c = floor(p - 0.5) + 0.5;
    let f = p - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let t0 = (c - 1.0) / 256.0;
    let t12 = (c + w2 / w12) / 256.0;
    let t3 = (c + 2.0) / 256.0;
    // (five reads of the nine: the corners weigh next to nothing)
    var sum = textureSampleLevel(P, P_s, vec2<f32>(t12.x, t0.y), pl, 0.0).rgb * (w12.x * w0.y);
    sum += textureSampleLevel(P, P_s, vec2<f32>(t0.x, t12.y), pl, 0.0).rgb * (w0.x * w12.y);
    sum += textureSampleLevel(P, P_s, t12, pl, 0.0).rgb * (w12.x * w12.y);
    sum += textureSampleLevel(P, P_s, vec2<f32>(t3.x, t12.y), pl, 0.0).rgb * (w3.x * w12.y);
    sum += textureSampleLevel(P, P_s, vec2<f32>(t12.x, t3.y), pl, 0.0).rgb * (w12.x * w3.y);
    let all = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    let sharp = max(sum / all, vec3<f32>(0.0));
    return mix(sharp, textureSampleLevel(P, P_s, puv, pl, 0.0).rgb, smoothstep(0.5, 0.75, long));
}

// the ground in one of its readings: 1 relief, 2 slope, 3 the way it faces, 4 elevation
fn reading(wear: i32, g: vec2<f32>, now: f32, shade: f32, elev: f32) -> vec3<f32> {
    if (wear == 1) { return vec3<f32>(0.50, 0.50, 0.48) * min(now, 1.9); }
    if (wear == 2) { return scale(0, degrees(atan(length(g))) / 45.0) * shade; }
    if (wear == 3) {
        // the way the ground falls: 0 north, 90 east. Ground within a degree of level has no facing worth
        // a colour (on a 1-ft survey it is the survey's own noise), and takes one by three degrees
        let facing = degrees(atan2(-g.x, -g.y));
        return mix(vec3<f32>(0.22), wheel(facing + 360.0), smoothstep(0.0175, 0.052, length(g))) * shade;
    }
    return scale(1, (elev - G.wear.z) / max(G.wear.w - G.wear.z, 1.0)) * shade;
}

@fragment
fn fs(i: VOut) -> FOut {
    // screen-space derivatives first: nothing below may sit between them and a discard
    let wdx = dpdx(i.world.xy);
    let wdy = dpdy(i.world.xy);
    if (FINE) { SPAN_X = wdx; SPAN_Y = wdy; }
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
    // a reading of the ground's shape takes its gradient, continuous from cell to cell; and so does light, wherever a
    // cell is larger than a pixel (the country always: its cells are) or the lattice would be seen in it
    let even = wear != 0 || S.hq.w > 0.5 || ft_per_px < cell * 0.8;
    if (even) {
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
            if (even) { g2 = grad_in(n2, (i.node - vec2<f32>(n2)) * 0.5, layer, 2) * (S.hq.y / cell); }
            g = mix(g, g2, i.morph);
        }
    }
    let n = normalize(vec3<f32>(-g * G.hq.w, 1.0));
    let amb = G.sun.w;
    // the light now: less what the hills and what stands on the ground keep off it (none of that, with the
    // sun where the photograph has it: the photograph has its own shadows)
    let stands = light_at(i.world.xy);
    let sunlit = past_hills(stands, 0.0) * past_things(i.world, i.pos.xy);
    let now = amb * mix(1.0, stands.y, G.full.w) + (1.0 - amb) * sunlit * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    let day = hue(1.0 - amb * mix(1.0, stands.y, G.full.w) / max(now, 0.001));   // and its colour: white as photographed
    let then = amb + (1.0 - amb) * max(dot(n, G.sun0.xyz), 0.0) / max(G.sun0.z, 0.15);

    // the photograph, through the page table
    var col = ramp(clamp((i.elev - 1320.0) / 900.0, 0.0, 1.0)) * now * day;
    // a colour that MEANS a value takes the relief lightly: level ground is exactly the legend's colour
    let shade = mix(1.0, clamp(now, 0.42, 1.28), 0.5);
    if (i.elev <= S.org.z) {
        col = water(i.world, ft_per_px);
    } else if (wear != 0) {
        if (READS) { col = reading(wear, g, now, shade, i.elev); }
    } else if (G.misc.w > 0.5) {
        let at = i.world.xy - S.org.xy;
        // The level this pixel should be sampled at, and the page the table has for it: its own,
        // or — when that tile is not in memory — the nearest ancestor that is. An ancestor can be
        // many levels coarser. A pixel of ground seen at a low angle is long, and the level its
        // SHORT side calls for is often in memory when the one its long side calls for is not:
        // then that finer page is the better stand-in, unless it is so much finer it would sparkle.
        let want = max(log2(max(ft_per_px, 0.0001)) - S.img.x, 0.0);
        let li = min(floor(want), S.img.y - 1.0);
        // (on ground that is sampled right at its own length the next one down is as good a stand-in: li - 1)
        let ls = clamp(min(floor(log2(max(min(length(wdx), length(wdy)), 0.0001))) - S.img.x, li - 1.0), 0.0, S.img.y - 1.0);
        var e = page(at, li);
        if (ls < li && (e == 0u || f32(e >> 16u) > li)) {
            let finer = page(at, ls);
            if (finer != 0u && (e == 0u || finer >> 16u < e >> 16u) && li - f32(finer >> 16u) <= 3.0) { e = finer; }
        }
        if (e != 0u) {
            var photo = picture(e, at, wdx, wdy);
            // The level changes where a pixel has grown to the next one's: over the last third of the way there
            // the two are mixed, so no line runs across the ground where one picture gives way to the other. (A view
            // at rest, drawn many times over, reads the finer one all the way: it has the samples for it.)
            if (FINE) {
                let t = smoothstep(0.66, 1.0, want - li) * G.jit.w;
                if (t > 0.0 && G.img.w > 1.5 && f32(e >> 16u) <= li && li + 1.0 < S.img.y) {
                    let next = page(at, li + 1.0);
                    if (next != 0u) { photo = mix(photo, picture(next, at, wdx, wdy), t); }
                }
            }
            // an earlier photograph in its place, where one is shown (past.wgsl)
            if (YEARS) {
                if (O.how.x > 0.5) {
                    if (S.hq.w < 0.5) { photo = through_time(photo, at, wdx, wdy, ft_per_px, i.pos.x); } else { photo = beside_time(photo, i.pos.x); }
                }
            }
            // nearer than the photograph was taken from there is nothing more in it, and it reads as a blur: the grain
            // ground of that kind has is put back, in the sizes the photograph has no room for and no others
            if (FINE) {
                let texel = exp2(S.img.x + f32(e >> 16u));
                if (ft_per_px < texel * 0.8 && S.roads.w > 0.0 && G.solid.x > 0.0 && G.img.w > 1.5 && S.hq.w < 0.5) {
                    // (straight down it is a map, and the photograph is left as it is)
                    let n = mix(1.0, nap(i.world.xy, ft_per_px, texel, photo), G.solid.x * S.roads.w * (1.0 - old_here(i.pos.x)));
                    // what is in the light is a little warmer than what is in the shade of it
                    photo *= vec3<f32>(n + (n - 1.0) * 0.04, n, n - (n - 1.0) * 0.08);
                }
            }
            col = photo * mix(1.0, clamp(now / then, 0.22, 1.7), G.sun0.w) * day * mix(vec3<f32>(1.0), vec3<f32>(0.66, 0.68, 0.72), G.rain.z);   // (wet, it is darker)
        }
    }
    if (S.pool.z > 0.0 && wear == 0 && i.down <= 0.02) {
        // still water: the photograph is the record of what colour it is and stays under it; what it wants is the sky
        // in it. Its edge is where the ground rises through its level, whatever the outline it was mapped with
        let which = textureLoad(W, vec2<i32>(floor((i.world.xy - S.pool.xy) * S.pool.z + 0.5)), 0).r;
        if (which > 0u) {
            let level = S.pools[(which - 1u) / 4u][(which - 1u) % 4u];
            let ours = 1.0 - old_here(i.pos.x);   // (an earlier photograph has its own water)
            let wet = (1.0 - smoothstep(0.12, 0.45, i.elev - level)) * ours;
            // the ground a foot or so over it is damp, and darker for it
            col *= mix(1.0, 0.76, (1.0 - smoothstep(0.35, 1.7, i.elev - level)) * (1.0 - wet) * G.solid.x * ours);
            // water that has come up over ground the photograph has dry: the deeper, the less of the ground is seen and
            // the more of the water's own colour, which is what the photograph has in the middle of it
            let under = level - i.elev - 0.25;
            if (under > 0.0) {
                let mid2 = S.mids[(which - 1u) / 2u];
                let mid = select(mid2.xy, mid2.zw, ((which - 1u) & 1u) == 1u) - S.org.xy;
                let e = page(mid, clamp(4.0 - S.img.x, 0.0, S.img.y - 1.0));
                var own = vec3<f32>(0.030, 0.052, 0.045);
                if (e != 0u && G.misc.w > 0.5) {
                    let uv = fract(mid / (256.0 * exp2(S.img.x + f32(e >> 16u))));
                    own = textureSampleLevel(P, P_s, vec2<f32>(uv.x, 1.0 - uv.y), i32((e & 0xffffu) - 1u), 0.0).rgb;
                }
                own *= 0.35 + 0.65 * clamp(G.sun.z * 3.0, 0.0, 1.0);
                col = mix(col * mix(1.0, 0.72, smoothstep(0.0, 0.5, under)), own, 1.0 - exp(-under * 0.55));
            }
            if (wet > 0.0) {
                let m = mirror(i.world, ft_per_px, sunlit);
                col = mix(col, mix(col * 0.94, m.rgb, m.a), wet);
            }
        }
    }
    if (READS) {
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
    }
    var cut = false;
    if (CUTS) {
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
    }
    if (G.misc.z > 0.5) {
        let t = fract((f32(level) + i.morph) * 0.5);
        col = mix(col, vec3<f32>(t * 2.0, 0.4, 1.0 - t), 0.35);
    }
    // haze builds with distance BEYOND the target, so a plan view has none
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    var o: FOut;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    // what is laid on the ground is not laid in the cut: there the distance is written below zero, which every
    // layer reads as "no ground here" — and a hole's column, which is seen through the ground, reads as ground
    // all the same: what a cut's floor hides of it is drawn over the floor
    if (cut) { o.depth = vec4<f32>(-o.depth.x, 0.0, 0.0, 1.0); }
    return o;
}
