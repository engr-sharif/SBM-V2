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

// No two trees of a form are the same shape: a crown is pushed about by waves some way across it, whose place is the
// tree's own (sbmm-core/src/trees.rs `warp` is the same, and says so). A plain crown is left as it is.
fn warp(p: vec3<f32>, seed: f32) -> vec3<f32> {
    let s = seed * 57.0;
    let w = vec3<f32>(sin(p.y * 2.1 + p.z * 3.3 + s) + 0.5 * sin(p.z * 7.1 - p.x * 2.9 + s * 1.7),
                      sin(p.x * 2.3 - p.z * 2.9 + s * 1.3) + 0.5 * sin(p.z * 6.3 + p.y * 3.1 + s * 2.3),
                      sin(p.x * 1.9 + p.y * 2.2 + s * 0.7));
    let out = min(length(p.xy), 0.4) * 2.5;
    return p + w * vec3<f32>(0.11, 0.11, 0.04 * min(p.z * 2.5, 1.0)) * out;
}

@vertex
fn vs(@location(0) p0: vec3<f32>, @location(1) n: vec3<f32>, @location(2) sp: vec2<f32>,
      @location(3) at: vec4<f32>, @location(4) r: f32, @location(5) tint: vec4<f32>, @location(6) uv: vec2<f32>) -> TOut {
    let a = tint.w * 6.2831853;
    let rot = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    var p = p0;
    if (sp.y > 0.5) { p = warp(p0, tint.w); }
    // (the lidar's radius is the crown's farthest reach; a crown drawn that wide everywhere is too full)
    let wide = mix(max(0.35, 0.028 * at.w), max(r * 0.9, 1.0), min(sp.y, 1.0));
    let tall = at.w * G.hq.w;
    var world = vec3<f32>(at.xy + (rot * p.xy) * wide, at.z * G.hq.w + p.z * tall);
    if (G.hq.x > 0.0) {
        // the wind: the whole tree leans from its foot, more the higher up; its leaves have a flutter of their own
        let lean = breeze(at.xy + vec2<f32>(tint.w * 40.0, 0.0)) * p.z * p.z * at.w * 0.016;
        let stir = sin(G.solid.z * 5.1 + p.x * 9.0 + p.y * 7.0 + tint.w * 31.0) * G.hq.x * 0.10 * step(0.5, sp.y) * p.z;
        world += vec3<f32>(lean, 0.0) + vec3<f32>(stir, -stir * 0.7, stir * 0.5);
    }
    var o: TOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    // a tree that stood where the ground is cut open is taken away with it
    if (in_cut(at.xy)) { o.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    o.world = world;
    o.foot = vec3<f32>(at.xy, p.z * at.w);
    // a direction on a stretched shape: divided by the stretch, not multiplied
    o.n = normalize(vec3<f32>((rot * n.xy) / wide, n.z / tall));
    let bark = vec3<f32>(0.105, 0.078, 0.058);
    // (`sp.y`: 0 the trunk, 1 the crown's dark inside, 1.25 a limb, 2 a card of leaves, 3 one of needles)
    let limb = abs(sp.y - 1.25) < 0.1;
    o.col = mix(bark, pow(tint.rgb, vec3<f32>(2.2)), select(min(sp.y, 1.0), 0.0, limb)) * sp.x;
    o.card = vec3<f32>(clamp(uv, vec2<f32>(0.02), vec2<f32>(0.98)), select(max(sp.y - 1.0, 0.0), 0.0, limb));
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
    // a card's own facing, before anything is thrown away (a derivative may not follow a discard)
    let own = cross(dpdx(i.world), dpdy(i.world));
    if (dots >= G.solid.x) { discard; }
    let near = distance(G.eye.xyz, i.world);
    var fleck = 1.0;
    if (i.card.z > 0.5) {
        // a card seen along its edge is a line and not leaves; and leaves a few feet off, with the eye in the crown, are
        // let through, or there would be nothing else to see
        let edge = abs(dot(own, i.world - G.eye.xyz)) / max(length(own) * near, 1e-6);
        if (edge < 0.10 + 0.10 * dots || near < 3.0 + 9.0 * dots) { discard; }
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
fn vs_sun(@location(0) p0: vec3<f32>, @location(1) n: vec3<f32>, @location(2) sp: vec2<f32>,
          @location(3) at: vec4<f32>, @location(4) r: f32, @location(5) tint: vec4<f32>, @location(6) uv: vec2<f32>) -> @builtin(position) vec4<f32> {
    let a = tint.w * 6.2831853;
    let rot = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    var p = p0;
    if (sp.y > 0.5) { p = warp(p0, tint.w); }
    let wide = mix(max(0.35, 0.028 * at.w), max(r * 0.9, 1.0), min(sp.y, 1.0));
    if (in_cut(at.xy)) { return vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    return G.sun_proj * vec4<f32>(at.xy + (rot * p.xy) * wide, (at.z + p.z * at.w) * G.hq.w, 1.0);
}
