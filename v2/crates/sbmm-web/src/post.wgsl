// The last pass: the scene, drawn to a picture of its own, on its way to the glass.
//
// EDGES. What stands against what is behind it — a hill against the sky, a tree
// against a hill, a roof — is drawn one sample a pixel and comes out in steps.
// They are smoothed here, and ONLY there: the pass finds an edge by the ground's
// distance (on one surface the inverse of distance changes evenly from pixel to
// pixel; across an edge it jumps), so the photograph, which is filtered
// already, and the linework, which softens its own edges, pass through exactly
// as they were drawn.
//
// THE VIEW AT REST is drawn again a few times, each time shifted by a part of a
// pixel, and the pictures are averaged (`gather`). A view being read — which is
// one at rest — is then as many samples a pixel as were drawn, at no cost to a
// moving one, and nothing is drawn once they are in.

struct Post {
    size: vec4<f32>,  // xy = the scene picture's size in pixels; zw = the part of it that was drawn (1 unless a slow machine is moving)
    how: vec4<f32>,   // x = 1 / samples gathered, this one included; y = 1 to smooth edges; z = 1 when the target takes display values as they are; w = dither, in display steps
}

@group(0) @binding(0) var<uniform> U: Post;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var D: texture_2d<f32>;       // feet along the view to what each pixel shows; its size is what counts
@group(0) @binding(4) var before: texture_2d<f32>;  // the average so far (or, for `show`, the average)

struct VOut {
    @builtin(position) pos: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var o: VOut;
    o.pos = vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.5, 1.0);
    return o;
}

fn inv(p: vec2<i32>, top: vec2<i32>) -> f32 {
    let d = abs(textureLoad(D, clamp(p, vec2<i32>(0), top), 0).r);
    if (d <= 0.0) { return 0.0; }
    return 1.0 / d;
}

fn at(uv: vec2<f32>) -> vec3<f32> {
    let half_px = 0.5 / U.size.xy;
    return textureSampleLevel(scene, smp, clamp(uv, half_px, U.size.zw - half_px), 0.0).rgb;
}

// brightness as the eye has it, whichever space the target samples in
fn luma(c: vec3<f32>) -> f32 {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    if (U.how.z > 0.5) { return l; }
    return sqrt(max(l, 0.0));
}

// The scene at a place of it (`uv`, of the whole picture), its silhouettes smoothed: the
// direction and length of the step the pixel is on are found from brightness along the edge,
// and the pixel is read that far across it (the method known as FXAA), by as much as the
// distances say there is an edge here at all.
fn smoothed(uv: vec2<f32>) -> vec3<f32> {
    let px = 1.0 / U.size.xy;
    let c = at(uv);
    if (U.how.y < 0.5) { return c; }
    let p = vec2<i32>(floor(uv * U.size.xy));
    let top = vec2<i32>(U.size.xy * U.size.zw) - vec2<i32>(1);
    let i0 = inv(p, top);
    let il = inv(p + vec2<i32>(-1, 0), top);
    let ir = inv(p + vec2<i32>(1, 0), top);
    let iu = inv(p + vec2<i32>(0, -1), top);
    let id = inv(p + vec2<i32>(0, 1), top);
    let near = max(max(i0, max(il, ir)), max(iu, id));
    if (near <= 0.0) { return c; }
    let bend = max(abs(il + ir - 2.0 * i0), abs(iu + id - 2.0 * i0)) / near;
    let here = smoothstep(0.006, 0.03, bend);
    if (here <= 0.0) { return c; }

    let m = luma(c);
    let n = luma(at(uv + vec2<f32>(0.0, -px.y)));
    let s = luma(at(uv + vec2<f32>(0.0, px.y)));
    let w = luma(at(uv + vec2<f32>(-px.x, 0.0)));
    let e = luma(at(uv + vec2<f32>(px.x, 0.0)));
    let hi = max(m, max(max(n, s), max(w, e)));
    let lo = min(m, min(min(n, s), min(w, e)));
    let range = hi - lo;
    if (range < max(0.02, hi * 0.06)) { return c; }
    let nw = luma(at(uv + vec2<f32>(-px.x, -px.y)));
    let ne = luma(at(uv + vec2<f32>(px.x, -px.y)));
    let sw = luma(at(uv + vec2<f32>(-px.x, px.y)));
    let se = luma(at(uv + vec2<f32>(px.x, px.y)));
    let horz = abs(nw + sw - 2.0 * w) + 2.0 * abs(n + s - 2.0 * m) + abs(ne + se - 2.0 * e);
    let vert = abs(nw + ne - 2.0 * n) + 2.0 * abs(w + e - 2.0 * m) + abs(sw + se - 2.0 * s);
    let level = horz >= vert;   // the edge runs level across the glass
    // across the edge: the side that differs more
    var a = w;
    var b = e;
    var across = vec2<f32>(px.x, 0.0);
    var along = vec2<f32>(0.0, px.y);
    if (level) { a = n; b = s; across = vec2<f32>(0.0, px.y); along = vec2<f32>(px.x, 0.0); }
    let ga = abs(a - m);
    let gb = abs(b - m);
    var mid = 0.5 * (b + m);
    if (ga >= gb) { across = -across; mid = 0.5 * (a + m); }
    let steep = max(ga, gb) * 0.25;
    // walk both ways along the boundary until it ends
    let base = uv + across * 0.5;
    var d0 = 0.0;
    var d1 = 0.0;
    var e0 = 0.0;
    var e1 = 0.0;
    var on0 = true;
    var on1 = true;
    for (var k = 0; k < 9; k++) {
        var hop = 1.0;
        if (k > 2) { hop = 2.0; }
        if (k > 5) { hop = 4.0; }
        if (on0) { d0 += hop; e0 = luma(at(base - along * d0)) - mid; on0 = abs(e0) < steep; }
        if (on1) { d1 += hop; e1 = luma(at(base + along * d1)) - mid; on1 = abs(e1) < steep; }
        if (!on0 && !on1) { break; }
    }
    var off = 0.0;
    let nearer0 = d0 < d1;
    var ended = e1;
    if (nearer0) { ended = e0; }
    if ((m - mid < 0.0) != (ended < 0.0)) { off = 0.5 - min(d0, d1) / max(d0 + d1, 1.0); }
    // a speck a pixel wide has no boundary to walk: it takes a little of what is round it
    let round = (2.0 * (n + s + e + w) + nw + ne + sw + se) / 12.0;
    let q = smoothstep(0.0, 1.0, clamp(abs(round - m) / range, 0.0, 1.0));
    off = max(off, q * q * 0.6);
    return mix(c, at(uv + across * off), here);
}

fn linear(c: vec3<f32>) -> vec3<f32> {
    if (U.how.z > 0.5) { return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2)); }
    return c;
}

// A sky is a long slow gradient and eight bits of it are stripes: half a display step of a fixed
// pattern of noise breaks them up. The pattern is the pixel's own, so a view at rest is the same
// picture every time it is drawn.
fn dithered(c: vec3<f32>, pos: vec2<f32>) -> vec3<f32> {
    let t = fract(52.9829189 * fract(dot(floor(pos), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    var o = c;
    if (U.how.z > 0.5) { return o + t * U.how.w / 255.0; }
    o = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)) + t * U.how.w / 255.0;
    return pow(max(o, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn place(pos: vec4<f32>) -> vec2<f32> {
    return pos.xy / U.size.xy * U.size.zw;
}

// one picture, straight to the glass
@fragment
fn finish(i: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(dithered(smoothed(place(i.pos)), i.pos.xy), 1.0);
}

// one picture more in the average, kept in light and not in display values
@fragment
fn gather(i: VOut) -> @location(0) vec4<f32> {
    let now = linear(smoothed(place(i.pos)));
    let was = textureLoad(before, vec2<i32>(i.pos.xy), 0).rgb;
    return vec4<f32>(mix(was, now, U.how.x), 1.0);
}

// the average, to the glass
@fragment
fn show(i: VOut) -> @location(0) vec4<f32> {
    var c = textureLoad(before, vec2<i32>(i.pos.xy), 0).rgb;
    if (U.how.z > 0.5) { c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)); }
    return vec4<f32>(dithered(c, i.pos.xy), 1.0);
}
