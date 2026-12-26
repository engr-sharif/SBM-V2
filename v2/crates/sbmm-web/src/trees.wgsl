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

// a cluster of leaves on the left half, a branch of needles on the right: r = how much of a pixel is leaf, g = how light
// it is (a half: as its tree). Only a tree drawn in leaf has cards that read it.
@group(0) @binding(1) var F: texture_2d<f32>;
@group(0) @binding(2) var F_s: sampler;

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) col: vec3<f32>,
    @location(3) foot: vec3<f32>,   // where it stands; z = feet this point of it is above that
    @location(4) card: vec3<f32>,   // where on its card, and which half of the picture that is (0: this is no card)
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) sp: vec2<f32>,
      @location(3) at: vec4<f32>, @location(4) r: f32, @location(5) tint: vec4<f32>, @location(6) uv: vec2<f32>) -> TOut {
    let a = tint.w * 6.2831853;
    let rot = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    // (the lidar's radius is the crown's farthest reach; a crown drawn that wide everywhere is too full)
    let wide = mix(max(0.35, 0.028 * at.w), max(r * 0.9, 1.0), min(sp.y, 1.0));
    let tall = at.w * G.hq.w;
    let world = vec3<f32>(at.xy + (rot * p.xy) * wide, at.z * G.hq.w + p.z * tall);
    var o: TOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    // a tree that stood where the ground is cut open is taken away with it
    if (in_cut(at.xy)) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    o.world = world;
    o.foot = vec3<f32>(at.xy, p.z * at.w);
    // a direction on a stretched shape: divided by the stretch, not multiplied
    o.n = normalize(vec3<f32>((rot * n.xy) / wide, n.z / tall));
    let bark = vec3<f32>(0.105, 0.078, 0.058);
    o.col = mix(bark, pow(tint.rgb, vec3<f32>(2.2)), min(sp.y, 1.0)) * sp.x;
    o.card = vec3<f32>(clamp(uv, vec2<f32>(0.02), vec2<f32>(0.98)), max(sp.y - 1.0, 0.0));
    return o;
}

struct TFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a tree is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: TOut) -> TFrag {
    let dots = screen(i.pos.xy);
    let leaf = textureSample(F, F_s, vec2<f32>((i.card.x + step(1.5, i.card.z)) * 0.5, i.card.y));
    if (dots >= G.solid.x) { discard; }
    var fleck = 1.0;
    if (i.card.z > 0.5) {
        // a pixel is leaf or it is not; which of the half-and-half ones are changes each time a view at rest is
        // drawn, so that there an edge is as fine as the leaf's own
        var least = 0.40;
        if (G.jit.z > 1.5) { least = 0.10 + 0.80 * fract(dots * 7.0 + G.jit.z * 0.7548777); }
        if (leaf.r < least) { discard; }
        fleck = leaf.g * 1.9922;
    }
    let n = normalize(i.n);
    let amb = G.sun.w;
    // leaves let light through: the far side of a crown is not as dark as the far side of a wall
    let stands = light_at(i.foot.xy);
    // the foot of a crown is in the crown's own shade
    let sky_share = amb * 0.85 * mix(1.0, stands.y, G.full.w) * mix(0.72, 1.0, clamp(i.foot.z / 14.0, 0.0, 1.0));
    let lit = sky_share + (1.0 - amb) * past_hills(stands, i.foot.z) * past_clouds(i.world) * max((dot(n, G.sun.xyz) + 0.25) / 1.25, 0.0) / max(G.sun.z, 0.15);
    // light comes through a leaf that has the sun behind it
    let v = normalize(i.world - G.eye.xyz);
    let through = pow(max(dot(v, G.sun.xyz), 0.0), 3.0) * 0.45 * step(0.5, i.card.z);
    var col = i.col * fleck * (min(lit, 1.15) * hue(1.0 - sky_share / max(lit, 0.001)) + through * hue(1.0) * vec3<f32>(1.0, 1.05, 0.45));
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    var o: TFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    // (how far it is, below zero: no layer is laid on it, and a hole's column behind it is seen through it)
    o.depth = vec4<f32>(-dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}

// the same tree as the sun sees it: only its depth is kept
@vertex
fn vs_sun(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) sp: vec2<f32>,
          @location(3) at: vec4<f32>, @location(4) r: f32, @location(5) tint: vec4<f32>, @location(6) uv: vec2<f32>) -> @builtin(position) vec4<f32> {
    let a = tint.w * 6.2831853;
    let rot = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    let wide = mix(max(0.35, 0.028 * at.w), max(r * 0.9, 1.0), min(sp.y, 1.0));
    if (in_cut(at.xy)) { return vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    return G.sun_proj * vec4<f32>(at.xy + (rot * p.xy) * wide, (at.z + p.z * at.w) * G.hq.w, 1.0);
}
