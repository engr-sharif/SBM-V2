//! Earlier photographs of the site: which there are, and which tiles of them a view needs.
//!
//! Each is a pyramid of 512-pixel tiles over the surveyed ground, a layer of the pack of kind
//! `"past"`. They are streamed as the survey's own photograph is (`pages.rs`), and by the same
//! code: the photographs are laid side by side as BLOCKS of one great square of the lattice, and
//! one pager serves them all — so going from one year to the next and back keeps what is in
//! memory, and one small page table finds any of them. Nothing here exists until a year is asked
//! for.
//!
//! A tile covers the ground its level says (`256 * 2^z` feet a side) at twice the pixels of the
//! survey's: a level's pixels are `2^z / 2` feet. A quarter of the files, for the same picture.

use crate::pack::Manifest;
use crate::pages::ImagePager;
use crate::terrain::{Selection, TileId, TileIndex};

/// Pixels along the side of a tile.
pub const PX: u32 = 512;
/// The kind such a layer of the pack is of.
pub const KIND: &str = "past";
/// Blocks along the side of the great square (it holds the square of this many photographs), as a power of two.
const SIDE_LOG2: i32 = 2;

pub struct Album {
    names: Vec<String>,
    pub pager: ImagePager,
    /// The level at which one tile holds the whole site: a block's side, and the coarsest there is.
    pub top: i32,
}

impl Album {
    /// The pack's earlier photographs, by name; none where it has none. `layers`: how many tiles the
    /// graphics card is to hold of them.
    pub fn from_manifest(m: &Manifest, layers: u32) -> Option<Album> {
        let of: Vec<_> = m.layers.iter().filter(|(_, l)| l.kind == KIND).take(1 << (2 * SIDE_LOG2)).collect();
        let top = of.iter().filter_map(|(_, l)| l.levels.keys().next_back().copied()).max()?;
        let mut ids = Vec::new();
        for (k, (_, l)) in of.iter().enumerate() {
            for (&z, lv) in &l.levels {
                ids.extend(lv.tiles.iter().filter_map(|t| at(k, top, TileId { z, x: t.0, y: t.1 })));
            }
        }
        let mut index = TileIndex::new(m.origin, 0.0, 0.0, ids, &[]);
        // the table reaches over every block, though no tile is as large as two of them
        index.z_hi = top + SIDE_LOG2;
        let mut pager = ImagePager::new(index, layers, top);
        // (a tile has twice the pixels its level's name says)
        pager.sharpness = 0.5;
        Some(Album { names: of.into_iter().map(|(n, _)| n.clone()).collect(), pager, top })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }
    pub fn name(&self, k: usize) -> &str {
        &self.names[k]
    }

    /// Where the south-west corner of photograph `k`'s block lies in the great square, feet.
    pub fn corner(&self, k: usize) -> [f32; 2] {
        let side = 256.0 * (2.0f32).powi(self.top);
        let (x, y) = block(k);
        [x as f32 * side, y as f32 * side]
    }

    /// Can photograph `k` be shown: is the tile of it that holds the whole site here?
    pub fn ready(&self, k: usize) -> bool {
        at(k, self.top, TileId { z: self.top, x: 0, y: 0 }).is_some_and(|id| self.pager.is_resident(id))
    }

    /// Room for a tile of photograph `k`: the layer of the store it goes in.
    pub fn insert(&mut self, k: usize, id: TileId) -> Option<u32> {
        self.pager.insert(at(k, self.top, id)?)
    }

    /// What of photographs `shown` the view would use if it had it, most wanted first: the whole
    /// of each at its coarsest, then the pieces the ground in view calls for, nearest first.
    pub fn want(&mut self, shown: &[usize], sel: &Selection, px_per_rad: f64, aniso: f32) -> Vec<(usize, TileId)> {
        let mut out: Vec<(usize, TileId)> = shown.iter().filter(|k| !self.ready(**k)).map(|k| (*k, TileId { z: self.top, x: 0, y: 0 })).collect();
        let mut both = Selection::default();
        for k in shown {
            let c = self.corner(*k);
            both.drawn.extend(sel.drawn.iter().map(|&([x, y, s], d, up)| ([x + c[0], y + c[1], s], d, up)));
        }
        for id in self.pager.want(&both, px_per_rad, aniso) {
            let n = 1u32 << (self.top - id.z);
            let k = (id.x / n + ((id.y / n) << SIDE_LOG2)) as usize;
            if id.z < self.top {
                out.push((k, TileId { z: id.z, x: id.x % n, y: id.y % n }));
            }
        }
        out
    }
}

fn block(k: usize) -> (u32, u32) {
    (k as u32 % (1 << SIDE_LOG2), k as u32 >> SIDE_LOG2)
}

/// A tile of photograph `k`, as a tile of the great square: none that lies outside its block.
fn at(k: usize, top: i32, id: TileId) -> Option<TileId> {
    let n = 1u32 << (top - id.z).max(0);
    let (x, y) = block(k);
    (id.z <= top && id.x < n && id.y < n).then_some(TileId { z: id.z, x: id.x + x * n, y: id.y + y * n })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Layer, Level, TileRef};
    use std::collections::BTreeMap;

    /// Six photographs of 4 x 4 finest tiles (level 2, 1024 ft each) under one of 4096 ft (level 4).
    fn album(layers: u32) -> Album {
        let mut all = BTreeMap::new();
        for year in ["past1958", "past1993", "past1998", "past2005", "past2009", "past2010"] {
            let mut levels = BTreeMap::new();
            for z in 2..=4 {
                let n = 1u32 << (4 - z);
                let tiles = (0..n * n).map(|i| TileRef(i % n, i / n, 1, "x".into())).collect();
                levels.insert(z, Level { cell: 0.5 * (1 << z) as f64, partial: false, tiles });
            }
            all.insert(year.to_string(), Layer { kind: KIND.into(), mime: Some("image/jpeg".into()), zmin: 0.0, step: 0.0, levels, origin: None, water: None });
        }
        let m = Manifest { version: 1, built: "".into(), origin: [0.0, 0.0], tile: 256, layers: all, boot: vec![], source: "".into(), chunks: BTreeMap::new(), extent: None, grids: vec![], pools: vec![] };
        Album::from_manifest(&m, layers).unwrap()
    }

    /// A node of ground seen from straight above, `d` feet up.
    fn over(x: f32, y: f32, size: f32, d: f32) -> Selection {
        Selection { drawn: vec![([x, y, size], d * d, d)], ..Default::default() }
    }

    #[test]
    fn a_pack_without_them_has_none() {
        let m = Manifest { version: 1, built: "".into(), origin: [0.0, 0.0], tile: 256, layers: BTreeMap::new(), boot: vec![], source: "".into(), chunks: BTreeMap::new(), extent: None, grids: vec![], pools: vec![] };
        assert!(Album::from_manifest(&m, 8).is_none());
    }

    #[test]
    fn the_whole_site_is_asked_for_first_and_the_year_waits_for_it() {
        let mut a = album(16);
        let k = a.find("past2009").unwrap();
        assert_eq!((k, a.name(k), a.ready(k)), (4, "past2009", false));
        let w = a.want(&[k], &over(100.0, 100.0, 64.0, 800.0), 800.0, 1.0);
        assert_eq!(w[0], (k, TileId { z: 4, x: 0, y: 0 }), "{w:?}");
        a.insert(k, w[0].1).unwrap();
        assert!(a.ready(k) && !a.ready(0));
        assert!(a.want(&[k], &over(100.0, 100.0, 64.0, 800.0), 800.0, 1.0).iter().all(|w| w.1.z < 4));
    }

    #[test]
    fn a_tile_is_asked_for_at_the_level_whose_pixels_are_the_views() {
        let mut a = album(16);
        a.insert(1, TileId { z: 4, x: 0, y: 0 });
        // 2 ft of ground to a pixel: the 512-pixel tile over 1024 ft, which is level 2
        assert_eq!(a.want(&[1], &over(1100.0, 2100.0, 64.0, 1600.0), 800.0, 1.0)[0], (1, TileId { z: 2, x: 1, y: 2 }));
        // 4 ft to a pixel: level 3
        assert_eq!(a.want(&[1], &over(1100.0, 2100.0, 64.0, 3200.0), 800.0, 1.0)[0], (1, TileId { z: 3, x: 0, y: 1 }));
        // and from so far off that a pixel is coarser than the coarsest, nothing more
        assert_eq!(a.want(&[1], &over(1100.0, 2100.0, 64.0, 640_000.0), 800.0, 1.0), vec![]);
    }

    #[test]
    fn two_years_are_kept_apart_and_a_year_come_back_to_is_still_here() {
        let mut a = album(16);
        let see = over(1100.0, 2100.0, 64.0, 1600.0);
        for k in [0, 5] {
            a.insert(k, TileId { z: 4, x: 0, y: 0 });
        }
        let mut w = a.want(&[0, 5], &see, 800.0, 1.0);
        w.sort();
        // (each year's own, and the level over it, for what is sampled from further off)
        let up = TileId { z: 3, x: 0, y: 1 };
        assert_eq!(w, vec![(0, TileId { z: 2, x: 1, y: 2 }), (0, up), (5, TileId { z: 2, x: 1, y: 2 }), (5, up)]);
        let layers: Vec<u32> = w.iter().map(|(k, id)| a.insert(*k, *id).unwrap()).collect();
        assert_ne!(layers[0], layers[2]);
        // the table has each in its own block
        let t = a.pager.table();
        let (z, n) = (0usize, 4usize); // level 2 is the finest; a block is 4 tiles of it
        let side = a.pager.table_side() as usize;
        let of = |k: usize| t[z][(2 + (k / 4) * n) * side + 1 + (k % 4) * n];
        assert_eq!(of(0) & 0xffff, layers[0] + 1);
        assert_eq!(of(5) & 0xffff, layers[2] + 1);
        assert_eq!(of(1), crate::pages::NO_PAGE);
        assert_eq!(a.corner(5), [4096.0, 4096.0]);
        // one year for a while, and then the other again: nothing is fetched twice
        a.want(&[0], &see, 800.0, 1.0);
        assert_eq!(a.want(&[5], &see, 800.0, 1.0), vec![]);
    }
}
