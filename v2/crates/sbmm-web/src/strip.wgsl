// A section standing in the ground: a wall along a fence's line, from the
// ground down to the section's datum, with the section's own drawing on it.
// Its corners carry where on the drawing they are (the drawing's station and
// elevation scales, so a hole on the wall is where it is on the paper). Drawn
// with the ground, against its depth: what shows of it is what the cut along
// the line uncovers.
//
// `common.wgsl` is prepended.

@group(0) @binding(1) var pic: texture_2d<f32>;
@group(0) @binding(2) var pic_s: sampler;

struct WOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>) -> WOut {
    let world = vec3<f32>(p.xy, p.z * G.hq.w);
    var o: WOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    o.uv = uv;
    return o;
}

struct WFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a wall is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: WOut) -> WFrag {
    let c = textureSample(pic, pic_s, i.uv);
    if (c.a < 0.5) { discard; }
    // the drawing is paper: it is not lit, only hazed with distance like everything else
    var col = pow(c.rgb, vec3<f32>(2.2));
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    var o: WFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(off(dot(i.world - G.eye.xyz, G.cam_f.xyz)), 0.0, 0.0, 1.0);
    return o;
}
