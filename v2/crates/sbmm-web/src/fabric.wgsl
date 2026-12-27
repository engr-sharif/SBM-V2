// WHAT THE GROUND IS MADE OF, close to: grass lying, crumbs of earth, broken
// rock, asphalt, leaves (sbmm-core/src/fabric.rs makes the pictures and says
// what each number in them is). Every one is a shape and no colour: how the
// ground leans, speck by speck, and how light a speck is against those round
// it. What comes of it is what the photograph is multiplied by, 1 on the mean.
//
// ONLY WHAT THE PHOTOGRAPH HAS NO ROOM FOR. The broad picture is taken less its
// own copy at the size of the photograph's pixels, so that over one of those it
// comes to nothing; the fine one is all smaller than that. And what is smaller
// than a pixel of the VIEW is averaged away before it is read, by the picture's
// own smaller copies: from further off there is less of it, evenly, and none
// of it glitters.
//
// THE LIGHT IS THE SUN'S OF NOW, falling across it: a low sun rakes it.
//
// No picture is seen to repeat: the fine one is laid twice, turned and at
// another size, and which is on top goes by the lie of the ground a few yards
// across, the higher of the two standing out of the lower.
//
// `common.wgsl` and `source.wgsl` are prepended.

@group(0) @binding(10) var X: texture_2d_array<f32>;
@group(0) @binding(11) var X_s: sampler;

const FINE_FT: f32 = 4.0;     // (fabric.rs has the same)
const BROAD_FT: f32 = 26.0;
const LYING: i32 = 0;
const EARTH: i32 = 1;
const ROCK: i32 = 2;
const TARMAC: i32 = 3;
const LEAVES: i32 = 4;
const CLUMPS: i32 = 5;
const HUMPS: i32 = 6;

// feet of ground across a pixel of the view, to its right and down: set once a pixel, before any branch
var<private> SPAN_X: vec2<f32>;
var<private> SPAN_Y: vec2<f32>;

fn spun(v: vec2<f32>, by: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(dot(v, by), dot(v, vec2<f32>(-by.y, by.x)));
}

// One picture `feet` to a tile, turned `by`: xy = how the ground leans, east and north; z = how high it is, 0 to 1; w = how light, about 0.
fn cloth(which: i32, xy: vec2<f32>, by: vec2<f32>, feet: f32) -> vec4<f32> {
    let t = textureSampleGrad(X, X_s, spun(xy, by) / feet, which, spun(SPAN_X, by) / feet, spun(SPAN_Y, by) / feet);
    let l = t.xy * 2.0 - 1.0;
    return vec4<f32>(l.x * by - l.y * vec2<f32>(by.y, -by.x), t.z, t.w * 2.0 - 1.0);
}

// how the light falls on what leans so, against how it falls on the level: 0 on the mean
fn raked(lean: vec2<f32>) -> f32 {
    return -dot(lean, G.sun.xy) / max(G.sun.z, 0.40);
}

// The ground as made of a fine picture on a broad one, with `other` lying about in it in patches (or the same again). `rough` = how much of the light its shape takes, `toned` how much
// its own lights and darks, `broad` how much there is of the broad one. About 0.
fn made_of(fine: i32, other: i32, wide: i32, xy: vec2<f32>, px: f32, texel: f32, rough: f32, toned: f32, broad: f32) -> f32 {
    let by = vec2<f32>(0.9553, 0.2955);
    let b = cloth(wide, xy, by, BROAD_FT);
    let over = textureSampleLevel(X, X_s, spun(xy, by) / BROAD_FT, wide, log2(max(texel * 2.0 * 512.0 / BROAD_FT, 1.0)));
    let l = over.xy * 2.0 - 1.0;
    let whole = vec4<f32>(l.x * by - l.y * vec2<f32>(by.y, -by.x), 0.0, over.w * 2.0 - 1.0);
    var s = (raked(b.xy - whole.xy) * rough + (b.w - whole.w) * toned) * broad;
    // (the fine one only where there are pixels to spare for it)
    let near = smoothstep(1.0, 3.0, texel / px) * (1.0 - smoothstep(0.16, 0.45, px));
    if (near > 0.0) {
        let one = cloth(fine, xy, vec2<f32>(1.0, 0.0), FINE_FT);
        let two = cloth(other, xy + 11.7, vec2<f32>(-0.4161, 0.9093), FINE_FT * 1.31);
        let f = mix(one, two, clamp(select(0.15, 0.5, other == fine) + (b.z - 0.5) * 7.0 + (two.z - one.z) * 1.5, 0.0, 1.0));
        s += (raked(f.xy) * rough + f.w * toned) * near;
    }
    return s;
}

// what the photograph is multiplied by for it: nothing blacked out, nothing burnt out, and 1 where there is none
fn shaded(s: f32) -> f32 {
    return clamp(1.0 + s, 0.30, 1.90);
}
