// Trees, standing on the ground: one small mesh a form and level of detail,
// drawn once for every tree of a cell of ground (sbmm-core/src/trees.rs has the
// shapes and the table).
//
// A mesh is in the tree's own space — stem at the origin, ground at z 0, top at
// z 1, the crown's widest point one unit out — and is given its tree's height,
// the radius the lidar measured for its crown, and a turn about its stem that
// is its own, here. The trunk's width is not the crown's: it is what a tree of
// that height has.
//
// They are solid: drawn with the ground, in its pass, against its depth. What
// is laid ON the ground (a boundary, a pipe) is hidden by a tree in front of
// it, because a tree writes "no ground here" where the ground wrote how far it
// is. In a plan view the photograph already shows every tree, from above; so
// they fade in as the view tilts (`G.solid.x`), through a screen of dots.
//
// `common.wgsl` is prepended.

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) sp: vec2<f32>,
      @location(3) at: vec4<f32>, @location(4) r: f32, @location(5) tint: vec4<f32>) -> TOut {
    let a = tint.w * 6.2831853;
    let rot = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    // (the lidar's radius is the crown's farthest reach; a crown drawn that wide everywhere is too full)
    let wide = mix(max(0.35, 0.028 * at.w), max(r * 0.9, 1.0), sp.y);
    let tall = at.w * G.hq.w;
    let world = vec3<f32>(at.xy + (rot * p.xy) * wide, at.z * G.hq.w + p.z * tall);
    var o: TOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    // a tree that stood where the ground is cut open is taken away with it
    if (in_cut(at.xy)) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    o.world = world;
    // a direction on a stretched shape: divided by the stretch, not multiplied
    o.n = normalize(vec3<f32>((rot * n.xy) / wide, n.z / tall));
    let bark = vec3<f32>(0.105, 0.078, 0.058);
    o.col = mix(bark, pow(tint.rgb, vec3<f32>(2.2)), sp.y) * sp.x;
    return o;
}

struct TFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a tree is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: TOut) -> TFrag {
    let dots = fract(52.9829189 * fract(dot(floor(i.pos.xy), vec2<f32>(0.06711056, 0.00583715))));
    if (dots >= G.solid.x) { discard; }
    let n = normalize(i.n);
    let amb = G.sun.w;
    // leaves let light through: the far side of a crown is not as dark as the far side of a wall
    let lit = amb * 0.85 + (1.0 - amb) * max((dot(n, G.sun.xyz) + 0.25) / 1.25, 0.0) / max(G.sun.z, 0.15);
    var col = i.col * min(lit, 1.1);
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze(), (1.0 - exp(-far * G.fog.x)) * 0.85);
    var o: TFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    // (how far it is, below zero: no layer is laid on it, and a hole's column behind it is seen through it)
    o.depth = vec4<f32>(-dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}
