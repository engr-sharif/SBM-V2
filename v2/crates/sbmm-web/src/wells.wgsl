// Monitoring wells standing in the ground, with the water that is in them
// (sbmm-core/src/wells.rs has what a well is made of and its colours).
//
// Drawn as the holes' columns are (`columns.wgsl` says why): SOLID with the
// ground, against its depth, where the ground is cut open or the pipe stands
// over it; and as a GHOST over the ground, where the ground hides it. What
// differs is what a well is: a pipe, drawn as if it were of glass, so that what
// is in it is seen. Empty, it is its two bright sides round the dark; with
// water in it the water fills it, inside the wall, to a bright surface at the
// level that was read. The screen is the same glass cut with slots, in ranks
// round it. The level has its sign, the draughtsman's triangle on its point.
//
// `common.wgsl` and `round.wgsl` are prepended, and the two least widths.

const GHOST: f32 = 0.95;
const GHOST_DEEP: f32 = 0.72;

@group(0) @binding(1) var D: texture_2d<f32>;

struct COut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) end: f32,   // 1 on a top, -1 on a foot, 0 on a side
    @location(2) col: vec3<f32>,
    @location(3) vz: f32,    // feet along the view
    @location(4) wide: vec3<f32>,  // the radius out to where the colour reaches and out to the edge, and the feet across a CSS pixel, there
    @location(5) z: f32,     // the elevation, unstretched
    @location(6) @interpolate(flat) axis: vec4<f32>,  // the axis on the plan; the elevation of the top of the stretch, and of its foot
    @location(7) @interpolate(flat) what: f32,  // casing, screen, mark, cap
    @location(8) @interpolate(flat) wet: f32,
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
    if (wide.z > 1.5 && wide.z < 2.5) {
        // the mark: a cone on its point at the level, as tall as it is wide, never so small it is not seen
        body = max(body, 4.0 * ft);
        lift = (1.0 - p.z) * body * 1.5;
        body = max(body * (1.0 - p.z), ft * 0.2);
    } else if (wide.y > 0.0) {
        lift = (1.0 - 2.0 * p.z) * max(wide.y, max(r * 0.2, ft));
    }
    let full = body + max(ft, body * 0.04) * select(1.0, 1.0 - p.z, wide.z > 1.5 && wide.z < 2.5);
    let world = axis + vec3<f32>(p.xy * full * HULL, lift);
    var o: COut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.end = n.z;
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.wide = vec3<f32>(body, full, ft);
    o.z = elev;
    o.axis = vec4<f32>(at.xy, at.z, at.z - at.w);
    o.what = wide.z;
    // (water is told from an empty pipe by its colour: it is the blue one)
    o.wet = select(0.0, 1.0, rgb.b > rgb.r * 1.5);
    return o;
}

// The colour of a point of a well, and how much of the pixel is the well's.
fn shade(i: COut) -> vec4<f32> {
    let o = round_at(i.world, i.axis.xy, i.wide.y, i.end);
    let rim = i.wide.x / i.wide.y;
    let s = abs(o.s);
    let px = i.wide.z / i.wide.y;
    let c = sqrt(max(1.0 - s * s, 0.0));
    let glass = vec3<f32>(0.62, 0.70, 0.74);
    var col = i.col * o.lit + vec3<f32>(o.glint * 0.22);
    if (i.what < 1.5) {
        let up = o.z / G.hq.w;
        if (abs(i.end) < 0.5) {
            // the wall of the pipe, a fifth of the way in; and what is inside it
            let wall = smoothstep(0.74 - px, 0.80 + px, s / rim);
            let inside = mix(vec3<f32>(0.045, 0.060, 0.068) + glass * 0.10 * c, i.col * (0.62 + 0.50 * c), i.wet);
            col = mix(inside, glass * (0.55 + 0.50 * o.lit), wall);
            if (i.what > 0.5) {
                // the slots: short cuts in ranks round the pipe, so many feet apart by twos that one is some six pixels
                // from the next however far off the eye is; a rank over the next is set half a slot down
                let every = exp2(ceil(log2(max(i.wide.z * 5.0, 0.24))));
                let rank = o.turn / 6.2831853 * 6.0;
                let t = abs(fract((i.z + up) / every) - 0.5) * 2.0;
                let soft = clamp(i.wide.z * 1.6 / every, 0.05, 0.5);
                let cut_ = (1.0 - smoothstep(0.40 - soft, 0.40 + soft, t)) * mix(1.0, smoothstep(0.80, 0.70, abs(fract(rank) - 0.5) * 2.0), 1.0 - smoothstep(0.10, 0.25, i.wide.z));
                let sand = vec3<f32>(0.90, 0.72, 0.38);
                col = mix(mix(col, sand * (0.35 + 0.75 * o.lit), 0.62), mix(vec3<f32>(0.05, 0.045, 0.03), i.col * 0.75, i.wet), cut_);
            }
            // the light down it that a pipe has
            col += vec3<f32>(0.42) * exp(-pow((o.s + 0.42) * 7.0, 2.0)) * mix(0.8, 1.0, i.wet);
        } else if (i.wet > 0.5 && i.end > 0.5) {
            // the water's own surface
            col = mix(vec3<f32>(0.55, 0.86, 1.0), glass, smoothstep(0.74, 0.80, s / rim));
        }
    } else if (i.what < 2.5) {
        // the mark: flat and pale, a shade darker on the side away from the lamp
        col = mix(i.col, vec3<f32>(0.30, 0.62, 0.86), smoothstep(-0.2, 1.0, o.s) * 0.55) * 0.95;
    }
    col = mix(col, EDGE, smoothstep(rim - 0.5 * px, rim + 0.5 * px, s));
    let far = max(length(G.eye.xyz - i.world) - G.cam_f.w, 0.0);
    return vec4<f32>(mix(col, haze_to(i.world), veil(i.world, far)), 1.0 - smoothstep(1.0 - 0.5 * px, 1.0 + 0.5 * px, s));
}

struct CFrag {
    @location(0) color: vec4<f32>,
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
    if (ground <= 0.0 || i.vz <= ground * 1.00001 + 0.05) { discard; }
    let c = shade(i);
    let a = c.a * G.solid.x * mix(GHOST_DEEP, GHOST, exp((ground - i.vz) / 400.0));
    return vec4<f32>(encode(c.rgb) * a, a);
}
