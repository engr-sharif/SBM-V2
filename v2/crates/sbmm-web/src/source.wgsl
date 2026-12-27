// One ground's own bindings, for whatever is drawn from it: the terrain itself, and what grows on it.
//
// `common.wgsl` is prepended.

struct Source {
    hq: vec4<f32>,   // x = zmin; y = step; z = coarsest height level; w = 1 for the country around the survey
    img: vec4<f32>,  // x = finest image level; y = levels in the table; z = table side at the finest level; w = visibility range of a 1-ft level
    org: vec4<f32>,  // xy = this ground's lattice origin, relative to the view's; z = water level, feet (far below = none)
    pools: array<vec4<f32>, 4>, // the level of each body of still water, feet: number n (from 1) at [(n - 1) / 4][(n - 1) % 4]
    mids: array<vec4<f32>, 8>,  // the middle of each, two to a row, relative to the view's origin: where its own colour is read
    pool: vec4<f32>, // where the map of them lies: xy = its corner node, relative to the view's origin; z = 1 / its cell
    cov: vec4<f32>,  // xy = the coverage map's south-west node, relative to the view's origin; zw = 1 / its size in feet
    land: vec4<f32>, // where the land cover lies: xy = its north-west corner, relative to the view's origin; zw = 1 / the feet a cell is across and down (0 = it has not come, or this is not its ground)
    roads: vec4<f32>, // where the map of the roads lies: xy = its first node (south-west), relative to the view's origin; z = 1 / its cell (0 = the same); w = how much of what the ground is made of is shown (fabric.wgsl; 0 = it has not come)
}

@group(0) @binding(1) var H: texture_2d_array<u32>;
@group(0) @binding(2) var P: texture_2d_array<f32>;
@group(0) @binding(3) var P_s: sampler;
@group(0) @binding(4) var T: texture_2d<u32>;
@group(0) @binding(5) var<uniform> S: Source;
@group(0) @binding(6) var C: texture_2d<f32>;
@group(0) @binding(7) var W: texture_2d<u32>;   // which body of still water a place is in or beside, 0 = none

@group(0) @binding(8) var Q: texture_2d<u32>;   // the land cover's kinds, the north row first (sbmm-pack/src/rain.rs), 0 = none
@group(0) @binding(9) var WAYS: texture_2d<u32>;   // which way the roads run (sbmm-core/src/roads.rs), the south row first

const PAVED: u32 = 2u;
const ROOF: u32 = 3u;
const GRAVEL: u32 = 4u;
const WASTE: u32 = 5u;
const BARE: u32 = 6u;
const GRASS: u32 = 7u;
const WOODS: u32 = 8u;

// what the ground at a place is
fn kind(xy: vec2<f32>) -> u32 {
    if (S.land.z <= 0.0) { return 0u; }
    let p = vec2<i32>(floor(vec2<f32>(xy.x - S.land.x, S.land.y - xy.y) * S.land.zw));
    let size = vec2<i32>(textureDimensions(Q));
    if (p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y) { return 0u; }
    return textureLoad(Q, p, 0).r;
}

// ---- the road at a place, off the map of them (what is drawn by it: roads.wgsl)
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

// is there a road here or within some twenty feet
fn by_road(xy: vec2<f32>) -> bool {
    if (S.roads.z <= 0.0) { return false; }
    let n = vec2<i32>(floor((xy - S.roads.xy) * S.roads.z + 0.5));
    for (var k = 0; k < 9; k++) {
        if (road_node(n + vec2<i32>(k % 3 - 1, k / 3 - 1) * 2).w != 0u) { return true; }
    }
    return false;
}

// What grows at a place, or lies loose there: the land cover's kind — and a road's, all the way across it. (The land cover
// has a road by its edges, and the middle of a wide one down as grass.)
fn bed(xy: vec2<f32>, near: vec2<f32>) -> u32 {
    let r = road(xy);
    if (r.made != 0u && abs(r.across) < r.half) { return select(PAVED, GRAVEL, r.made == TRACK); }
    return kind(near);
}

// The page table's entry for a point of this ground (feet from its lattice origin) at a level
// of the table (0 = the finest): 0 when nothing covers it.
fn page(at: vec2<f32>, li: f32) -> u32 {
    let side = i32(S.img.z) >> u32(li);
    let tc = vec2<i32>(floor(at / (256.0 * exp2(S.img.x + li))));
    if (tc.x < 0 || tc.y < 0 || tc.x >= side || tc.y >= side) { return 0u; }
    return textureLoad(T, tc, i32(li)).r;
}
