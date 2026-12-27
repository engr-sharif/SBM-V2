// The storm pipes, lying in the ground (sbmm-core/src/pipes.rs has where), and
// the shafts from their inlets.
//
// Drawn twice, as the holes' columns are (columns.wgsl says how and why): solid
// where the ground is open to them, and as a ghost through the ground that
// hides them. Never thinner than MIN_PX on the screen: from across the site a
// pipe is a line, from beside it a pipe.
//
// A pipe whose depth was never surveyed is banded: a paler ring every eight
// feet says that it is laid by a rule. Water in it is light running down it.
//
// `common.wgsl` is prepended.

const MIN_PX: f32 = 3.2;
const EDGE: vec3<f32> = vec3<f32>(0.010, 0.014, 0.018);
const GHOST: f32 = 0.80;
const GHOST_DEEP: f32 = 0.45;

struct Lines {
    tint: array<vec4<f32>, 64>,   // each pipe's colour, linear; w = how full of running water it is, 0 to 1 (under 0: it is not drawn)
}

@group(0) @binding(1) var<uniform> P: Lines;
@group(0) @binding(2) var D: texture_2d<f32>;   // as columns.wgsl has it

struct POut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) off: vec3<f32>,
    @location(2) run: vec3<f32>,
    @location(3) far: f32,
    @location(4) vz: f32,
    @location(5) ft: f32,          // feet across a pixel there
    @location(6) @interpolate(flat) which: u32,
}

@vertex
fn vs(@location(0) at: vec3<f32>, @location(1) off: vec3<f32>, @location(2) run: vec3<f32>, @location(3) far: f32, @location(4) rad: f32, @location(5) which: u32) -> POut {
    let axis = vec3<f32>(at.xy, at.z * G.hq.w);
    let c = G.view_proj * vec4<f32>(axis, 1.0);
    let ft = max(c.w, G.fog.y) * 2.0 * length(G.cam_u.xyz) / G.fog.w * G.misc.x;
    let r = max(rad, MIN_PX * 0.5 * ft);
    let world = axis + off * r;
    var o: POut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    if (P.tint[which & 63u].w < 0.0) { o.pos = vec4<f32>(0.0, 0.0, -1.0, 1.0); }
    o.world = world;
    o.off = off;
    o.run = run;
    o.far = far;
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.ft = ft;
    o.which = which;
    return o;
}

fn shade(i: POut) -> vec3<f32> {
    let own = P.tint[i.which & 63u];
    let t = normalize(i.run);
    let v = G.eye.xyz - i.world;
    let across = normalize(v - t * dot(v, t) + vec3<f32>(0.0, 0.0, 1e-5));
    let facing = max(dot(normalize(i.off), across), 0.0);
    let s = sqrt(max(1.0 - facing * facing, 0.0));
    var col = own.rgb;
    let kind = i.which >> 8u;
    // (each length is left out where it is finer than a pixel: its colour is then in the average)
    if ((kind & 1u) == 1u) {
        let seen = 1.0 - smoothstep(0.7, 2.0, i.ft);
        let ring = smoothstep(0.30, 0.36, abs(fract(i.far / 8.0) - 0.5));
        col = mix(col, mix(col, vec3<f32>(0.62), 0.55), mix(0.36, ring, seen));
    }
    if (kind == 2u) { col = mix(col, vec3<f32>(0.42), 0.5); }
    if (own.w > 0.0 && kind != 2u) {
        // water running: lights along it, longer and quicker the fuller it is
        let clock = max(G.solid.y, 0.0);
        let long = 26.0;
        let f = fract((i.far - clock * mix(9.0, 26.0, own.w)) / long);
        let light = smoothstep(0.0, 0.55, f) * (1.0 - smoothstep(0.86, 1.0, f));
        let seen = 1.0 - smoothstep(4.0, 12.0, i.ft);
        col = mix(col, vec3<f32>(0.45, 0.86, 1.0), mix(0.45, light, seen) * mix(0.45, 0.95, own.w));
    }
    let lit = 0.50 + 0.50 * sqrt(1.0 - min(s * s, 1.0));
    col = mix(col * lit, EDGE, smoothstep(0.80, 0.96, s));
    let far = max(length(v) - G.cam_f.w, 0.0);
    return mix(col, haze_to(i.world), veil(i.world, far));
}

struct PFrag {
    @location(0) color: vec4<f32>,
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: POut) -> PFrag {
    var o: PFrag;
    o.color = vec4<f32>(encode(shade(i)), 0.0);   // (and so nothing to follow it by: post.wgsl)
    o.depth = vec4<f32>(0.0);
    return o;
}

@fragment
fn ghost_fs(i: POut) -> @location(0) vec4<f32> {
    let ground = abs(textureLoad(D, vec2<i32>(i.pos.xy), 0).r);
    if (ground <= 0.0 || i.vz <= ground * 1.0004 + 0.05) { discard; }
    let a = G.solid.x * mix(GHOST_DEEP, GHOST, exp((ground - i.vz) / 250.0));
    return vec4<f32>(encode(shade(i)) * a, a);
}
