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
}

@group(0) @binding(0) var<uniform> G: Globals;

const DEEP: vec3<f32> = vec3<f32>(0.030, 0.043, 0.058);

// Is a point of the plan inside the cut? What stands there (a tree, a roof) is taken away with the ground.
// (The rectangle is in the cut's own frame: a cut along a fence lies along the fence, not the grid.)
fn in_cut(xy: vec2<f32>) -> bool {
    let d = xy - G.turn.zw;
    let l = vec2<f32>(dot(d, G.turn.xy), dot(d, vec2<f32>(-G.turn.y, G.turn.x)));
    return G.cut2.y > 0.5 && l.x > G.cut.x && l.y > G.cut.y && l.x < G.cut.z && l.y < G.cut.w;
}

// the colour of the air at the horizon: what distance fades into
fn haze() -> vec3<f32> {
    let day = clamp(G.sun.z * 3.0 + 0.2, 0.0, 1.0);
    let warm = clamp(G.sun.z * 2.5, 0.0, 1.0);
    return mix(vec3<f32>(0.78, 0.52, 0.36), vec3<f32>(0.60, 0.73, 0.86), warm) * (0.25 + 0.75 * day);
}

// the sky along a direction (unit vector, z up)
fn sky(d: vec3<f32>) -> vec3<f32> {
    let day = clamp(G.sun.z * 3.0 + 0.2, 0.0, 1.0);
    let zenith = vec3<f32>(0.09, 0.22, 0.52) * day;
    var c = mix(haze(), zenith, pow(clamp(d.z, 0.0, 1.0), 0.5));
    let s = max(dot(d, G.sun.xyz), 0.0);
    c += vec3<f32>(1.0, 0.90, 0.74) * (pow(s, 700.0) * 5.0 + pow(s, 14.0) * 0.16);
    // below the horizon the haze thins into the dark beyond the survey
    let down = clamp(-d.z * 5.0, 0.0, 1.0);
    return mix(c, DEEP, down * down * (3.0 - 2.0 * down));
}

// where a fragment is on the view, -1 to 1, before the shift this frame was drawn with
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
