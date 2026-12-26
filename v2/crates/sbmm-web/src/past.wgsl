// The ground in an earlier photograph (sbmm-core/src/past.rs): found through a page table of its
// own, as the survey's is, and laid in the place of the survey's photograph and of nothing else.
//
// TWO PICTURES may be on the view at once: the one passing into the other while a hand goes from one
// year to the next, or one either side of a line down the view. Either may be the survey's own.
//
// Bound at group 3, and read only when `O.how.x` says a year is shown.

struct Old {
    how: vec4<f32>, // x = 1 when an earlier photograph is shown; y = the share of the second picture (no line); z = the line, 0..1 across the view (under 0: none); w = the table's side at its finest level
    lay: vec4<f32>, // x = finest level; y = how many levels a photograph has; z = 1 / the pixels along a tile
    a: vec4<f32>,   // the picture on the left, or passing: xy = its block's corner in the table's square, feet; z = 1 (0: the survey's own photograph)
    b: vec4<f32>,   // the picture on the right, or coming
}

@group(3) @binding(0) var<uniform> O: Old;
@group(3) @binding(1) var F: texture_2d_array<f32>;
@group(3) @binding(2) var Z: texture_2d<u32>;
@group(3) @binding(3) var F_s: sampler;

fn old_page(at: vec2<f32>, li: f32) -> u32 {
    let side = i32(O.how.w) >> u32(li);
    let tc = vec2<i32>(floor(at / (256.0 * exp2(O.lay.x + li))));
    if (tc.x < 0 || tc.y < 0 || tc.x >= side || tc.y >= side) { return 0u; }
    return textureLoad(Z, tc, i32(li)).r;
}

fn old_picture(e: u32, at: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>) -> vec3<f32> {
    let feet = 256.0 * exp2(O.lay.x + f32(e >> 16u));
    let uv = fract(at / feet);
    let pl = i32((e & 0xffffu) - 1u);
    let puv = vec2<f32>(uv.x, 1.0 - uv.y);
    let long = max(length(wdx), length(wdy)) / (feet * O.lay.z);   // its pixels across one of the view's
    if (G.img.w < 1.5) { return textureSampleLevel(F, F_s, puv, pl, 0.0).rgb; }
    if (long > 0.75) {
        return textureSampleGrad(F, F_s, puv, pl, vec2<f32>(wdx.x, -wdx.y) / feet, vec2<f32>(wdy.x, -wdy.y) / feet).rgb;
    }
    // made larger than it is: by the curve through four pixels each way (Catmull-Rom), as the survey's is
    let p = puv / O.lay.z;
    let c = floor(p - 0.5) + 0.5;
    let f = p - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let t0 = (c - 1.0) * O.lay.z;
    let t12 = (c + w2 / w12) * O.lay.z;
    let t3 = (c + 2.0) * O.lay.z;
    var s = textureSampleLevel(F, F_s, vec2<f32>(t12.x, t0.y), pl, 0.0).rgb * (w12.x * w0.y);
    s += textureSampleLevel(F, F_s, vec2<f32>(t0.x, t12.y), pl, 0.0).rgb * (w0.x * w12.y);
    s += textureSampleLevel(F, F_s, t12, pl, 0.0).rgb * (w12.x * w12.y);
    s += textureSampleLevel(F, F_s, vec2<f32>(t3.x, t12.y), pl, 0.0).rgb * (w3.x * w12.y);
    s += textureSampleLevel(F, F_s, vec2<f32>(t12.x, t3.y), pl, 0.0).rgb * (w12.x * w3.y);
    return max(s / (w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y), vec3<f32>(0.0));
}

// one of the two pictures at a place, `now` where it is the survey's own
fn old_or(which: vec4<f32>, now: vec3<f32>, at: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>, ft_per_px: f32) -> vec3<f32> {
    if (which.z < 0.5) { return now; }
    let place = at + which.xy;
    // (a level's pixels are half the feet its name says)
    let want = max(log2(max(ft_per_px * 2.0, 0.0001)) - O.lay.x, 0.0);
    let li = min(floor(want), O.lay.y - 1.0);
    let e = old_page(place, li);
    if (e == 0u) { return vec3<f32>(0.08); }   // (its whole site is in before it is shown: this is ground no photograph covers)
    var c = old_picture(e, place, wdx, wdy);
    let t = smoothstep(0.66, 1.0, want - li) * G.jit.w;
    if (t > 0.0 && f32(e >> 16u) <= li && li + 1.0 < O.lay.y) {
        let next = old_page(place, li + 1.0);
        if (next != 0u) { c = mix(c, old_picture(next, place, wdx, wdy), t); }
    }
    return c;
}

// how much of what is seen at a pixel across the view is an earlier photograph: 0 where the ground wears the survey's own
fn old_here(x: f32) -> f32 {
    var old = 0.0;
    if (YEARS) {
        old = mix(O.a.z, O.b.z, O.how.y);
        if (O.how.z >= 0.0) { old = select(O.b.z, O.a.z, x < O.how.z * G.fog.z); }
    }
    return old;
}

// The country around the survey is a photograph of 2022 whatever year is on the site: beside an earlier one it is
// quietened, so that it is not taken for a part of it.
fn beside_time(now: vec3<f32>, x: f32) -> vec3<f32> {
    return mix(now, vec3<f32>(dot(now, vec3<f32>(0.21, 0.72, 0.07))) * vec3<f32>(0.46, 0.50, 0.52) + now * 0.16, old_here(x));
}

// what the ground wears there: `now` is the survey's own photograph; `x`, the pixel across the view
fn through_time(now: vec3<f32>, at: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>, ft_per_px: f32, x: f32) -> vec3<f32> {
    if (O.how.z >= 0.0) {
        if (x < O.how.z * G.fog.z) { return old_or(O.a, now, at, wdx, wdy, ft_per_px); }
        return old_or(O.b, now, at, wdx, wdy, ft_per_px);
    }
    var c = now;
    if (O.how.y < 1.0) { c = old_or(O.a, now, at, wdx, wdy, ft_per_px); }
    if (O.how.y > 0.0) { c = mix(c, old_or(O.b, now, at, wdx, wdy, ft_per_px), O.how.y); }
    return c;
}
