// The ways the water goes: lines down the water table from places on it
// (sbmm-compute/src/gwater.rs `flow`), each an arrow every so often and, while
// water is let to move, a run of light down it.
//
// A line is drawn a piece at a time, each piece a quad as wide on the glass
// whatever it is seen from. It lies on the table, under the ground, and is
// laid over the picture of the ground as the wells are.
//
// `common.wgsl` is prepended.

@group(0) @binding(1) var D: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) at: vec2<f32>,                    // pixels across the line from its middle; feet along it from where it begins
    @location(1) @interpolate(flat) kin: vec4<f32>, // the line's length, feet; 1 where it comes from the impoundment; 1 where it comes to the lake; where along it the light is, 0 to 1
    @location(2) ft: f32,                          // feet along it to a pixel
    @location(3) vz: f32,
}

const HALF: f32 = 6.0;   // pixels either side that a piece has room for

@vertex
fn vs(@location(0) corner: vec2<f32>, @location(1) a: vec4<f32>, @location(2) b: vec4<f32>, @location(3) kin: vec4<f32>) -> VOut {
    var o: VOut;
    let p = G.view_proj * vec4<f32>(a.xy, a.z * G.hq.w, 1.0);
    let q = G.view_proj * vec4<f32>(b.xy, b.z * G.hq.w, 1.0);
    if (p.w < 1.0 || q.w < 1.0) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); return o; }
    let size = G.fog.zw;
    let s = (q.xy / q.w - p.xy / p.w) * 0.5 * size;
    let long = max(length(s), 1e-3);
    let along = s / long;
    let half = HALF * G.misc.x;
    // (a piece runs on past its ends by half a pixel, so that two meet with no gap)
    let e = corner.x * 0.5 + 0.5;
    let c = mix(p, q, e);
    let off = vec2<f32>(-along.y, along.x) * corner.y * half + along * corner.x * 0.5;
    o.pos = vec4<f32>(c.xy + off * 2.0 / size * c.w, c.z, c.w);
    o.at = vec2<f32>(corner.y * HALF, mix(a.w, b.w, e));
    o.kin = kin;
    o.ft = (b.w - a.w) / long * G.misc.x;
    o.vz = mix(dot(vec3<f32>(a.xy, a.z * G.hq.w) - G.eye.xyz, G.cam_f.xyz), dot(vec3<f32>(b.xy, b.z * G.hq.w) - G.eye.xyz, G.cam_f.xyz), e);
    return o;
}

// how much of a pixel something `d` pixels from its edge covers (less than 0: inside it)
fn cover(d: f32) -> f32 { return clamp(0.5 - d, 0.0, 1.0); }

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    let ground = abs(found(textureLoad(D, there(i.pos.xy), 0).r));
    // over the sky there is nothing to be under
    if (ground <= 0.0) { discard; }
    let far = i.kin.y;
    let lake = i.kin.z;
    let v = abs(i.at.x);
    // an arrow to about a hundred pixels, at the same places of the line however near it is looked at
    let every = exp2(round(log2(max(i.ft * 105.0, 30.0))));
    let u = (fract(i.at.y / every + 0.5) - 0.5) * every / max(i.ft, 1e-4);   // pixels past the middle of an arrow
    let room = step(every * 0.2, i.at.y) * step(i.at.y, i.kin.x - every * 0.1);
    let thick = mix(0.85, 1.15, far);
    let line = cover(v - thick);
    // a barb each side, laid back from its point
    let back = 4.6 - u;
    let barb = cover(abs(v - back * 0.82) * 0.77 - thick) * step(-0.5, back) * cover(back - 6.0) * room;
    let ink = max(line, barb);
    let edge = max(cover(v - thick - 1.3), cover(abs(v - back * 0.82) * 0.77 - thick - 1.2) * step(-1.5, back) * cover(back - 7.0) * room);
    // the light running down it
    var lit = 0.0;
    if (G.solid.y >= 0.0) {
        let run = max(every * 1.5, 60.0);
        let t = fract(i.kin.w + i.at.y / run - G.solid.y * 0.22);
        lit = pow(t, 7.0);
    }
    // it comes in where it begins and goes out where it ends
    let ends = smoothstep(0.0, 1.0, i.at.y / max(i.ft * 14.0, 1.0)) * mix(smoothstep(0.0, 1.0, (i.kin.x - i.at.y) / max(i.ft * 30.0, 1.0)), 1.0, lake);
    let hue = mix(vec3<f32>(0.62, 0.86, 0.98), vec3<f32>(1.0, 0.48, 0.08), far);
    var col = mix(hue, mix(vec3<f32>(1.0), vec3<f32>(1.0, 0.86, 0.55), far), lit);
    let near = exp(min(ground - i.vz, 0.0) / 300.0);
    let whole = mix(0.62, 1.0, far) * mix(0.62, 1.0, lake) * ends * mix(0.7, 1.0, near);
    let a = min(ink * mix(0.78, 1.0, lit), 1.0) * whole;
    let d = edge * 0.62 * whole;
    // light over its own dark edge
    return vec4<f32>(encode(col) * a, a + d * (1.0 - a));
}
