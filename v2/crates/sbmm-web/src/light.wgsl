// THE LIGHT NOW, where it is not the light of the photograph: what stands between a place and
// the sun, and how much of the sky it sees. Bound at group 1 by whatever the sun lights.
//
// THE GROUND'S OWN SHADOWS come from the whole survey's heights, swept from the sun
// (sbmm-core/src/relief.rs): the map says how high the shadow stands over the ground at each
// place, so a hill outside the view shades what is in it, and a tree or a roof standing in that
// shadow is lit from the height the light clears.
//
// WHAT STANDS ON THE GROUND — trees, buildings — casts through a depth map drawn from the sun.
//
// `common.wgsl` is prepended.

@group(1) @binding(0) var L: texture_2d<f32>;                 // r = feet the ground's shadow stands over it; g = how much of the sky it sees
@group(1) @binding(1) var L_s: sampler;
@group(1) @binding(2) var K: texture_depth_2d;                // what stands, seen from the sun (1 = nearest it)
@group(1) @binding(3) var K_s: sampler_comparison;
@group(1) @binding(4) var M: texture_2d<f32>;                 // what water mirrors, feet over 1,700: r = the ground, g = the top of what stands on it
@group(1) @binding(5) var Y: texture_2d<f32>;                 // what clouds are cut from: r = how much there is over a place; g = the billows on it
@group(1) @binding(6) var Y_s: sampler;

// CLOUDS lie over the ground, in one layer: so many feet up, the picture they are cut from laid so many feet wide
const CLOUD_UP: f32 = 4400.0;
const CLOUD_WIDE: f32 = 52000.0;
const CLOUD_LEAST: f32 = 0.57;   // where there is this much in the picture, or more, there is cloud

// the share of the sun a place has past the clouds, whose shadows are soft and do not move
fn past_clouds(world: vec3<f32>) -> f32 {
    var s = 1.0;
    if (SKIES) {
        if (G.glow.w > 0.0) {
            let p = world.xy + G.sun.xy / max(G.sun.z, 0.2) * CLOUD_UP;
            let m = textureSampleLevel(Y, Y_s, p / CLOUD_WIDE, 1.0).r;
            s = 1.0 - G.glow.w * smoothstep(CLOUD_LEAST - 0.03, CLOUD_LEAST + 0.14, m);
        }
    }
    return s;
}

// how the ground stands to the light: x = feet of shadow over it, y = the share of the sky it sees
fn light_at(xy: vec2<f32>) -> vec2<f32> {
    let uv = (xy - G.lit.xy) * G.lit.zw;
    if (G.lit.z <= 0.0 || uv.x <= 0.0 || uv.y <= 0.0 || uv.x >= 1.0 || uv.y >= 1.0) { return vec2<f32>(-200.0, 1.0); }
    return textureSampleLevel(L, L_s, uv, 0.0).rg;
}

// the share of the sun a place `up` feet above the ground has past the ground's own shadow
fn past_hills(at: vec2<f32>, up: f32) -> f32 {
    return 1.0 - smoothstep(0.2, 3.2, at.x - up) * G.shades.x;
}

// and past the clouds and what stands on it
fn past_things(world: vec3<f32>, frag: vec2<f32>) -> f32 {
    var s = past_clouds(world);
    if (CASTS) { s *= past_standing(world, frag); }
    return s;
}

// Four reads about the place, turned a different way at every pixel (and
// on every sample of a view at rest, which is what makes the edge of a shadow soft and not grainy).
fn past_standing(world: vec3<f32>, frag: vec2<f32>) -> f32 {
    if (G.shades.y <= 0.0) { return 1.0; }
    let c = G.sun_proj * vec4<f32>(world, 1.0);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
    if (uv.x <= 0.0 || uv.y <= 0.0 || uv.x >= 1.0 || uv.y >= 1.0 || c.z <= 0.0 || c.z >= 1.0) { return 1.0; }
    let a = 6.2831853 * fract(52.9829189 * fract(dot(floor(frag), vec2<f32>(0.06711056, 0.00583715))) + G.jit.z * 0.618034);
    let e = vec2<f32>(cos(a), sin(a)) * G.shades.z;
    var s = 0.0;
    s += textureSampleCompareLevel(K, K_s, uv + e * 0.55, c.z + G.shades.w);
    s += textureSampleCompareLevel(K, K_s, uv - e * 0.95, c.z + G.shades.w);
    s += textureSampleCompareLevel(K, K_s, uv + vec2<f32>(-e.y, e.x) * 1.35, c.z + G.shades.w);
    s += textureSampleCompareLevel(K, K_s, uv - vec2<f32>(-e.y, e.x) * 1.75, c.z + G.shades.w);
    // the map ends somewhere: its shadows thin out towards its edge
    let q = abs(uv - 0.5) * 2.0;
    let rim = 1.0 - smoothstep(0.85, 0.98, max(q.x, q.y));
    return 1.0 - (1.0 - s * 0.25) * G.shades.y * rim;
}
