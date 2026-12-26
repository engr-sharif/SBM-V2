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
    roads: vec4<f32>, // where the map of the roads lies: xy = its first node (south-west), relative to the view's origin; z = 1 / its cell (0 = the same)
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

// The page table's entry for a point of this ground (feet from its lattice origin) at a level
// of the table (0 = the finest): 0 when nothing covers it.
fn page(at: vec2<f32>, li: f32) -> u32 {
    let side = i32(S.img.z) >> u32(li);
    let tc = vec2<i32>(floor(at / (256.0 * exp2(S.img.x + li))));
    if (tc.x < 0 || tc.y < 0 || tc.x >= side || tc.y >= side) { return 0u; }
    return textureLoad(T, tc, i32(li)).r;
}
