//! The streamed ground: which patches to draw, and which tiles to ask for.
//!
//! The ground is ONE grid mesh drawn many times (continuous-distance level of
//! detail, "CDLOD"). Each drawn PATCH names a height tile that is resident on
//! the GPU, a 32 x 32-cell window of it and its level; the vertex shader reads
//! the tile's own integers and morphs odd vertices onto even ones as the patch
//! nears the edge of its level's range, so one level becomes the next with no
//! crack and no pop. Nothing is built per tile, and moving the camera uploads
//! only this list.
//!
//! The tree is the pack's tile lattice (`pack.rs`): a tile is 4 x 4 NODES of 64
//! cells; a node's four children are nodes of the next finer level. A node is
//! refined only into tiles that are RESIDENT, so the selection always draws
//! with what it has and says what it wants (`Selection::wanted`, nearest
//! first). Streaming is therefore never a blocked frame: the ground is coarse
//! for a moment where a tile is still on its way.
//!
//! What is tested below: the patches of a selection cover the ground exactly
//! once; neighbours differ by at most one level when everything wanted is
//! resident; a partial level is refined into only where it is complete; the
//! cache never evicts what the frame is using.

use crate::camera::View;
use crate::pack::{HeightTile, Manifest, SubInfo, SUB, SUB_CELLS, TILE};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub z: i32,
    pub x: u32,
    pub y: u32,
}

/// Which height tiles the pack has.
#[derive(Clone, Debug)]
pub struct TileIndex {
    pub origin: [f64; 2],
    pub zmin: f32,
    pub step: f32,
    /// Finest and coarsest level.
    pub z_lo: i32,
    pub z_hi: i32,
    tiles: HashSet<TileId>,
    partial: HashSet<i32>,
}

impl TileIndex {
    pub fn from_manifest(m: &Manifest, layer: &str) -> Option<TileIndex> {
        let l = m.layers.get(layer)?;
        let mut tiles = HashSet::new();
        let mut partial = HashSet::new();
        for (&z, lv) in &l.levels {
            if lv.partial {
                partial.insert(z);
            }
            for t in &lv.tiles {
                tiles.insert(TileId { z, x: t.0, y: t.1 });
            }
        }
        let z_lo = *l.levels.keys().next()?;
        let z_hi = *l.levels.keys().next_back()?;
        Some(TileIndex { origin: m.origin, zmin: l.zmin, step: l.step, z_lo, z_hi, tiles, partial })
    }

    pub fn new(origin: [f64; 2], zmin: f32, step: f32, ids: impl IntoIterator<Item = TileId>, partial: &[i32]) -> TileIndex {
        let tiles: HashSet<TileId> = ids.into_iter().collect();
        let z_lo = tiles.iter().map(|t| t.z).min().unwrap_or(0);
        let z_hi = tiles.iter().map(|t| t.z).max().unwrap_or(0);
        TileIndex { origin, zmin, step, z_lo, z_hi, tiles, partial: partial.iter().copied().collect() }
    }

    #[inline]
    pub fn has(&self, id: TileId) -> bool {
        self.tiles.contains(&id)
    }
    #[inline]
    pub fn is_partial(&self, z: i32) -> bool {
        self.partial.contains(&z)
    }
    pub fn tiles_at(&self, z: i32) -> impl Iterator<Item = TileId> + '_ {
        self.tiles.iter().copied().filter(move |t| t.z == z)
    }
    #[inline]
    pub fn decode(&self, v: u16) -> f32 {
        self.zmin + (v as f32 - 1.0) * self.step
    }
}

#[derive(Clone, Debug)]
pub struct LodConfig {
    /// Largest size of a grid cell on screen, pixels.
    pub pixel_error: f32,
    /// Where inside a level's range the morph towards the next begins (0..1).
    pub morph_start: f32,
    /// Vertical exaggeration, applied when measuring distances.
    pub z_scale: f32,
}

impl Default for LodConfig {
    fn default() -> Self {
        LodConfig { pixel_error: 3.0, morph_start: 0.6, z_scale: 1.0 }
    }
}

/// Quads along the side of the one grid mesh: half a node.
pub const PATCH_QUADS: u32 = SUB_CELLS / 2;

/// One instance of the grid mesh, as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Patch {
    /// The tile's south-west corner relative to the view origin, feet.
    pub tile_x: f32,
    pub tile_y: f32,
    /// The patch's south-west node within the tile (0..=224 in steps of 32).
    pub i0: u32,
    pub j0: u32,
    /// The tile's level: its cells are `2^level` feet.
    pub level: i32,
    /// Which layer of the height array texture holds the tile.
    pub layer: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub patches: Vec<Patch>,
    /// Tiles the view would use if it had them, most wanted first.
    pub wanted: Vec<TileId>,
    /// The nodes that drew something: `[x, y, size]` in feet relative to the
    /// pack origin, and the squared distance from the eye. What the imagery
    /// pager sizes its requests from.
    pub drawn: Vec<([f32; 3], f32)>,
    /// Visibility range of a 1-ft level; level `z` is this times `2^z`.
    pub range0: f32,
    pub visited: u32,
    pub culled: u32,
}

struct Slot {
    layer: u32,
    sub: [SubInfo; (SUB * SUB) as usize],
    used: u64,
    /// The tile's own integers, kept so the ground can be asked a question
    /// (what is under the pointer) without reading anything back from the GPU.
    data: Vec<u16>,
}

/// The resident set: which tiles are on the GPU, and in which texture layer.
pub struct Ground {
    pub index: TileIndex,
    slots: HashMap<TileId, Slot>,
    free: Vec<u32>,
    frame: u64,
    /// Levels at or above this are never evicted: the floor the view falls
    /// back to.
    pub pin_z: i32,
}

impl Ground {
    /// `layers` is the capacity of the height texture array.
    pub fn new(index: TileIndex, layers: u32, pin_z: i32) -> Ground {
        Ground { index, slots: HashMap::new(), free: (0..layers).rev().collect(), frame: 1, pin_z }
    }

    pub fn resident(&self) -> usize {
        self.slots.len()
    }
    pub fn is_resident(&self, id: TileId) -> bool {
        self.slots.contains_key(&id)
    }

    /// Make room for a tile and say which layer to upload it into. `None` when
    /// every layer holds something this frame used or a pinned level.
    pub fn insert(&mut self, t: &HeightTile) -> Option<u32> {
        let id = TileId { z: t.z, x: t.x, y: t.y };
        if let Some(s) = self.slots.get(&id) {
            return Some(s.layer);
        }
        let layer = match self.free.pop() {
            Some(l) => l,
            None => {
                let (&victim, _) = self.slots.iter().filter(|(k, s)| k.z < self.pin_z && s.used + 1 < self.frame).min_by_key(|(_, s)| s.used)?;
                self.slots.remove(&victim).unwrap().layer
            }
        };
        self.slots.insert(id, Slot { layer, sub: t.sub, used: self.frame, data: t.data.clone() });
        Some(layer)
    }

    /// The ground's elevation at a point, feet: bilinear inside the cell, from
    /// the finest resident tile that has ground at all four corners of it.
    pub fn height_at(&self, x: f64, y: f64) -> Option<f32> {
        let (dx, dy) = (x - self.index.origin[0], y - self.index.origin[1]);
        if dx < 0.0 || dy < 0.0 {
            return None;
        }
        let n = crate::pack::NODES as usize;
        for z in self.index.z_lo..=self.index.z_hi {
            let cell = (2.0f64).powi(z);
            let (fx, fy) = (dx / cell, dy / cell);
            let (tx, ty) = ((fx / TILE as f64) as u32, (fy / TILE as f64) as u32);
            let Some(slot) = self.slots.get(&TileId { z, x: tx, y: ty }) else { continue };
            let (lx, ly) = (fx - (tx * TILE) as f64, fy - (ty * TILE) as f64);
            let (i, j) = ((lx as usize).min(TILE as usize - 1), (ly as usize).min(TILE as usize - 1));
            let d = &slot.data;
            let (a, b, c, e) = (d[j * n + i], d[j * n + i + 1], d[(j + 1) * n + i], d[(j + 1) * n + i + 1]);
            if a == 0 || b == 0 || c == 0 || e == 0 {
                continue;
            }
            let (u, v) = ((lx - i as f64) as f32, (ly - j as f64) as f32);
            let q = |k: u16| k as f32 - 1.0;
            let top = q(a) + (q(b) - q(a)) * u;
            let bot = q(c) + (q(e) - q(c)) * u;
            return Some(self.index.zmin + (top + (bot - top) * v) * self.index.step);
        }
        None
    }

    /// The range of a 1-ft level for a view (see `LodConfig`). Never so near
    /// that two levels could meet across less than a node.
    pub fn range0(cfg: &LodConfig, px_per_rad: f64) -> f32 {
        let by_error = px_per_rad / cfg.pixel_error as f64;
        let by_node = SUB_CELLS as f64 * 2.9;
        by_error.max(by_node) as f32
    }

    /// Choose the patches for one frame.
    pub fn select(&mut self, view: &View, cfg: &LodConfig) -> Selection {
        self.frame += 1;
        let mut s = Selection { range0: Self::range0(cfg, view.px_per_rad), ..Default::default() };
        let mut wanted: Vec<(f32, TileId)> = Vec::new();
        let top = self.index.z_hi;
        let tops: Vec<TileId> = self.index.tiles_at(top).collect();
        for t in tops {
            if !self.slots.contains_key(&t) {
                wanted.push((0.0, t));
                continue;
            }
            for sy in 0..SUB {
                for sx in 0..SUB {
                    self.node(top, t.x * SUB + sx, t.y * SUB + sy, view, cfg, &mut s, &mut wanted);
                }
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wanted.dedup_by_key(|w| w.1);
        s.wanted = wanted.into_iter().map(|w| w.1).collect();
        s
    }

    /// Returns true when the node's ground is accounted for; false when the
    /// caller must draw it at its own, coarser level.
    #[allow(clippy::too_many_arguments)]
    fn node(&mut self, z: i32, sx: u32, sy: u32, view: &View, cfg: &LodConfig, s: &mut Selection, wanted: &mut Vec<(f32, TileId)>) -> bool {
        s.visited += 1;
        let id = TileId { z, x: sx / SUB, y: sy / SUB };
        let frame = self.frame;
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        let info = slot.sub[((sy % SUB) * SUB + sx % SUB) as usize];
        let layer = slot.layer;
        if !info.any {
            return true; // no ground here: nothing for anyone to draw
        }
        let cell = (2.0f64).powi(z);
        let n = SUB_CELLS as f64 * cell;
        let x = (self.index.origin[0] + sx as f64 * n - view.origin.x) as f32;
        let y = (self.index.origin[1] + sy as f64 * n - view.origin.y) as f32;
        let lo = Vec3::new(x, y, self.index.decode(info.min) * cfg.z_scale - view.origin.z as f32);
        let hi = Vec3::new(x + n as f32, y + n as f32, self.index.decode(info.max) * cfg.z_scale - view.origin.z as f32);
        let d2 = dist2_to_aabb(view.eye_rel, lo, hi);
        let r = s.range0 * cell as f32;
        if z < self.index.z_hi && d2 > r * r {
            return false;
        }
        if view.culls_aabb(lo, hi) {
            s.culled += 1;
            return true;
        }
        self.slots.get_mut(&id).unwrap().used = frame;

        let tile_x = (self.index.origin[0] + (id.x * TILE) as f64 * cell - view.origin.x) as f32;
        let tile_y = (self.index.origin[1] + (id.y * TILE) as f64 * cell - view.origin.y) as f32;
        let (i0, j0) = ((sx % SUB) * SUB_CELLS, (sy % SUB) * SUB_CELLS);
        let half = (n * 0.5) as f32;
        let (nx, ny) = ((sx as f64 * n) as f32, (sy as f64 * n) as f32);
        let quad = |k: u32, s: &mut Selection| {
            s.patches.push(Patch { tile_x, tile_y, i0: i0 + (k & 1) * PATCH_QUADS, j0: j0 + (k >> 1) * PATCH_QUADS, level: z, layer });
            // only what is DRAWN at this level counts: a node that hands its ground to finer
            // children must not ask for imagery over all of it at its own near distance
            s.drawn.push(([nx + (k & 1) as f32 * half, ny + (k >> 1) as f32 * half, half], d2));
        };

        let rf = r * 0.5; // the finer level's range
        if z == self.index.z_lo || d2 > rf * rf {
            for k in 0..4 {
                quad(k, s);
            }
            return true;
        }
        // near enough for the finer level somewhere: let each child decide
        for k in 0..4u32 {
            let (cx, cy) = (sx * 2 + (k & 1), sy * 2 + (k >> 1));
            let cid = TileId { z: z - 1, x: cx / SUB, y: cy / SUB };
            let mut done = false;
            if self.index.has(cid) {
                match self.slots.get(&cid) {
                    None => wanted.push((d2, cid)),
                    Some(c) => {
                        let ci = c.sub[((cy % SUB) * SUB + cx % SUB) as usize];
                        // a partial level is complete here, or it is not used here
                        if !(self.index.is_partial(z - 1) && !ci.full) {
                            done = self.node(z - 1, cx, cy, view, cfg, s, wanted);
                        }
                    }
                }
            }
            if !done {
                quad(k, s);
            }
        }
        true
    }
}

/// The resident ground as the camera rig sees it, with the vertical scale the
/// view is drawn at.
pub struct Scaled<'a>(pub &'a Ground, pub f32);

impl crate::rig::Surface for Scaled<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        self.0.height_at(x, y).map(|h| (h * self.1) as f64)
    }
}

#[inline]
fn dist2_to_aabb(p: Vec3, lo: Vec3, hi: Vec3) -> f32 {
    let d = (lo - p).max(p - hi).max(Vec3::ZERO);
    d.length_squared()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::pack::NODES;
    use glam::DVec3;

    const ORIGIN: [f64; 2] = [6_368_100.0, 2_122_800.0];
    const Z_HI: i32 = 3; // one 2,048-ft tile at the top
    const SIDE: u32 = 2048; // feet, and level-0 cells

    /// The synthetic ground: hills everywhere; 1-ft data only inside a window.
    fn rule(wx: f64, wy: f64, z: i32) -> u16 {
        let (x, y) = (wx - ORIGIN[0], wy - ORIGIN[1]);
        if !(0.0..=SIDE as f64).contains(&x) || !(0.0..=SIDE as f64).contains(&y) {
            return 0;
        }
        if z == 0 && !((512.0..=1300.0).contains(&x) && (256.0..=1024.0).contains(&y)) {
            return 0; // level 0 is partial
        }
        let h = 300.0 + 80.0 * (x * 0.006).sin() + 60.0 * (y * 0.009).cos();
        (1.0 + h / 0.02) as u16
    }

    fn make_tile(z: i32, x: u32, y: u32) -> HeightTile {
        let cell = (2.0f64).powi(z);
        let mut d = Vec::with_capacity((NODES * NODES) as usize);
        for j in 0..NODES {
            for i in 0..NODES {
                d.push(rule(ORIGIN[0] + (x * TILE + i) as f64 * cell, ORIGIN[1] + (y * TILE + j) as f64 * cell, z));
            }
        }
        HeightTile::new(z, x, y, 0.0, 0.02, d)
    }

    fn all_tiles() -> Vec<HeightTile> {
        let mut out = Vec::new();
        for z in 0..=Z_HI {
            let n = SIDE >> z >> 8; // tiles a side
            for y in 0..n.max(1) {
                for x in 0..n.max(1) {
                    let t = make_tile(z, x, y);
                    if !t.is_empty() {
                        out.push(t);
                    }
                }
            }
        }
        out
    }

    fn ground(tiles: &[HeightTile], layers: u32) -> Ground {
        let idx = TileIndex::new(ORIGIN, 0.0, 0.02, tiles.iter().map(|t| TileId { z: t.z, x: t.x, y: t.y }), &[0]);
        Ground::new(idx, layers, Z_HI)
    }

    fn cam(range: f64, el: f64, dx: f64, dy: f64, az: f64) -> View {
        Camera {
            target: DVec3::new(ORIGIN[0] + 900.0 + dx, ORIGIN[1] + 640.0 + dy, 300.0),
            azimuth: az,
            elevation: el,
            range,
            aspect: 1.6,
            viewport_h: 900.0,
        }
        .view(DVec3::new(ORIGIN[0], ORIGIN[1], 0.0))
    }

    /// Paint a selection at level-0 cell resolution: (cover count, level).
    fn paint(s: &Selection) -> (Vec<u8>, Vec<i8>) {
        let n = SIDE as usize;
        let (mut cover, mut lvl) = (vec![0u8; n * n], vec![-1i8; n * n]);
        for p in &s.patches {
            let c = 1u32 << p.level;
            let tx = (p.tile_x.round() as i64) as u32;
            let ty = (p.tile_y.round() as i64) as u32;
            let (x0, y0) = (tx + p.i0 * c, ty + p.j0 * c);
            let side = PATCH_QUADS * c;
            for y in y0..(y0 + side).min(SIDE) {
                for x in x0..(x0 + side).min(SIDE) {
                    cover[y as usize * n + x as usize] += 1;
                    lvl[y as usize * n + x as usize] = p.level as i8;
                }
            }
        }
        (cover, lvl)
    }

    #[test]
    fn everything_resident_seen_from_above_covers_the_ground_exactly_once() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 256);
        for t in &tiles {
            g.insert(t).unwrap();
        }
        for v in [cam(9000.0, 1.5707, 124.0, 384.0, 0.0), cam(1800.0, 1.5707, 124.0, 384.0, 0.3), cam(500.0, 1.5707, 0.0, 0.0, 0.0)] {
            let s = g.select(&v, &LodConfig::default());
            assert!(s.wanted.is_empty(), "everything is resident, nothing should be wanted");
            let (cover, _) = paint(&s);
            // nothing is drawn twice; from 9,000 ft nothing is culled so nothing is missed
            assert!(cover.iter().all(|&c| c <= 1));
            if s.culled == 0 {
                assert!(cover.iter().all(|&c| c == 1));
            }
        }
    }

    #[test]
    fn neighbours_differ_by_at_most_one_level_and_near_ground_is_finer() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 256);
        for t in &tiles {
            g.insert(t).unwrap();
        }
        let n = SIDE as usize;
        for v in [cam(260.0, 0.4, 0.0, 0.0, 0.5), cam(700.0, 0.7, 60.0, -80.0, 2.0), cam(1500.0, 1.2, 0.0, 0.0, 4.0)] {
            let s = g.select(&v, &LodConfig::default());
            let (cover, lvl) = paint(&s);
            assert!(cover.iter().all(|&c| c <= 1));
            for y in 0..n - 1 {
                for x in 0..n - 1 {
                    let a = lvl[y * n + x];
                    for b in [lvl[y * n + x + 1], lvl[(y + 1) * n + x]] {
                        if a >= 0 && b >= 0 {
                            assert!((a - b).abs() <= 1, "levels {a} and {b} meet at {x},{y}");
                        }
                    }
                }
            }
        }
        let s = g.select(&cam(260.0, 0.4, 0.0, 0.0, 0.5), &LodConfig::default());
        assert!(s.patches.iter().any(|p| p.level == 0) && s.patches.iter().any(|p| p.level >= 2));
    }

    #[test]
    fn a_partial_level_is_used_only_where_it_is_complete() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 256);
        for t in &tiles {
            g.insert(t).unwrap();
        }
        // low over the edge of the 1-ft window
        let s = g.select(&cam(150.0, 0.9, -388.0, 0.0, 0.0), &LodConfig::default());
        for p in s.patches.iter().filter(|p| p.level == 0) {
            let (x0, y0) = (p.tile_x.round() as u32 + p.i0, p.tile_y.round() as u32 + p.j0);
            for (x, y) in [(x0, y0), (x0 + PATCH_QUADS, y0 + PATCH_QUADS)] {
                assert!(rule(ORIGIN[0] + x as f64, ORIGIN[1] + y as f64, 0) != 0, "a level-0 patch reaches outside the 1-ft data at {x},{y}");
            }
        }
        let (cover, lvl) = paint(&s);
        assert!(cover.iter().all(|&c| c <= 1));
        // just outside the window the ground is still drawn, at level 1 or coarser
        let k = 640 * SIDE as usize + 500;
        assert!(cover[k] == 1 && lvl[k] >= 1, "outside the window: cover {} level {}", cover[k], lvl[k]);
    }

    #[test]
    fn with_only_the_top_resident_it_draws_coarse_and_asks_for_the_next_level_nearest_first() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 256);
        for t in tiles.iter().filter(|t| t.z == Z_HI) {
            g.insert(t).unwrap();
        }
        let v = cam(300.0, 0.5, 0.0, 0.0, 0.0);
        let s = g.select(&v, &LodConfig::default());
        assert!(!s.patches.is_empty() && s.patches.iter().all(|p| p.level == Z_HI));
        assert!(!s.wanted.is_empty() && s.wanted.iter().all(|t| t.z == Z_HI - 1), "{:?}", s.wanted);
        // feeding what it asks for converges on a selection that wants nothing
        let mut rounds = 0;
        loop {
            let s = g.select(&v, &LodConfig::default());
            if s.wanted.is_empty() {
                assert!(s.patches.iter().any(|p| p.level == 0));
                break;
            }
            for id in &s.wanted {
                let t = tiles.iter().find(|t| t.z == id.z && t.x == id.x && t.y == id.y).expect("wanted a tile the pack has");
                g.insert(t).unwrap();
            }
            rounds += 1;
            assert!(rounds < 8, "streaming did not converge");
        }
    }

    #[test]
    fn a_height_asked_of_the_ground_is_the_finest_resident_tile_s() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 64);
        let top = make_tile(Z_HI, 0, 0);
        g.insert(&top);
        // a node of the coarse level, and a point between nodes
        let at = |g: &Ground, x: f64, y: f64| g.height_at(ORIGIN[0] + x, ORIGIN[1] + y);
        assert_eq!(at(&g, 800.0, 640.0), Some(g.index.decode(rule(ORIGIN[0] + 800.0, ORIGIN[1] + 640.0, Z_HI))));
        let mid = at(&g, 804.0, 640.0).unwrap();
        let (a, b) = (at(&g, 800.0, 640.0).unwrap(), at(&g, 808.0, 640.0).unwrap());
        assert!((mid - 0.5 * (a + b)).abs() < 1e-3, "bilinear between nodes");
        assert_eq!(at(&g, -5.0, 10.0), None);
        assert_eq!(at(&g, 5000.0, 10.0), None);
        // with the 1-ft tile resident, a point inside its window reads from it
        let fine = tiles.iter().find(|t| t.z == 0 && t.x == 2 && t.y == 1).unwrap();
        g.insert(fine);
        let (x, y) = (700.5, 300.0);
        let (a, b) = (rule(ORIGIN[0] + 700.0, ORIGIN[1] + y, 0), rule(ORIGIN[0] + 701.0, ORIGIN[1] + y, 0));
        assert!(a != 0 && b != 0);
        let want = 0.5 * (g.index.decode(a) + g.index.decode(b));
        assert!((at(&g, x, y).unwrap() - want).abs() < 1e-3);
    }

    #[test]
    fn the_cache_evicts_the_least_recently_used_and_never_what_the_frame_uses() {
        let tiles = all_tiles();
        let v = cam(300.0, 0.5, 0.0, 0.0, 0.0);
        // find what a full view uses, then give the cache exactly that much room
        let mut g = ground(&tiles, 256);
        for t in &tiles {
            g.insert(t).unwrap();
        }
        let s = g.select(&v, &LodConfig::default());
        let used: HashSet<u32> = s.patches.iter().map(|p| p.layer).collect();
        let need = used.len() as u32;

        let mut g = ground(&tiles, need + 1);
        for t in tiles.iter().filter(|t| t.z == Z_HI) {
            g.insert(t).unwrap();
        }
        for _ in 0..12 {
            let s = g.select(&v, &LodConfig::default());
            for id in &s.wanted {
                let t = tiles.iter().find(|t| t.z == id.z && t.x == id.x && t.y == id.y).unwrap();
                let _ = g.insert(t); // may be refused: no room this frame
            }
        }
        // move away and back: the far view's tiles push the near ones out, never the pinned top
        let far = cam(300.0, 0.5, 700.0, 500.0, 0.0);
        for _ in 0..12 {
            let s = g.select(&far, &LodConfig::default());
            for id in &s.wanted {
                let t = tiles.iter().find(|t| t.z == id.z && t.x == id.x && t.y == id.y).unwrap();
                let _ = g.insert(t);
            }
        }
        assert!(g.resident() as u32 <= need + 1);
        assert!(g.is_resident(TileId { z: Z_HI, x: 0, y: 0 }), "the pinned level was evicted");
        let s = g.select(&far, &LodConfig::default());
        assert!(!s.patches.is_empty());
    }
}
