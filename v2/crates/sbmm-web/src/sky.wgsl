// The sky: one triangle over the whole view, drawn where nothing else was.

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    var o: SkyOut;
    o.pos = vec4<f32>(p, 0.0, 1.0);   // depth 0 is the far plane (reverse-Z)
    o.ndc = p;
    return o;
}

@fragment
fn fs(i: SkyOut) -> @location(0) vec4<f32> {
    let d = normalize(G.cam_f.xyz + G.cam_r.xyz * i.ndc.x + G.cam_u.xyz * i.ndc.y);
    return vec4<f32>(encode(sky(d)), 1.0);
}
