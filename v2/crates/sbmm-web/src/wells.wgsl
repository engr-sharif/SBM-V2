// Monitoring wells standing in the ground, with the water that is in them
// (sbmm-core/src/wells.rs has what a well is made of and its colours).
//
// Drawn as the holes' columns are (`columns.wgsl` says why): SOLID with the
// ground, against its depth, where the ground is cut open or the pipe stands
// over it; and as a GHOST over the ground, where the ground hides it. What
// differs is what a well is. Its screen has its slots — a rule every so many
// feet, spaced so that they are seen as slots from wherever it is looked at —
// and the water's level is marked by a triangle on its point, which is the
// draughtsman's sign for one, turned round the pipe.
//
// `common.wgsl` is prepended, and the two least widths (`MIN_FT`, `MIN_PX`).

const EDGE: vec3<f32> = vec3<f32>(0.010, 0.014, 0.018);
const GHOST: f32 = 0.95;
const GHOST_DEEP: f32 = 0.72;

@group(0) @binding(1) var D: texture_2d<f32>;

struct COut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
    @location(3) vz: f32,    // feet along the view
    @location(4) rim: f32,
    @location(5) z: f32,     // the elevation, unstretched
    @location(6) what: f32,  // casing, screen, mark, cap
    @location(7) ft: f32,    // feet across a CSS pixel there
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>,
      @location(2) at: vec4<f32>, @location(3) wide: vec3<f32>, @location(4) rgb: vec4<f32>) -> COut {
    let elev = at.z - p.z * at.w;
    let axis = vec3<f32>(at.xy, elev * G.hq.w);
    let c = G.view_proj * vec4<f32>(axis, 1.0);
    let ft = max(c.w, G.fog.y) * 2.0 * length(G.cam_u.xyz) / G.fog.w * G.misc.x;
    let r = max(MIN_FT * 0.5, MIN_PX * 0.5 * ft);
    var body = r * wide.x;
    var lift = 0.0;
    var normal = n;
    if (wide.z > 1.5 && wide.z < 2.5) {
        // the mark: a cone on its point at the level, as tall as it is wide, never so small it is not seen
        body = max(body, 4.6 * ft);
        lift = (1.0 - p.z) * body * 1.7;
        body = body * (1.0 - p.z);
        if (abs(n.z) < 0.5) { normal = normalize(vec3<f32>(n.xy, -0.6)); }
    } else if (wide.y > 0.0) {
        lift = (1.0 - 2.0 * p.z) * max(wide.y, r * 0.45);
    }
    let edge = max(ft, body * 0.09);
    let world = axis + vec3<f32>(p.xy * (body + edge), lift);
    var o: COut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.n = normal;
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.rim = body / (body + edge);
    o.z = elev;
    o.what = wide.z;
    o.ft = ft;
    return o;
}

fn shade(i: COut) -> vec3<f32> {
    let n = normalize(i.n);
    let v = G.eye.xyz - i.world;
    var base = i.col;
    if (i.what > 0.5 && i.what < 1.5) {
        // the slots: feet apart by twos, so that one is some seven pixels from the next however far off the eye is
        let every = exp2(ceil(log2(max(i.ft * 6.0, 0.24))));
        let t = abs(fract(i.z / every) - 0.5) * 2.0;
        let soft = clamp(i.ft * 2.0 / every, 0.05, 0.5);
        base = mix(base * 0.22, base, smoothstep(0.42 - soft, 0.42 + soft, t));
    }
    var col = base * 0.9;
    if (abs(n.z) < 0.9) {
        let across = normalize(vec3<f32>(v.xy, 0.0) + vec3<f32>(1e-6, 0.0, 0.0));
        let facing = max(dot(normalize(vec3<f32>(n.xy, 0.0)), across), 0.0);
        let s = sqrt(max(1.0 - facing * facing, 0.0));
        let inner = min(s / i.rim, 1.0);
        // round, with a line of light down it a third of the way over, as a pipe has
        let side = dot(normalize(vec3<f32>(n.xy, 0.0)), vec3<f32>(-across.y, across.x, 0.0));
        let glint = exp(-pow((side - 0.38) * 5.0, 2.0)) * 0.35;
        col = base * (0.48 + 0.52 * sqrt(1.0 - inner * inner)) + vec3<f32>(glint);
        col = mix(col, EDGE, clamp((s - i.rim) / (1.0 - i.rim) * 3.0, 0.0, 1.0));
    }
    let far = max(length(v) - G.cam_f.w, 0.0);
    return mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
}

struct CFrag {
    @location(0) color: vec4<f32>,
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
    if (ground <= 0.0 || i.vz <= ground * 1.00001 + 0.05) { discard; }
    let a = G.solid.x * mix(GHOST_DEEP, GHOST, exp((ground - i.vz) / 400.0));
    return vec4<f32>(encode(shade(i)) * a, a);
}
