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
// `common.wgsl`, `source.wgsl` and `fabric.wgsl` are prepended; `grain`, `speck` and `nap` are
// the ground's (terrain.wgsl).

// how much of something `len` feet across is put in: none of it where the photograph (`texel` feet a pixel) has it
// already, and none where the view's own pixels (`px`) are too large for it
fn fits(len: f32, px: f32, texel: f32) -> f32 {
    return (1.0 - smoothstep(texel * 2.5, texel * 6.0, len)) * smoothstep(px * 1.3, px * 3.2, len);
}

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

// loose stone on it, up to an inch or two across; `worn` = pressed flat. About 0 on the mean.
fn loose(xy: vec2<f32>, px: f32, texel: f32, worn: f32) -> f32 {
    let near = smoothstep(1.0, 3.0, texel / px);
    if (near <= 0.0) { return 0.0; }
    let a = cloth(ROCK, xy, vec2<f32>(0.6216, 0.7833), 2.3);
    let b = cloth(EARTH, xy + 5.3, vec2<f32>(0.8253, -0.5646), 3.1);
    let f = mix(a, b, clamp(0.55 + worn * 0.5 + (b.z - a.z) * 1.2, 0.0, 1.0));
    // (quietly: the photograph beside it is dust, and a road that stood out of it as cobbles would be no road here)
    return (raked(f.xy) * 0.24 + f.w * 0.42) * near * (1.0 - 0.45 * worn);
}

// asphalt: its stones, small and set in it, most of them its own dark; `worn` = polished
fn asphalt(xy: vec2<f32>, px: f32, texel: f32, worn: f32) -> f32 {
    let near = smoothstep(1.0, 3.0, texel / px);
    if (near <= 0.0) { return 0.0; }
    let a = cloth(TARMAC, xy, vec2<f32>(1.0, 0.0), 3.6);
    let b = cloth(TARMAC, xy + 7.7, vec2<f32>(0.2675, 0.9636), 2.7);
    let f = mix(a, b, smoothstep(-0.16, 0.16, grain(xy / 5.0 + 9.0).z));
    return (raked(f.xy) * 0.20 + f.w * 0.75) * near * (1.0 - 0.35 * worn);
}

// how much of the ground at a place is growing, by the photograph's own green
fn green(photo: vec3<f32>) -> f32 {
    return smoothstep(0.025, 0.060, (photo.g - max(photo.r, photo.b)) / (photo.r + photo.g + photo.b + 1e-4));
}

// What the ground at a place is multiplied by where it is a road or beside one, and what `nap_of` says anywhere else.
// `k` is its kind and `photo` what the photograph has there.
fn road_look(k: u32, xy: vec2<f32>, px: f32, texel: f32, photo: vec3<f32>) -> f32 {
    let r = road(xy);
    if (k != PAVED && k != GRAVEL && r.made != TRACK) { return nap_of(k, xy, px, texel); }
    // (green where the map says gravel is a verge that has grown over it, or never was one)
    let growth = green(photo);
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
        var worn = 0.3;
        if (r.made != 0u) {
            // two wheels to a lane; a narrow road is one lane down its middle
            let lane = select(abs(r.across), abs(abs(r.across) - r.half * 0.5), r.half > 8.5);
            worn = 1.0 - smoothstep(0.5, 1.7, abs(lane - 2.7));
        }
        s += asphalt(xy, px, texel, worn) + grain(xy / 0.42 + 13.0).z * fits(0.42, px, texel) * 0.11 + grain(xy / 1.3 + 21.0).z * fits(1.3, px, texel) * 0.05;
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
