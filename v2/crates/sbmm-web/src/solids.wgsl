// Buildings, standing on the ground: a mesh made when the pack was built
// (sbmm-core/src/solids.rs), every corner a place, the way its face looks and a
// colour. Drawn with the ground, against its depth, as the trees are, and like
// them let in as the view tilts: straight down, the photograph shows every roof.
//
// `common.wgsl` is prepended.

struct SOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) rgb: vec4<f32>) -> SOut {
    let world = vec3<f32>(p.xy, p.z * G.hq.w);
    var o: SOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    // a direction on a shape made taller: divided by the stretch
    o.n = normalize(vec3<f32>(n.xy, n.z / G.hq.w));
    o.col = pow(rgb.rgb, vec3<f32>(2.2));
    return o;
}

struct SFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a building is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: SOut) -> SFrag {
    let dots = fract(52.9829189 * fract(dot(floor(i.pos.xy), vec2<f32>(0.06711056, 0.00583715))));
    if (dots >= G.solid.x || in_cut(i.world.xy)) { discard; }   // (a roof over the cut goes with the ground)
    let n = normalize(i.n);
    let amb = G.sun.w;
    let lit = amb + (1.0 - amb) * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15);
    var col = i.col * min(lit, 1.25);
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
    var o: SFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    // (how far it is, below zero: no layer is laid on it, and a hole's column behind it is seen through it)
    o.depth = vec4<f32>(-dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}
