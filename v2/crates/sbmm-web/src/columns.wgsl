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
// beside it a pipe. It is shaded round — brightest where its side faces the
// eye — whatever the sun does: nothing down a hole is in sunlight. And it has
// a dark edge, a pixel of it: a coloured line is read over any ground only
// against an edge of its own.
//
// WHAT THE LABORATORY FOUND is the same column read as a metal (sbmm-core's
// metals.rs says how wide each stretch is, in what colour and in which way):
// a result is a solid stretch; a result over its level is broader and lit from
// within, with a glow round it (`halo_fs`: added to the view, over the ground
// and through it); a non-detect is thin and hollow — an outline round nothing.
//
// `common.wgsl` is prepended.

const EDGE_PX: f32 = 1.0;
const EDGE: vec3<f32> = vec3<f32>(0.010, 0.014, 0.018);
// how strongly the ghost is drawn just under the ground, and behind a great thickness of it
const GHOST: f32 = 0.72;
const GHOST_DEEP: f32 = 0.42;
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
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
    @location(3) vz: f32,   // feet along the view
    @location(4) rim: f32,  // how far out from the axis the colour reaches, of the way to the edge
    @location(5) @interpolate(flat) way: f32,  // 0 plain, 1 hollow, 2 lit from within
}

fn stand(p: vec3<f32>, n: vec3<f32>, at: vec4<f32>, wide: vec3<f32>, rgb: vec4<f32>) -> COut {
    // the point of the hole's axis this corner stands off from
    let axis = vec3<f32>(at.xy, (at.z - p.z * at.w) * G.hq.w);
    let c = G.view_proj * vec4<f32>(axis, 1.0);
    // feet across one CSS pixel there
    let ft = max(c.w, G.fog.y) * 2.0 * length(G.cam_u.xyz) / G.fog.w * G.misc.x;
    let r = max(MIN_FT * 0.5, MIN_PX * 0.5 * ft);
    // a collar: half its height either side of its depth, and thick enough to be seen from far
    var half = 0.0;
    if (wide.y > 0.0) { half = max(wide.y, r * 0.45); }
    // the dark edge round it: a pixel, and from beside it a share of its width (a prism's own corners take up some)
    let body = r * wide.x;
    let edge = max(EDGE_PX * ft, body * 0.09);
    let world = axis + vec3<f32>(p.xy * (body + edge), (1.0 - 2.0 * p.z) * half);
    var o: COut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.n = n;
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.rim = body / (body + edge);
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

// the colour of a point of a column: round, and hazed with distance like everything else
fn shade(i: COut) -> vec3<f32> {
    let n = normalize(i.n);
    let v = G.eye.xyz - i.world;
    // a side is as bright as it faces the eye across the hole, out to its dark edge; an end is an end
    var col = i.col * 0.9;
    if (abs(n.z) < 0.5) {
        let across = normalize(vec3<f32>(v.xy, 0.0) + vec3<f32>(1e-6, 0.0, 0.0));
        let facing = max(dot(n, across), 0.0);
        // how far from the axis this point is seen, 0 to 1 at the silhouette
        let s = sqrt(max(1.0 - facing * facing, 0.0));
        let inner = min(s / i.rim, 1.0);
        let round = sqrt(1.0 - inner * inner);
        var body = i.col * (0.5 + 0.5 * round);
        // hollow: its outline, round the dark inside of a tube
        if (i.way > 0.5 && i.way < 1.5) { body = mix(i.col * 0.95, EDGE * 2.5, smoothstep(0.35, 0.75, round)); }
        // lit from within: no side of it is in shade, and its middle is lighter than its colour
        if (i.way > 1.5) { body = i.col * (0.85 + 0.25 * round) + vec3<f32>(0.16) * round * round * round; }
        col = mix(body, EDGE, clamp((s - i.rim) / (1.0 - i.rim) * 3.0, 0.0, 1.0));
    }
    let far = max(length(v) - G.cam_f.w, 0.0);
    col = mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
    return col;
}

struct CFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a column is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: COut) -> CFrag {
    var o: CFrag;
    o.color = vec4<f32>(encode(shade(i)), 1.0);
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
    let a = G.solid.x * mix(mix(GHOST_DEEP, GHOST, near), mix(SEEN_DEEP, SEEN, near), U.how.x);
    return vec4<f32>(encode(shade(i)) * a, a);   // premultiplied
}

// The glow of a stretch over its level: light added round it, strongest at its side and nothing at its reach.
// What the ground hides of it comes through as the stretch itself does.
@fragment
fn halo_fs(i: COut) -> @location(0) vec4<f32> {
    let n = normalize(i.n);
    if (abs(n.z) > 0.5) { discard; }
    let v = G.eye.xyz - i.world;
    let across = normalize(vec3<f32>(v.xy, 0.0) + vec3<f32>(1e-6, 0.0, 0.0));
    let facing = max(dot(n, across), 0.0);
    let s = sqrt(max(1.0 - facing * facing, 0.0));
    // from the stretch's own side out to the glow's reach
    let out = clamp((s - 1.0 / HALO) / (1.0 - 1.0 / HALO), 0.0, 1.0);
    let g = (1.0 - out) * (1.0 - out) * 0.42;
    let ground = abs(textureLoad(D, vec2<i32>(i.pos.xy), 0).r);
    var a = G.solid.x;
    if (ground > 0.0 && i.vz > ground) { a *= mix(0.55, 0.95, U.how.x); }
    return vec4<f32>(encode(i.col) * g * a, 0.0);   // added: it takes nothing away
}
