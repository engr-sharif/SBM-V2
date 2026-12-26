// A ROAD FROM BESIDE IT. The photograph's pixels are half a foot across: from
// standing height a road in it is a blur. This puts back what a paved road and
// a gravel one have in the sizes the photograph has no room for, as something
// the photograph is multiplied by — about 1 on the mean, so a road is no
// lighter or darker for it, and nothing here has a colour of its own.
//
// NOTHING A PHOTOGRAPH COULD SHOW IS ADDED: no markings, no patches, no wheel
// tracks. Where the wheels run is told by the stones being worn there. What is
// larger than a pixel of it — a painted line, a pothole, the ruts that can be
// seen from the air — is the photograph's own.
//
// Where a road is and which way it runs is from the edges EA drew (sbmm-core's
// `roads`: an 8-ft map). A paved edge EA drew is where the asphalt stops, to a
// foot or so, and is drawn as one; a gravel road's is where somebody took the
// road to be when it was surveyed, and it has spread since: there the
// photograph says what is gravel, and the edges only which way it runs.
//
// `common.wgsl` and `source.wgsl` are prepended; `grain`, `speck` and `nap` are
// the ground's (terrain.wgsl).

struct Road {
    across: f32,      // feet to the right of its middle, looking along `way`
    half: f32,        // half its width
    way: vec2<f32>,
    sure: f32,        // 0 to 1: how much of the map round the place is of this road; what is drawn by it stops there by degrees
    made: u32,        // 0 = there is no road here, or no saying which way it runs
}

const KERBED: u32 = 2u;   // paved, with a kerb
const TRACK: u32 = 3u;    // gravel

fn road_node(n: vec2<i32>) -> vec4<u32> {
    let size = vec2<i32>(textureDimensions(WAYS));
    if (n.x < 0 || n.y < 0 || n.x >= size.x || n.y >= size.y) { return vec4<u32>(0u); }
    return textureLoad(WAYS, n, 0);
}

// the road at a place: mixed between the four nodes round it that are of the same road as the nearest
fn road(xy: vec2<f32>) -> Road {
    var r = Road(0.0, 0.0, vec2<f32>(1.0, 0.0), 0.0, 0u);
    if (S.roads.z <= 0.0) { return r; }
    let p = (xy - S.roads.xy) * S.roads.z;
    let first = road_node(vec2<i32>(floor(p + 0.5)));
    if (first.w == 0u) { return r; }
    let a0 = f32(first.z) * 0.012271846;   // pi / 256
    let dir = vec2<f32>(cos(a0), sin(a0));
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    var sum = vec3<f32>(0.0);
    var way = vec2<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let c = vec2<i32>(k & 1, k >> 1u);
        let b = road_node(i + c);
        if (b.w != first.w) { continue; }
        let a = f32(b.z) * 0.012271846;
        let d = vec2<f32>(cos(a), sin(a));
        let turn = dot(d, dir);
        if (abs(turn) < 0.8) { continue; }
        let w = mix(1.0 - f.x, f.x, f32(c.x)) * mix(1.0 - f.y, f.y, f32(c.y));
        // (a road has no front: the same way round for all four)
        let s = sign(turn);
        sum += w * vec3<f32>(1.0, (f32(b.x) - 128.0) * 0.25 * s, f32(b.y) * 0.25);
        way += w * s * d;
    }
    if (sum.x <= 0.001) { return r; }
    r.across = sum.y / sum.x;
    r.half = sum.z / sum.x;
    r.way = normalize(way);
    r.sure = smoothstep(0.55, 0.98, sum.x);
    r.made = first.w;
    return r;
}

// how much of something `len` feet across is put in: none of it where the photograph (`texel` feet a pixel) has it
// already, and none where the view's own pixels (`px`) are too large for it
fn fits(len: f32, px: f32, texel: f32) -> f32 {
    return (1.0 - smoothstep(texel * 2.5, texel * 6.0, len)) * smoothstep(px * 1.3, px * 3.2, len);
}

// Stones `len` feet from one to the next, each a tone of its own, lit from the photograph's sun and dark between: about 0
// on the mean. `worn` = pressed flat.
fn stones(xy: vec2<f32>, len: f32, worn: f32) -> f32 {
    // (pushed about by lumps two stones across, and one in five of them missing, or they would stand in ranks)
    let far = xy / (len * 2.3);
    let p = xy / len + 1.7 * vec2<f32>(grain(far).z, grain(far + 19.0).z);
    let row = floor(p.y);
    let q = vec2<f32>(p.x + 0.5 * (row - 2.0 * floor(row * 0.5)) + 0.37 * speck(vec2<f32>(row, 7.0)), p.y);
    let c = floor(q);
    let size = 0.34 + 0.15 * speck(c + 11.0);
    let mid = vec2<f32>(size) + (1.0 - 2.0 * size) * vec2<f32>(speck(c + 23.0), speck(c + 41.0));
    let d = (fract(q) - mid) / size;
    // not round: longer one way, whichever that is
    let turn = speck(c + 67.0) * 3.14159;
    let ax = vec2<f32>(cos(turn), sin(turn));
    let e = length(vec2<f32>(dot(d, ax) * 0.92, dot(d, vec2<f32>(-ax.y, ax.x)) * 1.18));
    let on = (1.0 - smoothstep(0.78, 1.04, e)) * step(0.2, speck(c + 101.0));
    let tone = (speck(c + 89.0) - 0.5) * 0.85;
    let lit = dot(d, G.sun0.xy) / max(length(G.sun0.xy), 0.1) * 0.30 * (1.0 - 0.7 * worn);
    // (the stones cover COVERED of the ground: they are as much lighter as what is between is darker, over the whole of it)
    let deep = 0.085 * (1.0 - 0.6 * worn);
    return mix(-deep, deep * (1.0 - COVERED) / COVERED + tone * (1.0 - 0.35 * worn) + lit, on);
}
const COVERED: f32 = 0.333;

// how much of a pixel `px` feet across a line `w` feet wide takes up, `d` feet from its middle
fn line(d: f32, w: f32, px: f32) -> f32 {
    let at = abs(d);
    return clamp((min(at + px * 0.5, w * 0.5) - max(at - px * 0.5, -w * 0.5)) / px, 0.0, 1.0);
}

// feet from a place to the nearest of the cracks that part the ground into pieces some `len` feet across
fn cracks(xy: vec2<f32>, len: f32) -> f32 {
    let wander = grain(xy / 1.9 + 5.0).z * 0.5 + grain(xy / 0.45).z * 0.13;
    let p = (xy + vec2<f32>(wander, -wander)) / len;
    let i = floor(p);
    let f = p - i;
    var a = vec3<f32>(9.0, 0.0, 0.0);
    var b = vec3<f32>(9.0, 0.0, 0.0);
    for (var k = 0; k < 9; k++) {
        let c = vec2<f32>(f32(k % 3) - 1.0, f32(k / 3) - 1.0);
        let at = c + 0.15 + 0.7 * vec2<f32>(speck(i + c + 3.0), speck(i + c + 59.0)) - f;
        let d = dot(at, at);
        if (d < a.x) { b = a; a = vec3<f32>(d, at); } else if (d < b.x) { b = vec3<f32>(d, at); }
    }
    let between = b.yz - a.yz;
    return dot(0.5 * (a.yz + b.yz), between / max(length(between), 1e-3)) * len;
}

// What wheels leave: ridges `len` feet across that run the way the road does, wander a little and come and go. About 0
// on the mean. (They go by how far a place is from the road's middle, which is even along it round any bend.)
fn ridges(xy: vec2<f32>, r: Road, len: f32) -> f32 {
    let u = r.across + grain(xy / 13.0 + 31.0).z * 1.3 + grain(xy / 3.7 + 7.0).z * 0.28;
    let n = grain(vec2<f32>(u / len, dot(xy, vec2<f32>(0.017, 0.023)) + len * 90.0));
    let right = vec2<f32>(r.way.y, -r.way.x);
    return (n.x * dot(right, -G.sun0.xy) * 0.22 + n.z * 0.34) * smoothstep(-0.30, 0.18, grain(xy / 17.0 + 50.0).z) * r.sure;
}

// loose stone, over what lies under it: three sizes of it
fn loose(xy: vec2<f32>, px: f32, texel: f32, worn: f32) -> f32 {
    return stones(xy, 0.24, worn) * fits(0.24, px, texel) * 0.55
         + stones(vec2<f32>(xy.y, -xy.x) + 3.7, 0.105, worn) * fits(0.105, px, texel) * 0.62
         + stones(xy + 8.1, 0.045, worn) * fits(0.045, px, texel) * 0.50;
}

// What the ground at a place is multiplied by where it is a road or beside one, and what `nap_of` says anywhere else.
// `k` is its kind and `photo` what the photograph has there.
fn road_look(k: u32, xy: vec2<f32>, px: f32, texel: f32, photo: vec3<f32>) -> f32 {
    let r = road(xy);
    if (k != PAVED && k != GRAVEL && r.made != TRACK) { return nap_of(k, xy, px, texel); }
    // (green where the map says gravel is a verge that has grown over it, or never was one)
    let growth = smoothstep(0.025, 0.060, (photo.g - max(photo.r, photo.b)) / (photo.r + photo.g + photo.b + 1e-4));
    if (k != PAVED || r.made == TRACK) {
        // what it is without the road: the land cover's gravel is a band along each edge EA drew, whatever is there
        var bare = 1.0;
        if (k == GRAVEL || k == PAVED) { bare = mix(nap_of(BARE, xy, px, texel), nap_of(GRASS, xy, px, texel), growth); } else { bare = nap_of(k, xy, px, texel); }
        if (r.made != TRACK) { return bare; }
        let on = (1.0 - smoothstep(r.half + 1.0, r.half + 9.0, abs(r.across))) * (1.0 - growth) * r.sure;
        if (on <= 0.0) { return bare; }
        // the wheels have pressed it here and there along the way it runs
        let worn = 0.30 + 0.55 * smoothstep(-0.10, 0.16, grain(vec2<f32>((r.across + grain(xy / 19.0).z * 2.0) / 2.9, dot(xy, vec2<f32>(0.011, 0.013)))).z);
        let s = ridges(xy, r, 1.15) * fits(1.15, px, texel) * 0.9 + ridges(xy, r, 0.42) * fits(0.42, px, texel) * 0.7
              + loose(xy, px, texel, worn) + grain(xy / 1.7).z * 0.16 * fits(1.7, px, texel) + grain(xy / 0.55 + 3.0).z * 0.22 * fits(0.55, px, texel);
        return mix(bare, clamp(1.0 + s, 0.35, 1.8), on);
    }
    var in = 9.0;   // feet inside the asphalt's edge
    if (r.made != 0u) { in = r.half - abs(r.across) + (grain(xy / 2.3).z * 0.34 + grain(xy / 0.5 + 40.0).z * 0.16) * select(1.0, 0.3, r.made == KERBED); }
    var s = 0.0;
    if (in > -0.25 || r.made == KERBED) {
        // asphalt: its stones, small and set in it, most of them its own dark
        var worn = 0.3;
        if (r.made != 0u) {
            // two wheels to a lane; a narrow road is one lane down its middle
            let lane = select(abs(r.across), abs(abs(r.across) - r.half * 0.5), r.half > 8.5);
            worn = 1.0 - smoothstep(0.5, 1.7, abs(lane - 2.7));
        }
        s += stones(xy, 0.062, 0.45 + 0.4 * worn) * fits(0.062, px, texel) * (0.62 - 0.20 * worn);
        s += stones(vec2<f32>(xy.y, -xy.x) + 5.3, 0.030, 0.6) * fits(0.030, px, texel) * 0.42;
        s += grain(xy / 0.17).z * fits(0.17, px, texel) * (0.24 - 0.10 * worn) + stones(xy + 2.9, 0.14, 0.6) * fits(0.14, px, texel) * (0.30 - 0.12 * worn) + grain(xy / 0.42 + 13.0).z * fits(0.42, px, texel) * 0.11 + grain(xy / 1.3 + 21.0).z * fits(1.3, px, texel) * 0.05;
        // the seam where two lanes were laid, and what has cracked: here and there, and not wide
        let age = select(0.55, 1.0, r.made == KERBED);
        let near = 1.0 - smoothstep(0.05, 0.22, px);
        if (near > 0.0) {
            let where_ = smoothstep(0.02, 0.16, grain(xy / 41.0 + 3.0).z);
            // (in asphalt that is known to be: not in the pavement beside it, nor a yard)
            if (r.made != 0u && in > 0.4) { s -= line(cracks(xy, 9.5), 0.035 + 0.03 * speck(floor(xy / 3.0)), px) * where_ * 0.55 * age * near * r.sure; }
            if (r.made != 0u && r.half > 8.5) {
                let seam = r.across + grain(xy / 7.0 + 70.0).z * 0.22 + grain(xy / 0.9).z * 0.05;
                s -= line(seam, 0.045, px) * smoothstep(-0.10, 0.10, grain(xy / 23.0 + 11.0).z) * 0.50 * age * near * r.sure;
            }
        }
    }
    if (r.made != 0u && in < 1.5) {
        // where it stops: a face an inch or two high, lit or not as the photograph's sun has it, and dark at its foot
        let near = (1.0 - smoothstep(0.15, 0.7, px)) * r.sure;
        let out = vec2<f32>(r.way.y, -r.way.x) * sign(r.across);
        // (beside a kerb it is the gutter's joint, and nothing more)
        let face = line(in + 0.06, 0.16, px) * near * select(1.0, 0.0, r.made == KERBED);
        s += face * (0.40 * dot(out, G.sun0.xy) - 0.12);
        s -= line(in + 0.19, 0.14, px) * near * 0.42;
        if (in < 0.0 && r.made != KERBED) {
            // grit off it, thinner the further out
            let thick = r.sure * (1.0 - smoothstep(0.5, 6.0, -in)) * (1.0 - growth * 0.7);
            return clamp(mix(nap_of(select(BARE, GRASS, growth > 0.5), xy, px, texel), 1.0 + s + loose(xy, px, texel, 0.1), thick), 0.35, 1.8);
        }
    }
    // (the land cover's paving is a band along each edge EA drew, and takes in the grass beside it)
    let own = clamp(1.0 + s, 0.35, 1.7);
    if (growth > 0.0 && in < 2.0) { return mix(own, nap_of(GRASS, xy, px, texel), growth * (1.0 - smoothstep(0.0, 2.0, in))); }
    if (growth > 0.0 && r.made == 0u) { return mix(own, nap_of(GRASS, xy, px, texel), growth); }
    return own;
}
