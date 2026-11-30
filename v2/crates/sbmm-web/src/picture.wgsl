// A picture on the ground: a drawing sheet, laid where it was registered.
//
// Like every layer it follows nothing vertex by vertex (decal.wgsl has the
// idea). The picture's rectangle is a BOX standing through the whole height of
// the survey, drawn by the faces the view leaves it through; each fragment
// looks up the ground at its pixel, and asks where in the rectangle THAT point
// is. So a sheet lies exactly on the ground at every level of detail, a hill in
// front hides it, and in plan it is simply the sheet.
//
// The picture arrives premultiplied, in the photograph's own space.
// `common.wgsl` is prepended.

struct Pic {
    rect: vec4<f32>,   // x0, y0, x1, y1, relative to the pack origin
    opts: vec4<f32>,   // x = the layer's opacity
}

@group(0) @binding(1) var D: texture_2d<f32>;   // feet along the view to the ground at each pixel; 0 = sky
@group(0) @binding(2) var<uniform> P: Pic;
@group(0) @binding(3) var T: texture_2d<f32>;
@group(0) @binding(4) var T_s: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) clip: vec4<f32>,
}

@vertex
fn vs(@location(0) c: vec3<f32>) -> VOut {
    // from under the lowest surveyed ground to over the highest
    let z = mix(G.wear.z - 300.0, G.wear.w + 300.0, c.z) * G.hq.w;
    var o: VOut;
    o.pos = G.view_proj * vec4<f32>(mix(P.rect.xy, P.rect.zw, c.xy), z, 1.0);
    o.clip = o.pos;
    return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    let vz = textureLoad(D, vec2<i32>(i.pos.xy), 0).r;
    let ndc = i.clip.xy / i.clip.w;
    let p = G.eye.xyz + (G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y) * vz;
    let uv = (p.xy - P.rect.xy) / (P.rect.zw - P.rect.xy);
    // sampled before anything is thrown away: the level it is read at comes from its neighbours
    let c = textureSample(T, T_s, vec2<f32>(uv.x, 1.0 - uv.y));
    if (vz <= 0.0 || uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0 || c.a < 0.004) { discard; }
    let rgb = pow(c.rgb / c.a, vec3<f32>(2.2));
    let k = c.a * P.opts.x;
    return vec4<f32>(encode(rgb) * k, k);   // premultiplied
}
