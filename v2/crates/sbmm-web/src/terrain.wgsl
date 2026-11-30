// The ground: one grid mesh, drawn once per patch, displaced on the GPU.
//
// Heights are the survey's own 16-bit integers (see sbmm-core/src/height.rs),
// read with textureLoad — never filtered by the sampler — so the ground that is
// drawn is the ground that is analysed. Every pyramid level lives in ONE atlas
// texture; `lvl[l]` says where level l sits in it.
//
// Written to the subset both backends take (WebGPU, and WebGL2 through naga):
// no compute, no storage buffers, integer textures read by coordinate.

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,   // xyz origin-relative; w = visibility range of level 0, ft
    grid: vec4<f32>,  // xy = node (0,0) origin-relative; z = cell ft; w = vertical scale
    zq: vec4<f32>,    // x = zmin - origin.z; y = step; z = morph start (0..1); w = quads a patch side
    sun: vec4<f32>,   // xyz = towards the sun; w = ambient
    misc: vec4<f32>,  // x = top level; y = 1 when the target is not sRGB; z = tint by level; w = drape on
    drape: vec4<f32>, // xy = image south-west corner, origin-relative; zw = 1 / image size in ft
    lvl: array<vec4<u32>, 12>,
}

@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var H: texture_2d<u32>;
@group(0) @binding(2) var ortho: texture_2d<f32>;
@group(0) @binding(3) var ortho_s: sampler;

fn hq(n: vec2<i32>, l: u32) -> u32 {
    let o = G.lvl[l];
    let c = clamp(n, vec2<i32>(0), vec2<i32>(o.zw) - vec2<i32>(1));
    return textureLoad(H, vec2<i32>(o.xy) + c, 0).r;
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) valid: f32,
    @location(2) lod: f32,
}

@vertex
fn vs(@location(0) uv: vec2<f32>, @location(1) inst: vec4<u32>) -> VOut {
    let l = inst.w;
    let s = f32(1u << l);                       // level-0 cells per cell of this level
    let n0 = vec2<i32>(inst.xy >> vec2<u32>(l)) + vec2<i32>(uv);
    let cell = G.grid.z;

    // where this vertex is before any morph, to measure its distance from the eye
    let q0 = hq(n0, l);
    let z0 = (G.zq.x + (f32(q0) - 1.0) * G.zq.y) * G.grid.w;
    let p0 = vec3<f32>(G.grid.xy + vec2<f32>(n0) * s * cell, z0);
    let r = G.eye.w * s;
    let m0 = mix(r * 0.5, r, G.zq.z);
    var k = clamp((distance(G.eye.xyz, p0) - m0) / (r - m0), 0.0, 1.0);
    if (f32(l) >= G.misc.x) { k = 0.0; }        // nothing coarser to morph into

    // an odd vertex slides onto its even neighbour: at k = 1 this patch IS the next level
    let odd = fract(vec2<f32>(n0) * 0.5) * 2.0;
    let nm = vec2<f32>(n0) - odd * k;
    let b = vec2<i32>(floor(nm));
    let f = nm - vec2<f32>(b);
    let q00 = hq(b, l);
    let q10 = hq(b + vec2<i32>(1, 0), l);
    let q01 = hq(b + vec2<i32>(0, 1), l);
    let q11 = hq(b + vec2<i32>(1, 1), l);
    let h = mix(mix(f32(q00), f32(q10), f.x), mix(f32(q01), f32(q11), f.x), f.y);
    // a cell that touches NoData is not ground
    var ok = f32(q00 != 0u);
    if (f.x > 0.0) { ok = ok * f32(q10 != 0u); }
    if (f.y > 0.0) { ok = ok * f32(q01 != 0u); }
    if (f.x > 0.0 && f.y > 0.0) { ok = ok * f32(q11 != 0u); }

    let z = (G.zq.x + (h - 1.0) * G.zq.y) * G.grid.w;
    let p = vec3<f32>(G.grid.xy + nm * s * cell, z);

    var o: VOut;
    o.pos = G.view_proj * vec4<f32>(p, 1.0);
    o.world = p;
    o.valid = ok;
    o.lod = f32(l) + k;
    return o;
}

fn ramp(t: f32) -> vec3<f32> {
    let a = vec3<f32>(0.20, 0.33, 0.22);
    let b = vec3<f32>(0.55, 0.52, 0.34);
    let c = vec3<f32>(0.62, 0.50, 0.40);
    let d = vec3<f32>(0.90, 0.88, 0.84);
    if (t < 0.33) { return mix(a, b, t / 0.33); }
    if (t < 0.66) { return mix(b, c, (t - 0.33) / 0.33); }
    return mix(c, d, (t - 0.66) / 0.34);
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    if (i.valid < 0.999) { discard; }
    var n = normalize(cross(dpdx(i.world), dpdy(i.world)));
    if (n.z < 0.0) { n = -n; }
    let lit = G.sun.w + (1.0 - G.sun.w) * max(dot(n, G.sun.xyz), 0.0) * 1.25;

    var base = ramp(clamp((i.world.z / G.grid.w - G.zq.x - 20.0) / 900.0, 0.0, 1.0));
    let duv = (i.world.xy - G.drape.xy) * G.drape.zw;
    let photo = textureSample(ortho, ortho_s, vec2<f32>(duv.x, 1.0 - duv.y)).rgb;
    if (G.misc.w > 0.5 && duv.x >= 0.0 && duv.x <= 1.0 && duv.y >= 0.0 && duv.y <= 1.0) {
        base = photo;
    }
    var c = base * lit;
    if (G.misc.z > 0.5) {
        let t = fract(i.lod * 0.5);
        c = mix(c, vec3<f32>(t * 2.0, 0.4, 1.0 - t), 0.35);
    }
    if (G.misc.y > 0.5) { c = pow(c, vec3<f32>(1.0 / 2.2)); }
    return vec4<f32>(c, 1.0);
}
