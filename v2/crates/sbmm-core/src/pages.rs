//! Imagery pages: the photograph, streamed, and the table the shader finds it by.
//!
//! The photograph is a pyramid of 256-pixel tiles on the pack's lattice. The
//! GPU holds a fixed number of them in one array texture. For any point on the
//! ground the fragment shader does ONE lookup in a small PAGE TABLE to learn
//! which array layer to sample: the table has a texel per tile per level, and
//! each texel names the finest resident tile covering it — its own if that is
//! loaded, otherwise its nearest loaded ancestor. So a tile that has not
//! arrived is never a hole; the ground just wears a coarser picture there.
//!
//! Which tiles to ask for comes from what the ground drew this frame: a node
//! at distance `d` shows about `d / px_per_rad` feet per pixel, and the level
//! whose pixels are that size is the one wanted.

use crate::terrain::{Selection, TileId, TileIndex};
use std::collections::HashMap;

/// Table entry for "nothing resident covers this".
pub const NO_PAGE: u32 = 0;

/// Pack a table entry: the array layer, and how many levels above the finest
/// the page that holds it is.
#[inline]
pub fn entry(layer: u32, level_index: u32) -> u32 {
    (layer + 1) | level_index << 16
}

pub struct ImagePager {
    pub index: TileIndex,
    slots: HashMap<TileId, (u32, u64)>,
    free: Vec<u32>,
    frame: u64,
    /// Levels at or above this are never evicted.
    pub pin_z: i32,
    /// Set when the resident set changed and the table must be re-uploaded.
    pub dirty: bool,
    /// Feet-per-pixel bias: 1 asks for one image pixel per screen pixel.
    pub sharpness: f32,
}

impl ImagePager {
    pub fn new(index: TileIndex, layers: u32, pin_z: i32) -> ImagePager {
        ImagePager { index, slots: HashMap::new(), free: (0..layers).rev().collect(), frame: 1, pin_z, dirty: true, sharpness: 1.0 }
    }

    pub fn resident(&self) -> usize {
        self.slots.len()
    }
    pub fn is_resident(&self, id: TileId) -> bool {
        self.slots.contains_key(&id)
    }

    /// Make room for a tile and say which layer to upload it into.
    pub fn insert(&mut self, id: TileId) -> Option<u32> {
        if let Some(s) = self.slots.get(&id) {
            return Some(s.0);
        }
        let layer = match self.free.pop() {
            Some(l) => l,
            None => {
                let (&victim, _) = self.slots.iter().filter(|(k, s)| k.z < self.pin_z && s.1 + 1 < self.frame).min_by_key(|(_, s)| s.1)?;
                self.slots.remove(&victim).unwrap().0
            }
        };
        self.slots.insert(id, (layer, self.frame));
        self.dirty = true;
        Some(layer)
    }

    /// Tiles the frame would use if it had them, nearest first; marks what it
    /// is using so the cache keeps it.
    ///
    /// THE LEVEL ASKED FOR IS THE LEVEL THE SHADER WILL SAMPLE. A pixel of
    /// ground seen at a low angle is long: `d / px_per_rad` across the view
    /// and that over the sine of the angle along it. The sampler covers a long
    /// pixel with up to `aniso` taps of the finer level; past that it must use
    /// a coarser one, and so the coarser one is what is asked for here. Asking
    /// by distance alone fetched tiles the shader then would not use, and never
    /// the ones it wanted.
    pub fn want(&mut self, sel: &Selection, px_per_rad: f64, aniso: f32) -> Vec<TileId> {
        self.frame += 1;
        let frame = self.frame;
        let mut out: Vec<(f32, TileId)> = Vec::new();
        for &([x, y, size], d2, above) in &sel.drawn {
            let d = d2.sqrt();
            // one over the sine of the angle the ground is seen at, taking it for level: at most 64
            let long = d / above.abs().max(d / 64.0);
            let stretch = (long / aniso.max(1.0)).max(1.0) as f64;
            let ft_per_px = (d as f64 / px_per_rad * stretch).max(1e-3) / self.sharpness as f64;
            let z = (ft_per_px.log2().floor() as i32).clamp(self.index.z_lo, self.index.z_hi);
            // every tile of level z under the node, falling back to the level that exists
            let t = 256.0 * (2.0f64).powi(z);
            let (x0, y0) = ((x as f64 / t).floor() as u32, (y as f64 / t).floor() as u32);
            let (x1, y1) = ((((x + size) as f64 - 1e-3) / t).floor() as u32, (((y + size) as f64 - 1e-3) / t).floor() as u32);
            for ty in y0..=y1 {
                for tx in x0..=x1 {
                    let mut id = TileId { z, x: tx, y: ty };
                    let mut target = None;
                    while id.z <= self.index.z_hi {
                        if self.index.has(id) && target.is_none() {
                            target = Some(id);
                        }
                        if let Some(s) = self.slots.get_mut(&id) {
                            s.1 = frame; // in use: this, or the ancestor standing in for it
                            break;
                        }
                        id = TileId { z: id.z + 1, x: id.x / 2, y: id.y / 2 };
                    }
                    if let Some(t) = target {
                        if !self.slots.contains_key(&t) {
                            out.push((d2, t));
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.dedup_by_key(|w| w.1);
        let mut seen = std::collections::HashSet::new();
        let mut out: Vec<TileId> = out.into_iter().filter_map(|w| seen.insert(w.1).then_some(w.1)).collect();
        // ask for no more than there is room for: a tile that cannot be kept would be
        // fetched, dropped and asked for again, for ever. The nearest get the room.
        let room = self.free.len() + self.slots.iter().filter(|(k, s)| k.z < self.pin_z && s.1 < frame).count();
        out.truncate(room);
        out
    }

    /// Side of the table at the finest level, in tiles: the top level is one
    /// tile, and each finer level doubles.
    pub fn table_side(&self) -> u32 {
        1 << (self.index.z_hi - self.index.z_lo)
    }

    /// The page table, finest level first: `table()[k]` is level `z_lo + k`,
    /// `table_side() >> k` texels a side, row 0 = SOUTH.
    pub fn table(&self) -> Vec<Vec<u32>> {
        let levels = (self.index.z_hi - self.index.z_lo + 1) as usize;
        let mut out: Vec<Vec<u32>> = vec![Vec::new(); levels];
        for k in (0..levels).rev() {
            let side = (self.table_side() >> k) as usize;
            let z = self.index.z_lo + k as i32;
            let mut t = vec![NO_PAGE; side * side];
            for y in 0..side {
                for x in 0..side {
                    t[y * side + x] = match self.slots.get(&TileId { z, x: x as u32, y: y as u32 }) {
                        Some(s) => entry(s.0, k as u32),
                        None if k + 1 < levels => out[k + 1][(y / 2) * (side / 2) + x / 2],
                        None => NO_PAGE,
                    };
                }
            }
            out[k] = t;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> TileIndex {
        // levels -1..=2: the top is one tile; level -1 exists only in the south-west quarter
        let mut ids = vec![TileId { z: 2, x: 0, y: 0 }];
        for z in [1, 0] {
            let n = 1u32 << (2 - z);
            for y in 0..n {
                for x in 0..n {
                    ids.push(TileId { z, x, y });
                }
            }
        }
        for y in 0..4 {
            for x in 0..4 {
                ids.push(TileId { z: -1, x, y });
            }
        }
        TileIndex::new([0.0, 0.0], 0.0, 0.0, ids, &[-1])
    }

    #[test]
    fn the_table_names_the_finest_resident_tile_over_every_texel() {
        let mut p = ImagePager::new(index(), 64, 2);
        let top = p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        let a = p.insert(TileId { z: 0, x: 1, y: 2 }).unwrap();
        let b = p.insert(TileId { z: -1, x: 2, y: 5 }).unwrap(); // inside level-0 tile (1, 2)
        let t = p.table();
        assert_eq!(p.table_side(), 8);
        assert_eq!(t.len(), 4);
        assert_eq!(t[3], vec![entry(top, 3)]);
        // level 0 (index 1): its own page at (1,2), the top everywhere else
        assert_eq!(t[1][2 * 4 + 1], entry(a, 1));
        assert_eq!(t[1][0], entry(top, 3));
        // finest level: its own page, the level-0 page for its siblings, the top elsewhere
        assert_eq!(t[0][5 * 8 + 2], entry(b, 0));
        assert_eq!(t[0][5 * 8 + 3], entry(a, 1));
        assert_eq!(t[0][7 * 8 + 7], entry(top, 3));
    }

    #[test]
    fn ground_seen_at_a_low_angle_is_asked_for_at_the_level_its_long_pixels_need() {
        let mut p = ImagePager::new(index(), 64, 2);
        p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        // 800 ft away: 1 ft across a pixel. From 800 ft up that is level 0;
        let node = |above: f32| Selection { drawn: vec![([0.0, 0.0, 256.0], (800.0f32).powi(2), above)], ..Default::default() };
        assert!(p.want(&node(800.0), 800.0, 1.0).iter().all(|t| t.z == 0));
        // from 100 ft up the pixel is 8 ft long: with one tap, level 3 -> the coarsest there is (2), which is resident;
        assert!(p.want(&node(100.0), 800.0, 1.0).is_empty());
        // with 8 taps the finer level serves again; with 4, one level coarser
        assert!(p.want(&node(100.0), 800.0, 8.0).iter().all(|t| t.z == 0));
        assert!(p.want(&node(100.0), 800.0, 4.0).iter().all(|t| t.z == 1));
        // an eye level with the ground (or under it) does not ask for nothing at all
        assert!(p.want(&node(0.0), 800.0, 8.0).iter().all(|t| t.z == 2) || p.want(&node(0.0), 800.0, 8.0).is_empty());
    }

    #[test]
    fn it_asks_for_the_level_whose_pixels_match_the_screen() {
        let mut p = ImagePager::new(index(), 64, 2);
        p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        let px_per_rad = 800.0;
        let near = Selection { drawn: vec![([0.0, 0.0, 64.0], (300.0f32).powi(2), 300.0)], ..Default::default() }; // 0.375 ft/px -> level -2 -> clamps to -1
        let w = p.want(&near, px_per_rad, 1.0);
        assert!(!w.is_empty() && w.iter().all(|t| t.z == -1), "{w:?}");
        let far = Selection { drawn: vec![([0.0, 0.0, 256.0], (2000.0f32).powi(2), 2000.0)], ..Default::default() }; // 2.5 ft/px -> level 1
        let w = p.want(&far, px_per_rad, 1.0);
        assert_eq!(w, vec![TileId { z: 1, x: 0, y: 0 }]);
        // once resident it is no longer asked for
        p.insert(TileId { z: 1, x: 0, y: 0 }).unwrap();
        assert!(p.want(&far, px_per_rad, 1.0).is_empty());
    }

    #[test]
    fn where_the_fine_level_does_not_exist_it_asks_for_the_one_that_does() {
        let mut p = ImagePager::new(index(), 64, 2);
        p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        // north-east corner: level -1 has no tile there
        let s = Selection { drawn: vec![([900.0, 900.0, 64.0], 100.0, 10.0)], ..Default::default() };
        let w = p.want(&s, 800.0, 1.0);
        assert_eq!(w, vec![TileId { z: 0, x: 3, y: 3 }]);
    }

    #[test]
    fn eviction_spares_the_pinned_level_and_what_is_in_use() {
        let mut p = ImagePager::new(index(), 3, 2);
        p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        p.insert(TileId { z: 1, x: 0, y: 0 }).unwrap();
        p.insert(TileId { z: 1, x: 1, y: 0 }).unwrap();
        // nothing has aged: no room
        assert!(p.insert(TileId { z: 1, x: 0, y: 1 }).is_none());
        // two frames using only the first level-1 tile: the other one ages out
        let s = Selection { drawn: vec![([0.0, 0.0, 256.0], (2000.0f32).powi(2), 2000.0)], ..Default::default() };
        p.want(&s, 800.0, 1.0);
        p.want(&s, 800.0, 1.0);
        assert!(p.insert(TileId { z: 1, x: 0, y: 1 }).is_some());
        assert!(p.is_resident(TileId { z: 2, x: 0, y: 0 }) && p.is_resident(TileId { z: 1, x: 0, y: 0 }) && !p.is_resident(TileId { z: 1, x: 1, y: 0 }));
    }

    #[test]
    fn a_view_asks_for_no_more_than_there_is_room_for() {
        // room for three; the top is pinned and resident, and the view could use sixteen level-0 tiles
        let mut p = ImagePager::new(index(), 3, 2);
        p.insert(TileId { z: 2, x: 0, y: 0 }).unwrap();
        let s = Selection { drawn: vec![([0.0, 0.0, 1024.0], (300.0f32).powi(2), 300.0)], ..Default::default() };
        let w = p.want(&s, 800.0, 1.0);
        assert!(!w.is_empty() && w.len() <= 2, "asked for {} with two layers free", w.len());
        for id in &w {
            assert!(p.insert(*id).is_some(), "and everything asked for fits");
        }
        assert_eq!(p.want(&s, 800.0, 1.0), vec![], "full of tiles in use: nothing more is asked for");
    }
}
