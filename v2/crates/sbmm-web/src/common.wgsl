// What every pass shares: the frame's globals, and the sky.

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,   // xyz relative to the pack origin
    hq: vec4<f32>,    // x = how hard the wind blows (0 = still air); z = morph start (0..1); w = vertical scale
    sun: vec4<f32>,   // xyz = towards the sun now; w = share of the light that is ambient
    sun0: vec4<f32>,  // xyz = towards the sun in the photograph; w = 1 to relight
    misc: vec4<f32>,  // y = 1 when the target is not sRGB; z = tint by level; w = 1 when imagery is on
    img: vec4<f32>,   // w = anisotropy of the photograph (1 = off)
    cam_r: vec4<f32>, // xyz = the camera's right, scaled to the edge of the view
    cam_u: vec4<f32>, // xyz = its up, scaled to the top of the view
    cam_f: vec4<f32>, // xyz = forward; w = eye to target, feet
    fog: vec4<f32>,   // x = 1 / (feet over which haze builds beyond the target), 0 = none
    solid: vec4<f32>, // x = how much of the trees is let through: 0 in plan, 1 once the view is tilted; y = the clock moving water runs by, seconds (under 0: nothing animates); z = the clock the wind blows by, seconds; w = how much of what grows close to the eye is drawn
    wear: vec4<f32>,  // x = what the ground wears (0 photograph, 1 relief, 2 slope, 3 aspect, 4 elevation); y = contour interval, feet (0 = none); zw = the elevations the colours run between
    cut: vec4<f32>,   // the ground cut open: the rectangle of it that is lowered, x0 y0 x1 y1 in the cut's own frame (`turn`)
    cut2: vec4<f32>,  // x = how far it is lowered, feet (y = 1), or the elevation it is lowered to (y = 2); y = 0: no cut; z = the depth the model under it reaches, feet
    vol: vec4<f32>,   // the rectangle the model under the ground covers, x0 y0 x1 y1 relative to the pack origin
    jit: vec4<f32>,   // xy = how far this frame is shifted, in clip space (a view at rest is drawn several times, each a part of a pixel over); z = which of those it is; w = how finely the photograph is read (1 as it lies, under 1 finer, when there are samples to spare)
    full: vec4<f32>,  // the glass itself, which names are drawn on whatever size the scene is drawn at: xy = its pixels, z = its pixels to a CSS pixel; w = how much of what stands about a place is taken off the light of its sky
    lit: vec4<f32>,   // the map of the light on the ground (light.wgsl): xy = its corner relative to the pack origin; zw = 1 / its size in feet (0 = there is none)
    shades: vec4<f32>,  // x = how much of a hill's shadow is laid; y = how much of a tree's or a building's; z = how far apart a shadow's edge is read, in its map; w = the least depth that is a shadow and not the thing itself
    sun_proj: mat4x4<f32>, // the ground as the sun sees it: what a thing that stands casts through
    turn: vec4<f32>,  // the cut's own frame: xy = its x axis (a unit vector; 1, 0 when it lies with the grid), zw = the point its rectangle is counted from, relative to the pack origin
    mir: vec4<f32>,   // where the map of what water mirrors lies (light.wgsl): xy = its corner relative to the pack origin; zw = 1 / its size in feet (0 = water mirrors the sky alone)
    // the light of the hour (sbmm-core/src/air.rs)
    heaven: vec4<f32>,  // xyz = towards the sun in the sky (under the horizon once it has set; `sun` never sinks so far); w = how much of the sky and its light is the hour's own, 0 as photographed
    zenith: vec4<f32>,  // rgb = the sky overhead; w = how much of a fair day's cloud is in it
    horizon: vec4<f32>, // rgb = the sky along the horizon, away from the sun; w = how much of the sky is under one layer of cloud
    glow: vec4<f32>,    // rgb = the sky along the horizon, under the sun; w = how much light a cloud's shadow takes off the ground
    beam: vec4<f32>,    // rgb = what the light straight from the sun is multiplied by (1 as photographed); w = how strong the pink over the horizon opposite a low sun is
    shade: vec4<f32>,   // rgb = and what the light of the sky is; w = how much of the stars is seen
    mist: vec4<f32>,    // x = how much a foot of the mist on the low ground hides, 0 = there is none; y = the level it lies on, feet, and z = 1 / the feet over it in which it thins, both as tall as the view draws them
    rain: vec4<f32>,    // x = the share of the drops there could be that fall, 0 = it does not rain; y = the clock they fall by; z = how wet the ground is; w = how much of them this view shows
}

@group(0) @binding(0) var<uniform> G: Globals;

// WHAT A SHADER IS MADE WITH. A graphics card passes over what a branch does not take; a renderer in software goes through
// all of it at every pixel. There the ground's shader is made without what is not on the view (ground.rs), by these.
const FINE: bool = true;     // the photograph read as finely as it can be, the grain put back in it, what water mirrors
const SKIES: bool = true;    // clouds: seen in water, and their shadows
const YEARS: bool = true;    // an earlier photograph
const RAINS: bool = true;    // rain on water
const CASTS: bool = true;    // the shadows of what stands
const CUTS: bool = true;     // the ground cut open
const READS: bool = true;    // a reading of the ground in place of the photograph, and contours

const DEEP: vec3<f32> = vec3<f32>(0.030, 0.043, 0.058);

// Is a point of the plan inside the cut? What stands there (a tree, a roof) is taken away with the ground.
// (The rectangle is in the cut's own frame: a cut along a fence lies along the fence, not the grid.)
fn in_cut(xy: vec2<f32>) -> bool {
    let d = xy - G.turn.zw;
    let l = vec2<f32>(dot(d, G.turn.xy), dot(d, vec2<f32>(-G.turn.y, G.turn.x)));
    return G.cut2.y > 0.5 && l.x > G.cut.x && l.y > G.cut.y && l.x < G.cut.z && l.y < G.cut.w;
}

// The light at a place, tinted by the hour: `direct` is the share of it that comes straight from the
// sun, which is warm when the sun is low; the rest comes off the sky, and is cool. White as photographed.
fn hue(direct: f32) -> vec3<f32> {
    if (G.heaven.w <= 0.0) { return vec3<f32>(1.0); }
    return mix(G.shade.rgb, G.beam.rgb, clamp(direct, 0.0, 1.0));
}

// THE SKY AS PHOTOGRAPHED: the air at its horizon, and the whole of it along a direction
fn haze0() -> vec3<f32> {
    let day = clamp(G.sun.z * 3.0 + 0.2, 0.0, 1.0);
    let warm = clamp(G.sun.z * 2.5, 0.0, 1.0);
    return mix(vec3<f32>(0.78, 0.52, 0.36), vec3<f32>(0.60, 0.73, 0.86), warm) * (0.25 + 0.75 * day);
}
fn sky0(d: vec3<f32>) -> vec3<f32> {
    let day = clamp(G.sun.z * 3.0 + 0.2, 0.0, 1.0);
    let zenith = vec3<f32>(0.09, 0.22, 0.52) * day;
    var c = mix(haze0(), zenith, pow(clamp(d.z, 0.0, 1.0), 0.5));
    let s = max(dot(d, G.sun.xyz), 0.0);
    c += vec3<f32>(1.0, 0.90, 0.74) * (pow(s, 700.0) * 5.0 + pow(s, 14.0) * 0.16);
    return c;
}

// how nearly a direction is the sun's, by the compass alone: 1 under it, 0 opposite
fn sunward(d: vec2<f32>) -> f32 {
    let a = dot(d, d) * dot(G.heaven.xy, G.heaven.xy);
    return 0.5 + 0.5 * dot(d, G.heaven.xy) * inverseSqrt(max(a, 1e-9));
}

// the horizon's colour the way `d` looks: the glow of a low sun is on its own side of the sky
fn rim(d: vec2<f32>) -> vec3<f32> {
    let t = sunward(d);
    return mix(G.horizon.rgb, G.glow.rgb, t * t * t);
}

// the colour of the air: what distance fades into
fn haze() -> vec3<f32> {
    if (G.heaven.w <= 0.0) { return haze0(); }
    return mix(haze0(), mix(G.horizon.rgb, G.glow.rgb, 0.2), G.heaven.w);
}
// and into which of its colours a place does, which is the horizon's behind it
fn haze_to(world: vec3<f32>) -> vec3<f32> {
    if (G.heaven.w <= 0.0) { return haze0(); }
    return mix(haze0(), rim(world.xy - G.eye.xy) * 0.94, G.heaven.w);
}

// How much of a place is lost in the air: haze builds over the `far` feet of the way that lie BEYOND the target, so
// a plan view has none; and at first light there is mist on the low ground, thick at the water and gone a little way up
fn veil(world: vec3<f32>, far: f32) -> f32 {
    let air = (1.0 - exp(-far * G.fog.x)) * 0.85;
    if (G.mist.x <= 0.0) { return air; }
    // (the mist along the way: its thickness at the lower end, over the part of the way that is as low as that)
    let over = max((G.eye.z - world.z) * G.mist.z, 0.01);
    let thick = G.mist.x * far * exp(-max(world.z - G.mist.y, 0.0) * G.mist.z) * (1.0 - exp(-over)) / over;
    return 1.0 - (1.0 - air) * (0.12 + 0.88 * exp(-thick));
}

// brightness past what a screen has is let up to it gradually, so that a glow has a colour to its middle
fn soft(c: vec3<f32>) -> vec3<f32> {
    let over = max(c - vec3<f32>(0.75), vec3<f32>(0.0));
    return min(c, vec3<f32>(0.75)) + 0.25 * (vec3<f32>(1.0) - exp(-over * 4.0));
}

fn star(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let q = fract(i * vec2<f32>(0.1031, 0.1130) + 0.37);
    let h = q + dot(q, q.yx + 33.33);
    let r = fract((h.x + h.y) * h.yx);
    let at = i + 0.25 + 0.5 * r;
    return step(0.965, fract((h.x + h.y) * 7.7)) * (1.0 - smoothstep(0.03, 0.12, length(p - at))) * (0.3 + 0.7 * r.x);
}

// THE SKY OF THE HOUR, without its clouds: deep overhead and pale at the horizon, the band of
// light a low sun lays along its own side, the pink opposite, the sun with the glow round it
fn sky1(d: vec3<f32>) -> vec3<f32> {
    let up = max(d.z, 0.0);
    let t = sunward(d.xy);
    var c = mix(G.horizon.rgb, G.zenith.rgb, pow(up, 0.52));
    c += (G.glow.rgb - G.horizon.rgb) * (t * t * t * exp(-up * 8.5));
    if (G.beam.w > 0.0) {
        let b = (up - 0.15) * 9.0;
        c += vec3<f32>(0.095, 0.034, 0.040) * (G.beam.w * (1.0 - t) * (1.0 - t) * exp(-b * b));
    }
    // how far off the sun's middle this looks, in radians (a chord: near nothing, an angle's cosine has no digits left)
    let a = length(d - G.heaven.xyz);
    let high = smoothstep(-0.02, 0.38, G.heaven.z);
    let ray = mix(vec3<f32>(1.0, 0.58, 0.26), vec3<f32>(1.0, 0.95, 0.86), high);
    let shown = smoothstep(-0.10, 0.02, G.heaven.z) * (1.0 - 0.96 * G.horizon.w);
    c += ray * (shown * (exp(-a * 26.0) * 0.55 + exp(-a * 5.5) * mix(0.20, 0.13, high)));
    c = soft(max(c, vec3<f32>(0.0)));
    let limb = clamp(a / 0.0098, 0.0, 1.0);
    let disc = (1.0 - smoothstep(0.0088, 0.0104, a)) * step(0.0, d.z) * shown;
    c = mix(c, mix(vec3<f32>(1.0, 0.99, 0.94), ray, limb * limb * 0.55 + 0.25 * (1.0 - high)), disc);
    if (G.shade.w > 0.0 && d.z > 0.02) {
        c += vec3<f32>(0.85, 0.92, 1.0) * (star(d.xy / (1.0 + d.z) * 130.0) * G.shade.w * smoothstep(0.02, 0.25, d.z));
    }
    return c;
}

// the sky along a direction (unit vector, z up), without its clouds: `sky()` is this with them (clouds.wgsl)
fn clear_sky(d: vec3<f32>) -> vec3<f32> {
    if (G.heaven.w <= 0.0) { return sky0(d); }
    if (G.heaven.w >= 1.0) { return sky1(d); }
    return mix(sky0(d), sky1(d), G.heaven.w);
}

// below the horizon the haze thins into the dark beyond the survey
fn beyond(c: vec3<f32>, d: vec3<f32>) -> vec3<f32> {
    let down = clamp(-d.z * 5.0, 0.0, 1.0);
    return mix(c, DEEP, down * down * (3.0 - 2.0 * down));
}

// where a fragment is on the view, -1 to 1, before the shift this frame was drawn with
// The distance a layer finds at its pixel (`D`: feet along the view to the ground, less than 0 where what is there stands
// on it). A hole's column, a pipe, a section's wall is neither: it says how far it is from past OFF_GROUND, for the picture
// before to be found by (post.wgsl), and to everything that asks what it lies on there is nothing there.
const OFF_GROUND: f32 = 1.0e6;
fn off(vz: f32) -> f32 { return -(OFF_GROUND + vz); }
fn found(d: f32) -> f32 { return select(d, 0.0, d < -0.5 * OFF_GROUND); }
// ...and which pixel of it that is: what is drawn on the glass itself is drawn at the glass's size, and it at the scene's
fn there(pos: vec2<f32>) -> vec2<i32> { return vec2<i32>(pos * G.cam_r.w); }

fn unshift(ndc: vec2<f32>) -> vec2<f32> {
    return ndc - G.jit.xy;
}

// a screen of dots for what fades in: a different one each time a view at rest is drawn, so that at rest it is a wash
fn screen(frag: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(frag), vec2<f32>(0.06711056, 0.00583715))) + G.jit.z * 0.618034);
}

// The wind at a place, as how far it leans what stands there (about 1 at a gust's middle): gusts that cross the ground
// as waves some hundred feet long, and a flutter quicker than they are. Nothing in still air.
fn breeze(xy: vec2<f32>) -> vec2<f32> {
    if (G.hq.x <= 0.0) { return vec2<f32>(0.0); }
    let t = G.solid.z;
    let along = vec2<f32>(0.90, 0.44);   // off the lake, from the west
    let gust = 0.55 + 0.30 * sin(dot(xy, along) * 0.034 - t * 1.15) + 0.15 * sin(dot(xy, vec2<f32>(0.031, -0.052)) - t * 0.63);
    let quick = sin(dot(xy, vec2<f32>(0.71, 0.53)) + t * 4.3) * 0.16 + sin(dot(xy, vec2<f32>(-0.37, 0.94)) + t * 6.9) * 0.08;
    return (along * (gust + quick) + vec2<f32>(-along.y, along.x) * quick * 0.8) * G.hq.x;
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    if (G.misc.y > 0.5) { return pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)); }
    return c;
}
