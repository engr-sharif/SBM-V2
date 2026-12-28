// Rain, between the eye and what is seen: streaks on a few cylinders round the eye, each hidden by what stands nearer
// than it. What is further than they reach is lost in the air (`veil`, thicker while it rains), as it is in rain.
// Only for the look of a storm: how hard it falls is the storm's own share of its peak, no depth is read off it.
// `common.wgsl` is prepended.

@group(0) @binding(1) var D: texture_2d<f32>;

struct RainOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> RainOut {
    let p = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    var o: RainOut;
    o.pos = vec4<f32>(p, 0.0, 1.0);
    o.ndc = p;
    return o;
}

fn toss(p: vec2<f32>) -> vec3<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yzz) * q.zyx);
}

// how much of a pixel the streaks of one cylinder cover: `r` feet from the eye, one to so many feet round it
fn streaks(d: vec3<f32>, r: f32, apart: f32, px: f32) -> f32 {
    let flat = max(length(d.xy), 0.05);
    let up = d.z / flat * r;
    let round = floor(6.2831853 * r / apart);
    // (the wind leans it)
    let u = (atan2(d.y, d.x) / 6.2831853 + 0.5) * round + up * 0.10 / apart;
    let col = floor(u);
    let own = toss(vec2<f32>(col, r * 17.0));
    let long = 3.2;
    let v = up / long + own.x * 9.0 + G.rain.y * (7.5 + 2.5 * own.y);
    let drop = toss(vec2<f32>(col + 311.0 * r, floor(v)));
    if (drop.x > G.rain.x) { return 0.0; }
    // a drop is thin, and falls a foot or two while it is looked at
    let half = 0.006 * (0.6 + 0.6 * drop.y);
    let wide = max(half, px * r * 0.75);
    let x = (u - col - 0.25 - 0.5 * drop.z) * apart;
    let y = (fract(v) - 0.5) * long / (0.6 + 0.8 * drop.y);
    return min(half / wide, 1.0) * (1.0 - smoothstep(0.35, 1.0, abs(x) / wide)) * (1.0 - smoothstep(0.35, 1.15, abs(y))) * (0.45 + 0.55 * drop.z);
}

@fragment
fn fs(i: RainOut) -> @location(0) vec4<f32> {
    let ndc = unshift(i.ndc);
    let ray = G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y;
    let d = normalize(ray);
    let level = length(d.xy);
    let ahead = max(dot(d, G.cam_f.xyz), 0.05);
    let ground = abs(found(textureLoad(D, there(i.pos.xy), 0).r));
    let px = 2.0 * length(G.cam_u.xyz) / G.fog.w;
    var clear = 1.0;
    var r = 8.0;
    for (var k = 0; k < 6; k++) {
        if (ground <= 0.0 || r / max(level, 0.05) * ahead < ground) {
            clear *= 1.0 - streaks(d, r, 0.22 + 0.022 * r, px) * 0.75;
        }
        r *= 1.7;
    }
    // (looked straight down on, they come together to a point: they are let go before that)
    let a = (1.0 - clear) * smoothstep(0.12, 0.45, level) * G.rain.w;
    return vec4<f32>(encode(haze() * 1.12 + 0.05) * a, a);
}
