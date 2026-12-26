// The sky: one triangle over the whole view, drawn where nothing else was.
// `common.wgsl`, `light.wgsl` and `clouds.wgsl` are prepended.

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

struct SkyFrag {
    @location(0) color: vec4<f32>,
    // the second target is the ground's depth: over the sky there is none (WebGL2
    // cannot mask one target of a pass, so the sky writes the zero itself)
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: SkyOut) -> SkyFrag {
    let ndc = unshift(i.ndc);
    let d = normalize(G.cam_f.xyz + G.cam_r.xyz * ndc.x + G.cam_u.xyz * ndc.y);
    cloud_start = screen(i.pos.xy);
    var o: SkyFrag;
    o.color = vec4<f32>(encode(sky(d)), 1.0);
    o.depth = vec4<f32>(0.0);
    return o;
}
