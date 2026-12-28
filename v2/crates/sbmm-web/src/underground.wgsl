// What lies under the ground, and the ground seen through.
//
// THE VEIL is the ground seen through: a dark wash over what the ground (and
// what stands on it) drew, under everything that is laid on it, so that what is
// IN the ground is what the eye goes to. The ground is still there to be read:
// it is dimmed, not taken away. It comes in as the view tilts (straight down,
// what is under the ground is under its own symbol) and is not laid in a cut,
// where the ground has been taken away already.
//
// THE SURFACE is a mesh that lies under the ground — the bottom of the waste —
// in the colours of what is over it. Like a hole's column it is drawn twice:
// solid, with the ground, against its depth, so that where the ground is cut
// open it is seen in the cut; and through the ground, over it, where the ground
// hides it. It is shaded by its own shape from a light of its own (nothing under
// the ground is in the sun), with a line every ten feet of elevation and a
// heavier one every fifty. Where what lies over it is under a foot thick there
// is no surface: the ground is the bottom.
//
// `common.wgsl` is prepended.

struct Under {
    how: vec4<f32>,   // x = how much of the ground is let through, 0 to 1; y = how much of the surface is drawn
}
@group(0) @binding(1) var<uniform> U: Under;
@group(0) @binding(2) var D: texture_2d<f32>;   // feet along the view to the ground at each pixel; 0 = nothing; under 0 = something that is not ground to lay a layer on

const VEIL: vec3<f32> = vec3<f32>(0.016, 0.022, 0.030);
const VEIL_MOST: f32 = 0.66;
// feet over the surface that a corner's fourth byte is a share of
const OVER: f32 = 127.0;

struct FOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) clip: vec4<f32>,
}

@vertex
fn veil_vs(@builtin(vertex_index) i: u32) -> FOut {
    var o: FOut;
    o.pos = vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.5, 1.0);
    o.clip = o.pos;
    return o;
}

@fragment
fn veil_fs(i: FOut) -> @location(0) vec4<f32> {
    let d = found(textureLoad(D, there(i.pos.xy), 0).r);
    if (d == 0.0) { discard; }
    let ndc = unshift(i.clip.xy);
    let p = G.eye.xyz + (G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y) * abs(d);
    if (d < 0.0 && in_cut(p.xy)) { discard; }
    let a = VEIL_MOST * U.how.x;
    return vec4<f32>(encode(VEIL) * a, a);   // premultiplied
}

struct SOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) over: f32,      // feet of what lies over it
    @location(3) col: vec3<f32>,
    @location(4) vz: f32,        // feet along the view
    @location(5) elev: f32,
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) worn: vec4<f32>) -> SOut {
    let world = vec3<f32>(p.xy, p.z * G.hq.w);
    var o: SOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.n = normalize(vec3<f32>(n.xy, n.z / G.hq.w));
    o.over = n.w * OVER;
    o.col = pow(worn.rgb, vec3<f32>(2.2));
    o.vz = dot(world - G.eye.xyz, G.cam_f.xyz);
    o.elev = p.z;
    return o;
}

fn ruled(elev: f32, every: f32, width: f32) -> f32 {
    let per = max(fwidth(elev) / every, 1e-6);
    let d = abs(fract(elev / every + 0.5) - 0.5) / per;
    return (1.0 - smoothstep(width - 0.5, width + 0.5, d)) * (1.0 - smoothstep(0.12, 0.35, per));
}

fn worn(i: SOut) -> vec3<f32> {
    var n = normalize(i.n);
    // its shape, by a light from over the left shoulder of a map
    let side = dot(n, normalize(vec3<f32>(-0.55, 0.55, 0.63)));
    var col = i.col * clamp(0.42 + 0.92 * side, 0.30, 1.25);
    let ink = max(ruled(i.elev, 10.0, 0.7) * 0.45, ruled(i.elev, 50.0, 1.1) * 0.75);
    col = mix(col, vec3<f32>(0.02, 0.015, 0.01), ink);
    // its edge, where what lies over it thins to nothing, is a line
    let rim = (1.0 - smoothstep(0.5, 1.6, (i.over - 1.0) / max(fwidth(i.over), 1e-4)));
    col = mix(col, vec3<f32>(1.0, 0.86, 0.55), rim * 0.8);
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    return mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
}

struct SFrag {
    @location(0) color: vec4<f32>,
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: SOut) -> SFrag {
    let col = worn(i);
    if (i.over < 1.0 || screen(i.pos.xy) >= U.how.y) { discard; }
    var o: SFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    // it is not ground to lay a layer on, and a hole's column is seen through it
    o.depth = vec4<f32>(-i.vz, 0.0, 0.0, 1.0);
    return o;
}

@fragment
fn ghost_fs(i: SOut) -> @location(0) vec4<f32> {
    let col = worn(i);
    let ground = abs(found(textureLoad(D, there(i.pos.xy), 0).r));
    // (it lies under the ground everywhere: only what stands well in front of the ground, a cut's own side, is in front of
    // it. Held to the foot, its thin edge would be lace wherever the ground is drawn a foot off its own level)
    if (i.over < 1.0 || ground <= 0.0 || i.vz <= ground * 0.9985 - 1.0) { discard; }
    // its thin edge comes in over a few feet; and unless the ground is seen through, it is a shade of itself, and next to
    // nothing while the ground is cut open: what is looked at then is the cut
    let a = U.how.y * G.solid.x * mix(select(0.20, 0.05, G.cut2.y > 0.0), 0.78, U.how.x) * mix(0.35, 1.0, smoothstep(1.0, 5.0, i.over));
    return vec4<f32>(encode(col) * a, a);
}
