// Vector layers on the ground: lines, polygon fills and point symbols.
//
// Nothing here follows the terrain vertex by vertex (sbmm-core/src/drape.rs
// explains the idea). A line segment is a BOX standing through the ground, a
// fill triangle a PRISM. A prism is rasterised as itself, back faces only (one
// fragment a pixel, eye inside or out). A box is rasterised as the screen
// rectangle that bounds it, laid along the line: two triangles in place of
// twelve, which is what makes forty thousand segments cheap. Neither is depth
// tested; each fragment looks up how deep the ground is at its pixel (the ground
// wrote that into a second target as it was drawn: a depth buffer cannot be
// read on every backend), turns that back into the point of ground the pixel
// shows, and asks its question
// of THAT point: how far is it from the segment, is it inside the triangle.
// So a line lies exactly on the ground at every level of detail, is hidden by
// a hill in front of it, and is the same width on screen at any distance.
//
// Widths and sizes are CSS pixels (`G.misc.x` device pixels each).
// `common.wgsl` is prepended.

const CLASSES: u32 = 16u;
const BEAD_PX: f32 = 45.0;   // pixels from one bead of moving water to the next

struct Style {
    stroke: array<vec4<f32>, 16>,   // line colour, straight alpha
    line: array<vec4<f32>, 16>,     // x = width; y = casing; z = dash; w = gap (0 = solid)
    fill: array<vec4<f32>, 16>,     // fill colour, straight alpha
    pcol: array<vec4<f32>, 16>,     // symbol colour
    pout: array<vec4<f32>, 16>,     // symbol outline
    pt: array<vec4<f32>, 16>,       // x = size across; y = shape
    opts: vec4<f32>,                // x = the layer's opacity; yzw = the colour its lines take over a design's surface (lines at levels of their own)
}

@group(0) @binding(1) var D: texture_2d<f32>;   // feet along the view to the ground at each pixel; 0 = sky
@group(0) @binding(2) var<uniform> S: Style;

// feet across one device pixel, per foot of depth
fn px_ft() -> f32 {
    return 2.0 * length(G.cam_u.xyz) / G.fog.w;
}

struct Ground {
    p: vec3<f32>,   // the point of ground this pixel shows, relative to the pack origin
    vz: f32,        // its depth along the view
    hit: bool,      // false over the sky
}

fn ground(frag: vec4<f32>, clip: vec4<f32>) -> Ground {
    var g: Ground;
    g.vz = found(textureLoad(D, there(frag.xy), 0).r);
    g.hit = g.vz > 0.0;
    let ndc = unshift(clip.xy / clip.w);
    g.p = G.eye.xyz + (G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y) * g.vz;
    return g;
}

// A feature's own colour. An instance's second id is its class in the low
// byte and, above it, a colour of the feature's own as 0xRRGGBB (sRGB) — 0
// for a feature drawn as its class is, which is every feature but the ones
// the user has made and given a colour. Answers the colour as the styles are
// (linear), with 1 beside it, or nothing with 0: `mix(class, own.rgb, own.a)`.
fn own_colour(word: u32) -> vec4<f32> {
    let t = word >> 8u;
    if (t == 0u) { return vec4<f32>(0.0); }
    let s = vec3<f32>(f32((t >> 16u) & 255u), f32((t >> 8u) & 255u), f32(t & 255u)) / 255.0;
    let lin = mix(s / 12.92, pow((s + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), step(vec3<f32>(0.04045), s));
    return vec4<f32>(lin, 1.0);
}

fn out(rgb: vec3<f32>, a: f32) -> vec4<f32> {
    let k = a * S.opts.x;
    return vec4<f32>(encode(rgb) * k, k);   // premultiplied
}

// ---- lines ------------------------------------------------------------------

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) clip: vec4<f32>,
    @location(1) @interpolate(flat) ab: vec4<f32>,
    @location(2) @interpolate(flat) info: vec3<f32>,   // x = feet along the run at a; y = class; z = the elevation it lies at, for a line that is not laid on the ground (0 = it is)
    @location(3) @interpolate(flat) own: vec4<f32>,    // the feature's own colour, if it has one (`own_colour`)
}

// The rectangle on screen that bounds a set of points and the edges between
// them, with its long side along `u` (a unit vector in pixels). What is behind
// the eye is cut off at the near plane first: an edge that crosses the plane
// contributes the point where it crosses, so a line running past the camera is
// bounded by what is in view.
struct Bound {
    lo: vec2<f32>,
    hi: vec2<f32>,
    any: bool,
}

fn pixels(clip: vec4<f32>) -> vec2<f32> {
    return clip.xy / clip.w * G.fog.zw * 0.5;
}

fn bound_px(b: Bound, p: vec2<f32>, u: vec2<f32>) -> Bound {
    let q = vec2<f32>(dot(p, u), dot(p, vec2<f32>(-u.y, u.x)));
    return Bound(min(b.lo, q), max(b.hi, q), true);
}

fn bound_point(b: Bound, clip: vec4<f32>, u: vec2<f32>) -> Bound {
    if (clip.w < G.fog.y) { return b; }
    return bound_px(b, pixels(clip), u);
}

fn bound_edge(b: Bound, p: vec4<f32>, q: vec4<f32>, u: vec2<f32>) -> Bound {
    if ((p.w >= G.fog.y) == (q.w >= G.fog.y)) { return b; }
    return bound_px(b, pixels(mix(p, q, (G.fog.y - p.w) / (q.w - p.w))), u);
}

@vertex
fn line_vs(@location(0) corner: vec2<f32>, @location(1) ab: vec4<f32>, @location(2) zr: vec4<f32>, @location(3) ids: vec2<u32>) -> LineOut {
    let c = min(ids.y & 255u, CLASSES - 1u);
    let half_px = (S.line[c].x * 0.5 + S.line[c].y + 1.0) * G.misc.x;
    // The ground under the segment is somewhere on the upright sheet between its
    // two ends, from the lowest ground to the highest: four corners. A pixel is
    // drawn if its ground point is within the line's half-width of the segment,
    // and that point is then within the same few PIXELS of the sheet on screen
    // (a pixel is as wide at the point as at the sheet beside it, to a part in
    // a hundred). So the sheet is bounded on screen and the bound is widened by
    // the half-width in pixels: no box, and no corner that is not needed.
    var cs: array<vec4<f32>, 4>;
    for (var e = 0; e < 2; e++) {
        let end = mix(ab.xy, ab.zw, f32(e));
        cs[e * 2] = G.view_proj * vec4<f32>(end, zr.x * G.hq.w, 1.0);
        cs[e * 2 + 1] = G.view_proj * vec4<f32>(end, zr.y * G.hq.w, 1.0);
    }
    // the line's own direction on screen, between the middles of the sheet's two ends
    var m0 = (cs[0] + cs[1]) * 0.5;
    var m1 = (cs[2] + cs[3]) * 0.5;
    if (m0.w < G.fog.y && m1.w >= G.fog.y) { m0 = mix(m0, m1, (G.fog.y - m0.w) / (m1.w - m0.w)); }
    if (m1.w < G.fog.y && m0.w >= G.fog.y) { m1 = mix(m1, m0, (G.fog.y - m1.w) / (m0.w - m1.w)); }
    var u = vec2<f32>(1.0, 0.0);
    if (m0.w >= G.fog.y && m1.w >= G.fog.y) {
        let along = pixels(m1) - pixels(m0);
        if (dot(along, along) > 1e-6) { u = normalize(along); }
    }
    var b = Bound(vec2<f32>(1e9), vec2<f32>(-1e9), false);
    for (var k = 0; k < 4; k++) {
        b = bound_point(b, cs[k], u);
    }
    b = bound_edge(b, cs[0], cs[1], u);
    b = bound_edge(b, cs[2], cs[3], u);
    b = bound_edge(b, cs[0], cs[2], u);
    b = bound_edge(b, cs[1], cs[3], u);
    // (`half_px` already holds a pixel for the soft edge)
    let pad = half_px * 1.05 + 0.5;
    b.lo -= vec2<f32>(pad);
    b.hi += vec2<f32>(pad);
    // a line that grazes the eye can be bounded far beyond the view: keep the rectangle a sane size
    let reach = length(G.fog.zw) * 2.0;
    b.lo = max(b.lo, vec2<f32>(-reach));
    b.hi = min(b.hi, vec2<f32>(reach));
    let q = mix(b.lo, b.hi, corner * 0.5 + 0.5);
    let px = u * q.x + vec2<f32>(-u.y, u.x) * q.y;
    var o: LineOut;
    o.pos = vec4<f32>(px / (G.fog.zw * 0.5), 0.5, 1.0);
    // wholly behind the eye, or with no ground under it (an empty range of heights): not drawn
    if (!b.any || zr.x > zr.y) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    o.clip = o.pos;
    o.ab = ab;
    o.info = vec3<f32>(zr.z, f32(c), zr.w);
    o.own = own_colour(ids.y);
    return o;
}

// The point of the level plane at elevation `z` that a pixel looks at. It is hidden where something drawn stands
// before it — the ground, or what stands on it, which wrote how far it is (below zero, but there) — by more than the
// little a surface and a contour of it can differ by.
fn at_level(frag: vec4<f32>, clip: vec4<f32>, z: f32) -> Ground {
    var g: Ground;
    let ndc = unshift(clip.xy / clip.w);
    let ray = G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y;
    g.vz = (z * G.hq.w - G.eye.z) / select(ray.z, -1e-6, abs(ray.z) < 1e-6);
    let seen = abs(found(textureLoad(D, there(frag.xy), 0).r));
    let before = (g.vz - seen) * abs(ray.z);   // feet of height by which what is seen there stands over the plane
    g.hit = g.vz > 0.0 && (seen <= 0.0 || (before < 1.6 * G.hq.w && g.vz - seen < 80.0));
    g.p = G.eye.xyz + ray * g.vz;
    return g;
}

@fragment
fn line_fs(i: LineOut) -> @location(0) vec4<f32> {
    var g: Ground;
    if (i.info.z != 0.0) { g = at_level(i.pos, i.clip, i.info.z); } else { g = ground(i.pos, i.clip); }
    if (!g.hit) { discard; }
    let c = u32(i.info.y);
    let w = S.line[c] * G.misc.x;
    let pa = g.p.xy - i.ab.xy;
    let d = i.ab.zw - i.ab.xy;
    let t = clamp(dot(pa, d) / max(dot(d, d), 1e-8), 0.0, 1.0);
    let ftpp = g.vz * px_ft();
    let dpx = length(pa - d * t) / ftpp;
    var core = clamp(w.x * 0.5 - dpx + 0.5, 0.0, 1.0);
    let cased = clamp(w.x * 0.5 + w.y - dpx + 0.5, 0.0, 1.0);
    // sized on screen, at the nearest power of two of the scale, so a pattern does not crawl as the view moves
    let scale = exp2(round(log2(ftpp)));
    let s = i.info.x + dot(pa, d) / max(length(d), 1e-4);
    // water moving: the line's pattern runs the way its points run, so many pixels a second (G.solid.y is the clock, under 0 when nothing animates)
    var run = 0.0;
    if (S.pt[c].z > 0.0 && G.solid.y >= 0.0) { run = G.solid.y * S.pt[c].z; }
    var col = S.stroke[c];
    // (a line at a level of its own, where it crosses a design's surface: that pixel is the surface's, and says so)
    if (i.info.z != 0.0 && found(textureLoad(D, there(i.pos.xy), 0).r) < 0.0) { col = vec4<f32>(S.opts.yzw, col.a); }
    col = vec4<f32>(mix(col.rgb, i.own.rgb, i.own.a), col.a);
    if (w.z > 0.0) {
        let period = (w.z + w.w) * scale;
        core *= clamp((w.z * scale - fract((s / scale - run) / (w.z + w.w)) * period) / ftpp + 0.5, 0.0, 1.0);
    } else if (run > 0.0) {
        // a solid line carries beads of light: each a bright head with the light falling away behind it
        let u = fract((s / scale - run) / BEAD_PX);
        let head = smoothstep(0.55, 0.93, u) * (1.0 - smoothstep(0.93, 1.0, u));
        col = vec4<f32>(mix(col.rgb, vec3<f32>(1.0), head * head * 0.75), col.a);
        core = max(core, clamp(w.x * 0.5 + head * 0.7 - dpx + 0.5, 0.0, 1.0) * step(dpx, w.x * 0.5 + w.y));
    }
    let a = core * col.a;
    let edge = (cased - core) * 0.62 * col.a;   // the dark casing outside the line
    let k = (a + edge * (1.0 - a)) * S.opts.x;
    if (k < 0.004) { discard; }
    return vec4<f32>(encode(col.rgb) * a * S.opts.x, k);
}

// ---- fills ------------------------------------------------------------------

struct FillOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) clip: vec4<f32>,
    @location(1) @interpolate(flat) p01: vec4<f32>,
    @location(2) @interpolate(flat) p2c: vec4<f32>,   // xy = third corner; z = class
    @location(3) @interpolate(flat) own: vec4<f32>,   // the feature's own colour, if it has one
}

@vertex
fn fill_vs(@location(0) corner: vec2<f32>, @location(1) p01: vec4<f32>, @location(2) p2z: vec4<f32>, @location(3) ids: vec2<u32>) -> FillOut {
    var xy = p01.xy;
    if (corner.x > 0.5) { xy = p01.zw; }
    if (corner.x > 1.5) { xy = p2z.xy; }
    var o: FillOut;
    o.pos = G.view_proj * vec4<f32>(xy, mix(p2z.z, p2z.w, corner.y) * G.hq.w, 1.0);
    if (p2z.z > p2z.w) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }   // no ground under it
    o.clip = o.pos;
    o.p01 = p01;
    o.p2c = vec4<f32>(p2z.xy, f32(min(ids.y & 255u, CLASSES - 1u)), 0.0);
    o.own = own_colour(ids.y);
    return o;
}

// Is p on the inner side of the edge a -> b of a counter-clockwise triangle?
// The edge function is evaluated the same way round whichever triangle asks,
// so the two triangles that share an edge can never both claim a pixel on it,
// nor both refuse it: a translucent fill has no seams and no doubled lines.
fn inside_edge(a: vec2<f32>, b: vec2<f32>, p: vec2<f32>) -> bool {
    let flip = a.x > b.x || (a.x == b.x && a.y > b.y);
    var lo = a;
    var hi = b;
    if (flip) { lo = b; hi = a; }
    let v = (hi.x - lo.x) * (p.y - lo.y) - (hi.y - lo.y) * (p.x - lo.x);
    if (flip) { return v < 0.0; }
    return v >= 0.0;
}

@fragment
fn fill_fs(i: FillOut) -> @location(0) vec4<f32> {
    let g = ground(i.pos, i.clip);
    if (!g.hit) { discard; }
    let p = g.p.xy;
    if (!(inside_edge(i.p01.xy, i.p01.zw, p) && inside_edge(i.p01.zw, i.p2c.xy, p) && inside_edge(i.p2c.xy, i.p01.xy, p))) { discard; }
    let col = S.fill[u32(i.p2c.z)];
    return out(mix(col.rgb, i.own.rgb, i.own.a), col.a);
}

// ---- points -----------------------------------------------------------------

struct PointOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,                          // pixels from the symbol's centre
    @location(1) @interpolate(flat) info: vec3<f32>,     // x = class; y = depth of the point; z = feet per pixel there
    @location(2) @interpolate(flat) own: vec4<f32>,      // the feature's own colour, if it has one
}

@vertex
fn point_vs(@location(0) corner: vec2<f32>, @location(1) at: vec4<f32>, @location(2) ids: vec2<u32>) -> PointOut {
    let c = min(ids.y & 255u, CLASSES - 1u);
    let world = vec3<f32>(at.xy, at.z * G.hq.w);
    let centre = G.view_proj * vec4<f32>(world, 1.0);
    let half = (S.pt[c].x * 0.5 + 3.0) * G.misc.x;   // room for the halo
    var o: PointOut;
    o.pos = centre + vec4<f32>(corner * half * 2.0 / G.fog.zw * centre.w, 0.0, 0.0);
    // no ground under it, or a class with no symbol (a place that is only a name): not drawn
    if (at.z < -1.0e8 || S.pt[c].x <= 0.0) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    o.uv = vec2<f32>(corner.x, -corner.y) * half;
    let vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.info = vec3<f32>(f32(c), vz, vz * px_ft());
    o.own = own_colour(ids.y);
    return o;
}

fn sd_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
}

// signed distance to the symbol's outline, pixels; negative inside
fn symbol(shape: u32, p: vec2<f32>, r: f32) -> f32 {
    switch shape {
        case 1u { return sd_box(p, vec2<f32>(r * 0.86)); }                                       // square
        case 2u { let q = vec2<f32>(abs(p.x), p.y + r * 0.25); return max(q.x * 0.866 + q.y * 0.5, -q.y) - r * 0.55; }   // triangle
        case 3u { return (abs(p.x) + abs(p.y)) * 0.7071 - r * 0.74; }                            // diamond
        case 4u { return min(sd_box(p, vec2<f32>(r, r * 0.26)), sd_box(p, vec2<f32>(r * 0.26, r))); }   // cross
        case 5u { return abs(length(p) - r * 0.78) - r * 0.22; }                                 // ring
        default { return length(p) - r; }                                                        // circle, well, boring
    }
}

@fragment
fn point_fs(i: PointOut) -> @location(0) vec4<f32> {
    // hidden where the ground in front of the point is nearer than the point, with room
    // for the symbol itself: its lower half is always "behind" the ground it stands on
    var terrain = found(textureLoad(D, there(i.pos.xy), 0).r);
    if (terrain <= 0.0) { terrain = 1e30; }   // the sky hides nothing
    let c = u32(i.info.x);
    let size = S.pt[c].x * G.misc.x;
    if (terrain < i.info.y * 0.985 - size * 3.0 * i.info.z - 6.0) { discard; }

    let shape = u32(S.pt[c].y);
    let r = size * 0.5;
    var d = symbol(shape, i.uv, r);
    var fill = S.pcol[c];
    fill = vec4<f32>(mix(fill.rgb, i.own.rgb, i.own.a), fill.a);
    let line = S.pout[c];
    let lw = 1.3 * G.misc.x;
    var inner = clamp(-d - lw + 0.5, 0.0, 1.0);     // inside the outline
    if (shape == 6u) {
        // a well: a circle with two opposite quarters filled
        if (i.uv.x * i.uv.y > 0.0) { fill = vec4<f32>(fill.rgb, 0.0); }
    } else if (shape == 7u) {
        // a boring: a crossed square
        d = sd_box(i.uv, vec2<f32>(r * 0.86));
        inner = clamp(-d - lw + 0.5, 0.0, 1.0) * (1.0 - clamp(lw * 0.6 - min(abs(i.uv.x), abs(i.uv.y)) + 0.5, 0.0, 1.0));
        fill = vec4<f32>(fill.rgb, 0.0);
    }
    let body = clamp(-d + 0.5, 0.0, 1.0);           // the whole symbol
    let halo = clamp(-d + 2.0 * G.misc.x + 0.5, 0.0, 1.0);
    // dark halo, then the outline, then the fill
    let a_fill = inner * fill.a;
    let a_line = (body - inner) * line.a;
    let a_halo = (halo - body) * 0.55 + (inner * (1.0 - fill.a)) * 0.28;
    let rgb = fill.rgb * a_fill + line.rgb * a_line;
    let a = clamp(a_fill + a_line + a_halo, 0.0, 1.0) * S.opts.x;
    if (a < 0.004) { discard; }
    let lit = rgb / max(a_fill + a_line, 1e-4);
    return vec4<f32>(encode(lit) * (a_fill + a_line) * S.opts.x, a);
}
