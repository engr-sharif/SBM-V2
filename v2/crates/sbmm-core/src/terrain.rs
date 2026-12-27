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

/// Tiles are looked up some thousands of times a frame, and by three small numbers of our own: the standard hash, made
/// to withstand keys chosen by an enemy, was a good part of the time it took to choose what to draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct TileHash(u64);
impl std::hash::Hasher for TileHash {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u32(*b as u32);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u32(v as u32);
    }
}
pub type ByTile = std::hash::BuildHasherDefault<TileHash>;

/// Which height tiles the pack has.
#[derive(Clone, Debug)]
pub struct TileIndex {
    pub origin: [f64; 2],
    pub zmin: f32,
    pub step: f32,
    /// Finest and coarsest level.
    pub z_lo: i32,
    pub z_hi: i32,
    tiles: HashSet<TileId, ByTile>,
    partial: Vec<i32>,
}

impl TileIndex {
    pub fn from_manifest(m: &Manifest, layer: &str) -> Option<TileIndex> {
        let l = m.layers.get(layer)?;
        let mut tiles = HashSet::default();
        let mut partial = Vec::new();
        for (&z, lv) in &l.levels {
            if lv.partial {
                partial.push(z);
            }
            for t in &lv.tiles {
                tiles.insert(TileId { z, x: t.0, y: t.1 });
            }
        }
        let z_lo = *l.levels.keys().next()?;
        let z_hi = *l.levels.keys().next_back()?;
        Some(TileIndex { origin: l.origin.unwrap_or(m.origin), zmin: l.zmin, step: l.step, z_lo, z_hi, tiles, partial })
    }

    pub fn new(origin: [f64; 2], zmin: f32, step: f32, ids: impl IntoIterator<Item = TileId>, partial: &[i32]) -> TileIndex {
        let tiles: HashSet<TileId, ByTile> = ids.into_iter().collect();
        let z_lo = tiles.iter().map(|t| t.z).min().unwrap_or(0);
        let z_hi = tiles.iter().map(|t| t.z).max().unwrap_or(0);
        TileIndex { origin, zmin, step, z_lo, z_hi, tiles, partial: partial.to_vec() }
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
    /// pack origin, the squared distance from the eye, and how far the eye
    /// stands above the node's ground (as drawn: scaled). What the imagery
    /// pager sizes its requests from.
    pub drawn: Vec<([f32; 3], f32, f32)>,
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
    /// Lowest and highest value in each block of 8 x 8 cells (32 x 32 blocks,
    /// shared edge nodes counted in both), and whether the block has a node
    /// with no ground: `(0, 0, _)` is a block with no ground at all.
    blocks: Vec<(u16, u16, bool)>,
}

/// Cells along the side of a `Slot::blocks` block.
const BLOCK: usize = 8;

fn blocks_of(data: &[u16]) -> Vec<(u16, u16, bool)> {
    let n = crate::pack::NODES as usize;
    let side = TILE as usize / BLOCK;
    let mut out = Vec::with_capacity(side * side);
    for bj in 0..side {
        for bi in 0..side {
            let (mut lo, mut hi, mut hole) = (u16::MAX, 0u16, false);
            for j in bj * BLOCK..=(bj + 1) * BLOCK {
                for &v in &data[j * n + bi * BLOCK..=j * n + (bi + 1) * BLOCK] {
                    if v == 0 {
                        hole = true;
                    } else {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
            }
            out.push(if hi == 0 { (0, 0, true) } else { (lo, hi, hole) });
        }
    }
    out
}

/// The elevation at a point from the finest of the tiles `data` has: bilinear in
/// a cell with ground at all four corners.
fn finest<'a>(index: &TileIndex, data: impl Fn(TileId) -> Option<&'a [u16]>, x: f64, y: f64) -> Option<f32> {
    let (dx, dy) = (x - index.origin[0], y - index.origin[1]);
    if dx < 0.0 || dy < 0.0 {
        return None;
    }
    let n = crate::pack::NODES as usize;
    for z in index.z_lo..=index.z_hi {
        let cell = (2.0f64).powi(z);
        let (fx, fy) = (dx / cell, dy / cell);
        let (tx, ty) = ((fx / TILE as f64) as u32, (fy / TILE as f64) as u32);
        let Some(d) = data(TileId { z, x: tx, y: ty }) else { continue };
        let (lx, ly) = (fx - (tx * TILE) as f64, fy - (ty * TILE) as f64);
        let (i, j) = ((lx as usize).min(TILE as usize - 1), (ly as usize).min(TILE as usize - 1));
        let (a, b, c, e) = (d[j * n + i], d[j * n + i + 1], d[(j + 1) * n + i], d[(j + 1) * n + i + 1]);
        if a == 0 || b == 0 || c == 0 || e == 0 {
            continue;
        }
        let (u, v) = ((lx - i as f64) as f32, (ly - j as f64) as f32);
        let q = |k: u16| k as f32 - 1.0;
        let top = q(a) + (q(b) - q(a)) * u;
        let bot = q(c) + (q(e) - q(c)) * u;
        return Some(index.zmin + (top + (bot - top) * v) * index.step);
    }
    None
}

/// The survey's finest ground under what has been made, kept whatever the view
/// is looking at. A view from far off holds coarse tiles, and what is measured
/// must not depend on where the eye is: a line's grade, a point's elevation and
/// everything written to a file are read from here.
#[derive(Default)]
pub struct Underfoot {
    /// What is needed: `None` until it has arrived.
    tiles: std::collections::BTreeMap<TileId, Option<Vec<u16>>>,
}

impl Underfoot {
    /// These are the paths to be read (one point is a place). What is held for
    /// others is let go; what is needed and `have` has is taken from it.
    pub fn stand<'a, 'b>(&mut self, index: &TileIndex, paths: impl Iterator<Item = &'a [[f64; 2]]>, have: impl Fn(TileId) -> Option<&'b [u16]>) {
        let mut need = std::collections::BTreeSet::new();
        for p in paths {
            tiles_under(index, p, &mut need);
        }
        self.tiles.retain(|id, _| need.contains(id));
        for id in need {
            let t = self.tiles.entry(id).or_default();
            if t.is_none() {
                *t = have(id).map(<[u16]>::to_vec);
            }
        }
    }

    /// A tile has arrived: kept if it is needed. Says whether it was the last one awaited.
    pub fn put(&mut self, t: &HeightTile) -> bool {
        match self.tiles.get_mut(&TileId { z: t.z, x: t.x, y: t.y }) {
            Some(slot @ None) => {
                *slot = Some(t.data.clone());
                self.sure()
            }
            _ => false,
        }
    }

    /// Whether a tile is needed and has not arrived.
    pub fn needs(&self, id: TileId) -> bool {
        matches!(self.tiles.get(&id), Some(None))
    }

    /// What is needed and has not arrived.
    pub fn missing(&self) -> impl Iterator<Item = TileId> + '_ {
        self.tiles.iter().filter(|(_, t)| t.is_none()).map(|(id, _)| *id)
    }

    /// Whether every elevation asked of the paths is the survey's finest.
    pub fn sure(&self) -> bool {
        self.missing().next().is_none()
    }

    /// The elevation at a point: `Err` where what is needed there is not held
    /// (it is still coming, or nobody stands there), `Ok(None)` where the finest
    /// ground has none. A coarser level would bridge that gap, and is not asked.
    pub fn height_at(&self, index: &TileIndex, x: f64, y: f64) -> Result<Option<f32>, ()> {
        if let Some(h) = finest(index, |id| self.tiles.get(&id).and_then(|t| t.as_deref()), x, y) {
            return Ok(Some(h));
        }
        let mut held = true;
        tiles_at(index, x, y, |id| held &= matches!(self.tiles.get(&id), Some(Some(_))));
        if held { Ok(None) } else { Err(()) }
    }
}

/// The tiles a place stands on: the finest level that has one — and the next,
/// where that level has ground in only part of a tile.
fn tiles_at(index: &TileIndex, x: f64, y: f64, mut each: impl FnMut(TileId)) {
    let (dx, dy) = (x - index.origin[0], y - index.origin[1]);
    if !(dx >= 0.0 && dy >= 0.0) {
        return;
    }
    for z in index.z_lo..=index.z_hi {
        let span = TILE as f64 * (2.0f64).powi(z);
        let id = TileId { z, x: (dx / span) as u32, y: (dy / span) as u32 };
        if index.has(id) {
            each(id);
            if !index.is_partial(z) {
                return;
            }
        }
    }
}

/// Every tile a path stands on (`tiles_at`), all along it.
fn tiles_under(index: &TileIndex, path: &[[f64; 2]], need: &mut std::collections::BTreeSet<TileId>) {
    let o = index.origin;
    let mut at = |x: f64, y: f64| tiles_at(index, x, y, |id| { need.insert(id); });
    for p in path {
        at(p[0], p[1]);
    }
    // between two points: one place in every finest square the segment passes through
    let span = TILE as f64 * (2.0f64).powi(index.z_lo);
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut ts = vec![0.0, 1.0];
        for k in 0..2 {
            let (u, v) = ((a[k] - o[k]) / span, (b[k] - o[k]) / span);
            if (v - u).is_finite() && (v - u).abs() < 4096.0 {
                let (lo, hi) = (u.min(v).floor() as i64 + 1, u.max(v).ceil() as i64 - 1);
                ts.extend((lo..=hi).map(|g| (g as f64 - u) / (v - u)));
            }
        }
        ts.sort_by(f64::total_cmp);
        for t in ts.windows(2) {
            let m = (t[0] + t[1]) / 2.0;
            at(a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m);
        }
    }
}

/// The resident set: which tiles are on the GPU, and in which texture layer.
pub struct Ground {
    pub index: TileIndex,
    slots: HashMap<TileId, Slot, ByTile>,
    free: Vec<u32>,
    frame: u64,
    /// Levels at or above this are never evicted: the floor the view falls
    /// back to.
    pub pin_z: i32,
}

impl Ground {
    /// `layers` is the capacity of the height texture array.
    pub fn new(index: TileIndex, layers: u32, pin_z: i32) -> Ground {
        Ground { index, slots: HashMap::default(), free: (0..layers).rev().collect(), frame: 1, pin_z }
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
        self.slots.insert(id, Slot { layer, sub: t.sub, used: self.frame, blocks: blocks_of(&t.data), data: t.data.clone() });
        Some(layer)
    }

    /// A resident tile's own integers: 257 x 257 nodes, row 0 south, 0 = no
    /// ground (`TileIndex::decode` turns one into feet). For an analysis, which
    /// reads the survey's nodes as they are.
    pub fn nodes(&self, id: TileId) -> Option<&[u16]> {
        self.slots.get(&id).map(|s| &s.data[..])
    }

    /// Keep a tile through this frame's evictions: something other than the
    /// view is using it.
    pub fn hold(&mut self, id: TileId) {
        if let Some(s) = self.slots.get_mut(&id) {
            s.used = self.frame;
        }
    }

    /// The ground's elevation at a point, feet: bilinear inside the cell, from
    /// the finest resident tile that has ground at all four corners of it.
    pub fn height_at(&self, x: f64, y: f64) -> Option<f32> {
        finest(&self.index, |id| self.slots.get(&id).map(|s| &s.data[..]), x, y)
    }

    /// The lowest and highest ground in a box, feet, from the finest level
    /// that is resident over all of it. Exact for that level's nodes; `None`
    /// where there is no ground in the box at all.
    pub fn range_in(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(f32, f32)> {
        let (dx0, dy0) = ((x0 - self.index.origin[0]).max(0.0), (y0 - self.index.origin[1]).max(0.0));
        let (dx1, dy1) = (x1 - self.index.origin[0], y1 - self.index.origin[1]);
        if dx1 < 0.0 || dy1 < 0.0 {
            return None;
        }
        let side = TILE as usize / BLOCK;
        'level: for z in self.index.z_lo..=self.index.z_hi {
            let block = BLOCK as f64 * (2.0f64).powi(z);
            let (i0, j0, i1, j1) = ((dx0 / block) as u64, (dy0 / block) as u64, (dx1 / block) as u64, (dy1 / block) as u64);
            if (i1 - i0 + 1) * (j1 - j0 + 1) > 4096 {
                continue; // a box this big is asked of a coarser level
            }
            let partial = self.index.is_partial(z);
            let (mut lo, mut hi) = (u16::MAX, 0u16);
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let id = TileId { z, x: (i as usize / side) as u32, y: (j as usize / side) as u32 };
                    match self.slots.get(&id) {
                        Some(s) => {
                            let b = s.blocks[(j as usize % side) * side + i as usize % side];
                            if b.2 && partial {
                                continue 'level; // the coarser level may have ground where this one stops
                            }
                            if b.1 != 0 {
                                lo = lo.min(b.0);
                                hi = hi.max(b.1);
                            }
                        }
                        None if partial || self.index.has(id) => continue 'level,
                        None => {} // a whole level has no tile here: no ground
                    }
                }
            }
            return (hi != 0).then(|| (self.index.decode(lo), self.index.decode(hi)));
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
        self.select_under(view, cfg, None)
    }

    /// The same, for a ground that lies under another: nodes the other one
    /// wholly `hides` are neither drawn nor asked for.
    pub fn select_under(&mut self, view: &View, cfg: &LodConfig, under: Option<&Coverage>) -> Selection {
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
                    self.node(top, t.x * SUB + sx, t.y * SUB + sy, view, cfg, under, &mut s, &mut wanted);
                }
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wanted.dedup_by_key(|w| w.1);
        s.wanted = wanted.into_iter().map(|w| w.1).collect();
        // no more than there is room for (see `ImagePager::want`): the nearest get it
        let frame = self.frame;
        let room = self.free.len() + self.slots.iter().filter(|(k, v)| k.z < self.pin_z && v.used < frame).count();
        s.wanted.truncate(room);
        s
    }

    /// Returns true when the node's ground is accounted for; false when the
    /// caller must draw it at its own, coarser level.
    #[allow(clippy::too_many_arguments)]
    fn node(&mut self, z: i32, sx: u32, sy: u32, view: &View, cfg: &LodConfig, under: Option<&Coverage>, s: &mut Selection, wanted: &mut Vec<(f32, TileId)>) -> bool {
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
        let above = view.eye_rel.z - (lo.z + hi.z) * 0.5;
        let r = s.range0 * cell as f32;
        if z < self.index.z_hi && d2 > r * r {
            return false;
        }
        if view.culls_aabb(lo, hi) {
            s.culled += 1;
            return true;
        }
        let (wx, wy) = (self.index.origin[0] + sx as f64 * n, self.index.origin[1] + sy as f64 * n);
        if under.is_some_and(|c| c.hides(wx, wy, wx + n, wy + n)) {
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
            s.drawn.push(([nx + (k & 1) as f32 * half, ny + (k >> 1) as f32 * half, half], d2, above));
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
                            done = self.node(z - 1, cx, cy, view, cfg, under, s, wanted);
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

/// Where a ground has ground: one byte per node of a level, for another layer
/// to tuck itself under. 255 well inside, falling to 0 at the edge and beyond.
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    /// World position of node (0, 0), and the node spacing, feet.
    pub origin: [f64; 2],
    pub cell: f64,
    pub w: u32,
    pub h: u32,
    /// Row 0 = south.
    pub data: Vec<u8>,
    /// Running count of nodes that are NOT fully inside, summed from the
    /// south-west: any box can then be asked in four reads.
    outside: Vec<u32>,
}

impl Coverage {
    fn new(origin: [f64; 2], cell: f64, w: u32, h: u32, data: Vec<u8>) -> Coverage {
        let (wn, hn) = (w as usize, h as usize);
        let mut outside = vec![0u32; (wn + 1) * (hn + 1)];
        for j in 0..hn {
            let mut row = 0u32;
            for i in 0..wn {
                row += (data[j * wn + i] != 255) as u32;
                outside[(j + 1) * (wn + 1) + i + 1] = outside[j * (wn + 1) + i + 1] + row;
            }
        }
        Coverage { origin, cell, w, h, data, outside }
    }

    /// True when every node in and around the box is fully inside: ground
    /// drawn under that box by another layer could not be seen.
    pub fn hides(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        let i0 = ((x0 - self.origin[0]) / self.cell).floor() as i64;
        let j0 = ((y0 - self.origin[1]) / self.cell).floor() as i64;
        let i1 = ((x1 - self.origin[0]) / self.cell).ceil() as i64;
        let j1 = ((y1 - self.origin[1]) / self.cell).ceil() as i64;
        if i0 < 0 || j0 < 0 || i1 >= self.w as i64 || j1 >= self.h as i64 {
            return false;
        }
        let at = |i: i64, j: i64| self.outside[j as usize * (self.w as usize + 1) + i as usize];
        at(i1 + 1, j1 + 1) + at(i0, j0) - at(i0, j1 + 1) - at(i1 + 1, j0) == 0
    }
}

impl Ground {
    /// The coverage at level `z`, once every tile of that level is resident.
    /// A node counts as inside by how many cells it is from the nearest node
    /// with no ground: `ramp` cells or more is fully inside.
    pub fn coverage(&self, z: i32, ramp: u32) -> Option<Coverage> {
        let ids: Vec<TileId> = self.index.tiles_at(z).collect();
        if ids.is_empty() || ids.iter().any(|id| !self.slots.contains_key(id)) {
            return None;
        }
        let (x0, y0) = (ids.iter().map(|t| t.x).min()?, ids.iter().map(|t| t.y).min()?);
        let (x1, y1) = (ids.iter().map(|t| t.x).max()?, ids.iter().map(|t| t.y).max()?);
        let (w, h) = (((x1 - x0 + 1) * TILE + 1) as usize, ((y1 - y0 + 1) * TILE + 1) as usize);
        let n = crate::pack::NODES as usize;
        // distance in cells to the nearest node without ground, by a two-pass chamfer
        let far = (ramp * 4 + 4) as u16;
        let mut d = vec![0u16; w * h];
        for id in &ids {
            let data = &self.slots[id].data;
            let (bx, by) = (((id.x - x0) * TILE) as usize, ((id.y - y0) * TILE) as usize);
            for j in 0..n {
                for i in 0..n {
                    if data[j * n + i] != 0 {
                        d[(by + j) * w + bx + i] = far;
                    }
                }
            }
        }
        let at = |d: &[u16], i: isize, j: isize| if i < 0 || j < 0 || i >= w as isize || j >= h as isize { 0 } else { d[j as usize * w + i as usize] };
        for pass in 0..2 {
            let fwd = pass == 0;
            for jj in 0..h as isize {
                let j = if fwd { jj } else { h as isize - 1 - jj };
                for ii in 0..w as isize {
                    let i = if fwd { ii } else { w as isize - 1 - ii };
                    let s = if fwd { -1 } else { 1 };
                    // 3 for a step along an axis, 4 for a diagonal: thirds of a cell
                    let best = (at(&d, i + s, j) + 3).min(at(&d, i, j + s) + 3).min(at(&d, i + s, j + s) + 4).min(at(&d, i - s, j + s) + 4);
                    let k = j as usize * w + i as usize;
                    d[k] = d[k].min(best);
                }
            }
        }
        let full = (ramp * 3) as f32;
        // the outermost node with ground is one step from none: that is the edge, 0
        let data = d.iter().map(|&v| ((v.saturating_sub(3) as f32 / full).min(1.0) * 255.0) as u8).collect();
        let cell = (2.0f64).powi(z);
        Some(Coverage::new([self.index.origin[0] + (x0 * TILE) as f64 * cell, self.index.origin[1] + (y0 * TILE) as f64 * cell], cell, w as u32, h as u32, data))
    }
}

/// The resident ground as the camera rig sees it, with the vertical scale the
/// view is drawn at.
pub struct Scaled<'a>(pub &'a Ground, pub f32);

impl crate::rig::Surface for Scaled<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        self.0.height_at(x, y).map(|h| (h * self.1) as f64)
    }
    fn range(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(f64, f64)> {
        self.0.range_in(x0, y0, x1, y1).map(|(lo, hi)| ((lo * self.1) as f64, (hi * self.1) as f64))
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

    #[test]
    fn what_is_made_is_read_from_the_finest_ground_whatever_the_view_holds() {
        let all = all_tiles();
        let index = TileIndex::new(ORIGIN, 0.0, 0.02, all.iter().map(|t| TileId { z: t.z, x: t.x, y: t.y }), &[0]);
        // the view is far off: only the top is held
        let mut far = Ground::new(index.clone(), 8, Z_HI);
        far.insert(all.iter().find(|t| t.z == Z_HI).unwrap());
        // a line from the 2-ft ground through a corner of the 1-ft window and out again, and a place
        let at = |x: f64, y: f64| [ORIGIN[0] + x, ORIGIN[1] + y];
        let (line, place) = ([at(300.0, 900.0), at(1500.0, 1201.0)], [at(900.3, 700.7)]);
        let mut u = Underfoot::default();
        u.stand(&index, [&line[..], &place[..]].into_iter(), |id| far.nodes(id));
        assert!(!u.sure());
        assert_eq!(u.height_at(&index, place[0][0], place[0][1]), Err(()), "not here yet, and not said to be");
        // every finest square the line crosses is asked for, however short its corner of it
        let mut want = std::collections::BTreeSet::new();
        for k in 0..=120_000 {
            let f = k as f64 / 120_000.0;
            tiles_under(&index, &[[line[0][0] + (line[1][0] - line[0][0]) * f, line[0][1] + (line[1][1] - line[0][1]) * f]], &mut want);
        }
        tiles_under(&index, &place, &mut want);
        assert_eq!(u.missing().collect::<std::collections::BTreeSet<_>>(), want);
        // each as it arrives; the last says so
        let coming: Vec<TileId> = u.missing().collect();
        for (k, id) in coming.iter().enumerate() {
            assert_eq!(u.put(all.iter().find(|t| t.z == id.z && t.x == id.x && t.y == id.y).unwrap()), k + 1 == coming.len());
        }
        // and what is read is what a view standing over it would read
        let mut near = Ground::new(index.clone(), all.len() as u32, Z_HI);
        for t in &all {
            near.insert(t);
        }
        for k in 0..=500 {
            let f = k as f64 / 500.0;
            let (x, y) = (line[0][0] + (line[1][0] - line[0][0]) * f, line[0][1] + (line[1][1] - line[0][1]) * f);
            assert_eq!(u.height_at(&index, x, y), Ok(near.height_at(x, y)), "{f}");
        }
        assert_ne!(far.height_at(place[0][0], place[0][1]), near.height_at(place[0][0], place[0][1]));
        assert_eq!(u.height_at(&index, place[0][0], place[0][1]), Ok(near.height_at(place[0][0], place[0][1])));
        // what is stood on no longer is let go
        u.stand(&index, std::iter::empty(), |_| None);
        assert!(u.sure() && u.height_at(&index, place[0][0], place[0][1]).is_err());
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
    fn coverage_is_full_well_inside_and_nothing_at_the_edge_and_waits_for_its_tiles() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 64);
        assert_eq!(g.coverage(1, 4), None, "not until the level is resident");
        for t in tiles.iter().filter(|t| t.z == 1) {
            g.insert(t);
        }
        let c = g.coverage(1, 4).unwrap();
        assert_eq!((c.w, c.h, c.cell), (SIDE / 2 / TILE * TILE + 1, SIDE / 2 / TILE * TILE + 1, 2.0));
        assert_eq!(c.origin, ORIGIN);
        let at = |x: u32, y: u32| c.data[(y / 2 * c.w + x / 2) as usize];
        assert_eq!(at(1000, 1000), 255, "the middle is inside");
        assert_eq!(at(0, 1000), 0, "the outermost node has nothing beyond it");
        assert!(at(4, 1000) > 0 && at(4, 1000) < 255, "and the ramp is between: {}", at(4, 1000));
        assert_eq!(at(8, 1000), 255, "four cells in is fully inside");
        // a box well inside is hidden; one that reaches the ramp, or leaves the map, is not
        let o = |x: f64, y: f64| (ORIGIN[0] + x, ORIGIN[1] + y);
        let hides = |x0: f64, y0: f64, x1: f64, y1: f64| c.hides(o(x0, y0).0, o(x0, y0).1, o(x1, y1).0, o(x1, y1).1);
        assert!(hides(500.0, 500.0, 900.0, 900.0));
        assert!(!hides(6.0, 500.0, 900.0, 900.0) && !hides(-64.0, 500.0, 900.0, 900.0) && !hides(500.0, 500.0, 2100.0, 900.0));

        // a ground lying under this one draws nothing where it is hidden
        let mut below = ground(&tiles, 64);
        for t in &tiles {
            below.insert(t);
        }
        let v = cam(900.0, 0.9, 0.0, 0.0, 0.3);
        let (all, some) = (below.select(&v, &LodConfig::default()), below.select_under(&v, &LodConfig::default(), Some(&c)));
        assert!(some.patches.len() < all.patches.len() / 2, "{} of {} patches left", some.patches.len(), all.patches.len());
        assert!(!some.patches.is_empty(), "the edge is still drawn");
    }

    #[test]
    fn the_range_of_a_box_is_exact_for_the_finest_resident_level() {
        let tiles = all_tiles();
        let mut g = ground(&tiles, 64);
        g.insert(&make_tile(Z_HI, 0, 0));
        // brute force over the nodes of a level inside a box
        let dec = |v: u16| 0.0 + (v as f32 - 1.0) * 0.02;
        let brute = |z: i32, x0: f64, y0: f64, x1: f64, y1: f64| {
            let c = (2.0f64).powi(z);
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            let (mut y, y_end) = ((y0 / c).floor() * c, (y1 / c).ceil() * c);
            while y <= y_end {
                let (mut x, x_end) = ((x0 / c).floor() * c, (x1 / c).ceil() * c);
                while x <= x_end {
                    let v = rule(ORIGIN[0] + x, ORIGIN[1] + y, z);
                    if v != 0 {
                        lo = lo.min(dec(v));
                        hi = hi.max(dec(v));
                    }
                    x += c;
                }
                y += c;
            }
            (lo, hi)
        };
        let ask = |g: &Ground, x0: f64, y0: f64, x1: f64, y1: f64| g.range_in(ORIGIN[0] + x0, ORIGIN[1] + y0, ORIGIN[0] + x1, ORIGIN[1] + y1);
        // only the coarse level resident: its range holds every coarse node in the box
        let (lo, hi) = ask(&g, 300.0, 300.0, 700.0, 500.0).unwrap();
        let (blo, bhi) = brute(Z_HI, 300.0, 300.0, 700.0, 500.0);
        assert!(lo <= blo && hi >= bhi && hi - lo < (bhi - blo) + 40.0, "{lo}..{hi} against {blo}..{bhi}");
        assert_eq!(ask(&g, 3000.0, 0.0, 3100.0, 100.0), None, "no ground out there");
        // with the fine tiles in, a small box inside the 1-ft window is answered from them, tightly
        for t in tiles.iter().filter(|t| t.z == 0) {
            g.insert(t);
        }
        let (lo, hi) = ask(&g, 700.0, 400.0, 720.0, 420.0).unwrap();
        let (blo, bhi) = brute(0, 700.0, 400.0, 720.0, 420.0);
        assert!(lo <= blo && hi >= bhi && hi - lo < (bhi - blo) + 12.0, "to the 8-ft block: {lo}..{hi} against {blo}..{bhi}");
        // a box that leaves the 1-ft window falls back to a level that covers it all
        let (lo, hi) = ask(&g, 400.0, 400.0, 600.0, 500.0).unwrap();
        let (blo, bhi) = brute(Z_HI, 400.0, 400.0, 600.0, 500.0);
        assert!(lo <= blo && hi >= bhi);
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

/// The interval display contours are drawn at when a pixel of the view is
/// `ft_per_px` feet of ground: the round number at or above six pixels' worth.
pub fn contour_interval(ft_per_px: f64) -> f64 {
    let want = ft_per_px * 6.0;
    [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|v| *v >= want).unwrap_or(1000.0)
}

/// How steep a ground is at a point, and which way it faces: `(slope, facing)`
/// in degrees. The slope is the angle from level. The facing is the compass
/// bearing the ground falls towards (0 north, 90 east) — the way water set
/// down there would start — and means nothing where the ground is level.
/// Central differences `d` feet either side; `None` where any of the four has
/// no ground.
pub fn slope_facing(h: impl Fn(f64, f64) -> Option<f64>, x: f64, y: f64, d: f64) -> Option<(f64, f64)> {
    let gx = (h(x + d, y)? - h(x - d, y)?) / (2.0 * d);
    let gy = (h(x, y + d)? - h(x, y - d)?) / (2.0 * d);
    Some((gx.hypot(gy).atan().to_degrees(), (-gx).atan2(-gy).to_degrees().rem_euclid(360.0)))
}

#[cfg(test)]
mod ground_reading {
    use super::*;

    #[test]
    fn a_slope_is_read_with_the_way_it_faces() {
        // a plane rising one in ten to the east: 5.71 degrees, and it faces west
        let (s, f) = slope_facing(|x, _| Some(100.0 + 0.1 * x), 50.0, 50.0, 2.0).unwrap();
        assert!((s - 5.7106).abs() < 1e-3 && (f - 270.0).abs() < 1e-9, "{s} {f}");
        // rising to the north-east: it faces south-west
        let (s, f) = slope_facing(|x, y| Some(x + y), 0.0, 0.0, 1.0).unwrap();
        assert!((s - 54.7356).abs() < 1e-3 && (f - 225.0).abs() < 1e-9, "{s} {f}");
        // no ground at one of the four: no reading
        assert!(slope_facing(|x, _| (x < 51.0).then_some(1.0), 50.0, 50.0, 2.0).is_none());
        // contours: six pixels' worth, rounded up to a number a drawing uses
        assert_eq!([0.1, 0.25, 0.5, 1.0, 3.0, 10.0, 40.0].map(contour_interval), [1.0, 2.0, 5.0, 10.0, 20.0, 100.0, 500.0]);
    }
}
