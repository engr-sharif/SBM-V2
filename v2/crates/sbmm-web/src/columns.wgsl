// Holes in the ground, standing in it: a column down each boring, test pit and
// well, a prism a band of what was found down it (sbmm-core/src/columns.rs has
// the shape, the bands and their colours).
//
// A column is a real solid, drawn twice.
//
// SOLID, with the ground, against its depth: the ground hides it — so it is
// seen exactly where the ground is cut open, standing in the cut.
//
// And as a GHOST, over the ground, where the ground hides it: the same prism
// drawn faintly with the layers, which asks of each pixel how far the ground
// is there (the ground wrote that down as it was drawn) and draws only what
// lies behind it. So a hole is seen through the ground it is in, like an
// X-ray — and through a tree or a roof in front of it, which write how far
// they are below zero (not ground, but something there) — and not through a
// standing section, whose drawing is not to be drawn over, nor over a
// column's own solid part: those write "nothing here", so no pixel of a
// column is drawn twice. Straight down, a hole is a dot under its own symbol:
// the ghost comes in as the view tilts, as the trees do.
//
// It is never thinner than MIN_FT across on the ground nor MIN_PX across on
// the screen (sbmm-core's two numbers: the engine writes them in before this
// text): each ring of the prism is as wide as the wider of the two is where
// that ring is, so from far a column is a line of an even width and from
// beside it a pipe. It is truly round (round.wgsl), and lit by a lamp of its
// own whatever the sun does: nothing down a hole is in sunlight. And it has a
// dark edge, a pixel of it: a coloured line is read over any ground only
// against an edge of its own.
//
// Near enough to be a thing and not a line, it is what came out of the hole:
// waste is speckled, native soil lies in laminae and rock in beds with joints,
// quietly, over the class's own colour; and where one ends and the next begins
// is a hair of dark, at the logged depth. What tells the class to this shader
// is the fourth number of a stretch's colour (columns.rs).
//
// WHAT THE LABORATORY FOUND is the same column read as a metal (sbmm-core's
// metals.rs says how wide each stretch is, in what colour and in which way):
// a result is a solid stretch; a result over its level is broader and lit from
// within, with a glow round it (`halo_fs`: added to the view, over the ground
// and through it); a non-detect is thin and hollow — an outline round nothing.
//
// `common.wgsl` and `round.wgsl` are prepended.

const EDGE_PX: f32 = 1.0;
// how strongly the ghost is drawn just under the ground, and behind a great thickness of it
const GHOST: f32 = 0.90;
const GHOST_DEEP: f32 = 0.55;
// and with the ground seen through (underground.rs), where what is in it is what is being looked at
const SEEN: f32 = 0.96;
const SEEN_DEEP: f32 = 0.80;
// how far out from its axis a glow reaches, times the stretch's own width
const HALO: f32 = 2.6;

struct Under {
    how: vec4<f32>,   // x = how much of the ground is let through, 0 to 1; y = how much of the surface under it is drawn
}
@group(0) @binding(2) var<uniform> U: Under;

@group(0) @binding(1) var D: texture_2d<f32>;   // feet along the view to the ground at each pixel; 0 = nothing; under 0 = something that is not ground to lay a layer on (a cut, a tree, a roof)

struct COut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) end: f32,  // 1 on the top of a stretch, -1 on its foot, 0 on its side
    @location(2) col: vec3<f32>,
    @location(3) vz: f32,   // feet along the view
    @location(4) wide: vec3<f32>,  // the radius out to where the colour reaches and out to the edge, and the feet across a CSS pixel, there
    @location(5) down: vec2<f32>,  // feet down the hole from the top of the stretch and up from its foot, unstretched
    @location(6) @interpolate(flat) axis: vec4<f32>,  // its axis on the plan; the elevation of the top; what it is made of (0 nothing said, 1 waste, 2 native, 3 rock)
    @location(7) @interpolate(flat) way: f32,  // 0 plain, 1 hollow, 2 lit from within
}

fn stand(p: vec3<f32>, n: vec3<f32>, at: vec4<f32>, wide: vec3<f32>, rgb: vec4<f32>) -> COut {
    // the point of the hole's axis this corner stands off from
    let axis = vec3<f32>(at.xy, (at.z - p.z * at.w) * G.hq.w);
    let c = G.view_proj * vec4<f32>(axis, 1.0);
    // feet across one CSS pixel there
    let ft = max(c.w, G.fog.y) * 2.0 * length(G.cam_u.xyz) / G.fog.w * G.misc.x;
    let r = max(MIN_FT * 0.5, MIN_PX * 0.5 * ft);
    // a collar: half its height either side of its depth, and thick enough to be seen from far: a disc, not a drum
    var half = 0.0;
    if (wide.y > 0.0) { half = max(wide.y * 0.7, max(r * 0.13, 0.85 * ft)); }
    // the dark edge round it: a pixel, and from beside it a hair of its width
    let body = r * wide.x;
    let full = body + max(EDGE_PX * ft, body * 0.035);
    let world = axis + vec3<f32>(p.xy * full * HULL, (1.0 - 2.0 * p.z) * half);
    var o: COut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.end = n.z;
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.wide = vec3<f32>(body, full, ft);
    o.down = vec2<f32>(p.z, 1.0 - p.z) * at.w;
    o.axis = vec4<f32>(at.xy, at.z, select(0.0, round(rgb.a * 255.0) - 250.0, wide.y == 0.0 && rgb.a < 0.995));
    o.way = wide.z;
    return o;
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>,
      @location(2) at: vec4<f32>, @location(3) wide: vec3<f32>, @location(4) rgb: vec4<f32>) -> COut {
    return stand(p, n, at, wide, rgb);
}

// the same prism, as far out as its glow reaches
@vertex
fn halo_vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>,
      @location(2) at: vec4<f32>, @location(3) wide: vec3<f32>, @location(4) rgb: vec4<f32>) -> COut {
    return stand(p, n, at, vec3<f32>(wide.x * HALO, wide.y, wide.z), rgb);
}

// What a stretch is made of, as light and dark on its own colour: drawn only where a pixel is fine enough to have it.
fn made(what: f32, turn: f32, depth: f32, ft: f32) -> f32 {
    let near = 1.0 - smoothstep(0.05, 0.17, ft);
    if (near <= 0.0 || what < 0.5) { return 1.0; }
    let about = turn / 6.2831853;
    var k = 1.0;
    if (what < 1.5) {
        // waste: grains of two sizes, some lighter and some darker than what they lie in
        for (var i = 0; i < 2; i++) {
            let fine = select(1.0, 0.45, i == 1);
            let p = vec2<f32>(about * round(30.0 * fine), depth * 4.0 * fine);
            let cell = floor(p);
            let h = hash2(cell + vec2<f32>(f32(i) * 17.0, 3.0));
            let q = fract(p) - 0.5 - (vec2<f32>(hash2(cell + 5.0), hash2(cell + 9.0)) - 0.5) * 0.5;
            k *= 1.0 + (1.0 - smoothstep(0.12, 0.30, length(q))) * select(-0.34, 0.30, h > 0.62) * step(0.35, h);
        }
    } else if (what < 2.5) {
        // native soil: laminae, each its own thickness and shade, not quite level
        let d = depth + 0.05 * sin(turn * 2.0 + depth * 1.7);
        let a = hash2(vec2<f32>(floor(d * 2.6), 1.0)); let b = hash2(vec2<f32>(floor(d * 7.0), 2.0));
        k = 1.0 + (a - 0.5) * 0.20 + (b - 0.5) * 0.16;
    } else {
        // rock: beds, and the joints across them, set over from one bed to the next
        let bed = depth / 1.5;
        let row = floor(bed);
        let line = abs(fract(bed) - 0.5) * 2.0;
        let joint = abs(fract(about * 5.0 + hash2(vec2<f32>(row, 4.0))) - 0.5) * 2.0;
        k = 1.0 + (hash2(vec2<f32>(row, 6.0)) - 0.5) * 0.14;
        k *= 1.0 - 0.42 * max(smoothstep(0.90, 0.97, line), smoothstep(0.95, 0.985, joint));
    }
    return mix(1.0, k, near);
}

// The colour of a point of a column, and how much of the pixel is the column's.
fn shade(i: COut) -> vec4<f32> {
    let o = round_at(i.world, i.axis.xy, i.wide.y, i.end);
    let rim = i.wide.x / i.wide.y;
    let s = abs(o.s);
    var body = i.col;
    // where on the stretch this is: the prism's own depth, put right for the round
    let up = o.z / G.hq.w;
    let depth = i.axis.z - (i.world.z / G.hq.w + up);
    if (abs(i.end) < 0.5) {
        body *= made(i.axis.w, o.turn, depth, i.wide.z);
        // where this stretch ends and the next begins: a hair of dark at the depth it was logged
        if (i.axis.w > 0.5) { body *= 1.0 - 0.5 * (1.0 - smoothstep(0.4, 1.3, min(i.down.x - up, i.down.y + up) * G.hq.w / i.wide.z)); }
        // hollow: its outline, round the dark inside of a tube
        if (i.way > 0.5 && i.way < 1.5) { body = mix(EDGE * 2.5, i.col, smoothstep(0.62, 0.92, s / rim)); }
    }
    var col = body * o.lit + vec3<f32>(o.glint * 0.20);
    // lit from within: no side of it is in shade, and its middle is lighter than its colour
    if (i.way > 1.5) { let c = sqrt(max(1.0 - s * s, 0.0)); col = i.col * (0.85 + 0.25 * c) + vec3<f32>(0.16) * c * c * c; }
    let px = i.wide.z / i.wide.y;
    col = mix(col, EDGE, smoothstep(rim - 0.5 * px, rim + 0.5 * px, s));
    let far = max(length(G.eye.xyz - i.world) - G.cam_f.w, 0.0);
    return vec4<f32>(mix(col, haze_to(i.world), veil(i.world, far)), 1.0 - smoothstep(1.0 - 0.5 * px, 1.0 + 0.5 * px, s));
}

struct CFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a column is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: COut) -> CFrag {
    var o: CFrag;
    let c = shade(i);
    if (c.a < 0.5) { discard; }
    o.color = vec4<f32>(encode(c.rgb), 0.0);   // (and so nothing to follow it by: post.wgsl)
    o.depth = vec4<f32>(0.0);
    return o;
}

@fragment
fn ghost_fs(i: COut) -> @location(0) vec4<f32> {
    let ground = abs(textureLoad(D, vec2<i32>(i.pos.xy), 0).r);
    // only behind something: over the sky, a standing section or a column's own solid part there is nothing to be behind
    if (ground <= 0.0 || i.vz <= ground * 1.0004 + 0.05) { discard; }
    // faint, and fainter behind a hill than just under the surface
    let near = exp((ground - i.vz) / 250.0);
    let c = shade(i);
    let a = c.a * G.solid.x * mix(mix(GHOST_DEEP, GHOST, near), mix(SEEN_DEEP, SEEN, near), U.how.x);
    return vec4<f32>(encode(c.rgb) * a, a);   // premultiplied
}

// The glow of a stretch over its level: light added round it, strongest at its side and nothing at its reach.
// What the ground hides of it comes through as the stretch itself does.
@fragment
fn halo_fs(i: COut) -> @location(0) vec4<f32> {
    if (abs(i.end) > 0.5) { discard; }
    let s = abs(round_at(i.world, i.axis.xy, i.wide.y, 0.0).s);
    // from the stretch's own side out to the glow's reach
    let out = clamp((s - 1.0 / HALO) / (1.0 - 1.0 / HALO), 0.0, 1.0);
    let g = (1.0 - out) * (1.0 - out) * 0.42;
    let ground = abs(textureLoad(D, vec2<i32>(i.pos.xy), 0).r);
    var a = G.solid.x;
    if (ground > 0.0 && i.vz > ground) { a *= mix(0.55, 0.95, U.how.x); }
    return vec4<f32>(encode(i.col) * g * a, 0.0);   // added: it takes nothing away
}
