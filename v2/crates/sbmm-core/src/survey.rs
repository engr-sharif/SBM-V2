//! The survey's own nodes, read from tiles: what an analysis works on.
//!
//! The view draws the ground at whatever detail the camera calls for. A
//! quantity is not worked out on that: it is worked out on ONE of the survey's
//! grids, node for node as surveyed. Those nodes are in the pack as the height
//! tiles of the level whose cell is the grid's (a tile's node IS a grid node
//! at every level), so an analysis needs no second copy of the terrain: it
//! says which box of which grid it wants, is told which tile files it lacks,
//! and asks again when they have arrived.
//!
//! This is that bookkeeping and nothing else — no arithmetic of any analysis —
//! so it is the same on the page's thread and in a worker.

use crate::pack::{HeightTile, Manifest, PackError, SourceGrid, NODES, TILE};
use crate::terrain::TileId;
use std::collections::HashMap;

/// A box of one grid's nodes. The grid is described whole (`x0, y0, cell, w,
/// h`: its south-west node, its cell, its size in nodes); the values are those
/// of the window `i0, j0, sw, sh` of it, row 0 south, NaN where there is no
/// ground. Outside the window nothing is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub i0: usize,
    pub j0: usize,
    pub sw: usize,
    pub sh: usize,
    pub z: Vec<f32>,
}

impl Window {
    /// The value at a node of the grid, NaN outside the window.
    pub fn node(&self, i: i64, j: i64) -> f32 {
        let (a, b) = (i - self.i0 as i64, j - self.j0 as i64);
        if a < 0 || b < 0 || a >= self.sw as i64 || b >= self.sh as i64 {
            return f32::NAN;
        }
        self.z[b as usize * self.sw + a as usize]
    }
}

/// The tiles of the survey that have arrived, and what the manifest says of
/// the rest.
pub struct Survey {
    origin: [f64; 2],
    zmin: f32,
    step: f32,
    /// Finest first, as the manifest lists them.
    pub grids: Vec<SourceGrid>,
    /// Every tile the pack has, and the file it is in.
    files: HashMap<TileId, String>,
    /// Tiles in hand, each with when it was last read.
    tiles: HashMap<TileId, (Vec<u16>, u64)>,
    clock: u64,
    /// Tiles kept at most (a tile is 132 kB).
    pub keep: usize,
}

impl Survey {
    /// `layer` is the manifest's height layer that holds the survey (`"h"`).
    pub fn from_manifest(m: &Manifest, layer: &str) -> Option<Survey> {
        let l = m.layers.get(layer)?;
        let mut files = HashMap::new();
        for (&z, lv) in &l.levels {
            for t in &lv.tiles {
                files.insert(TileId { z, x: t.0, y: t.1 }, t.3.clone());
            }
        }
        Some(Survey { origin: l.origin.unwrap_or(m.origin), zmin: l.zmin, step: l.step, grids: m.grids.clone(), files, tiles: HashMap::new(), clock: 0, keep: 600 })
    }

    /// A tile file has arrived. True if it was one of the survey's.
    pub fn put(&mut self, bytes: &[u8]) -> Result<bool, PackError> {
        let t = HeightTile::from_bytes(bytes)?;
        let id = TileId { z: t.z, x: t.x, y: t.y };
        if !self.files.contains_key(&id) {
            return Ok(false);
        }
        self.clock += 1;
        self.tiles.insert(id, (t.data, self.clock));
        // the least lately read go when there are too many
        if self.tiles.len() > self.keep {
            let mut by_age: Vec<(u64, TileId)> = self.tiles.iter().map(|(id, t)| (t.1, *id)).collect();
            by_age.sort_unstable();
            for (_, id) in by_age.iter().take(self.tiles.len() - self.keep * 3 / 4) {
                self.tiles.remove(id);
            }
        }
        Ok(true)
    }

    pub fn held(&self) -> usize {
        self.tiles.len()
    }

    /// The level whose cell is a grid's.
    fn level(g: &SourceGrid) -> i32 {
        g.cell.log2().round() as i32
    }

    /// The nodes of grid `grid` over a box (`[x0, y0, x1, y1]`, world feet) and
    /// `pad` nodes round it, kept inside the grid: `Ok(None)` when the box
    /// misses the grid, `Err` with the tile files still to come otherwise.
    /// A tile the pack does not have is ground that was never surveyed: NaN.
    pub fn window(&mut self, grid: usize, b: [f64; 4], pad: i64) -> Result<Option<Window>, Vec<String>> {
        let Some(g) = self.grids.get(grid).cloned() else { return Ok(None) };
        let z = Survey::level(&g);
        let cell = (2.0f64).powi(z);
        let (i0, j0) = ((((b[0] - g.x0) / cell).floor() as i64 - pad).max(0), (((b[1] - g.y0) / cell).floor() as i64 - pad).max(0));
        let (i1, j1) = ((((b[2] - g.x0) / cell).ceil() as i64 + pad).min(g.w as i64 - 1), (((b[3] - g.y0) / cell).ceil() as i64 + pad).min(g.h as i64 - 1));
        if i1 < i0 || j1 < j0 {
            return Ok(None);
        }
        // the grid's south-west node in the level's lattice
        let (gi, gj) = (((g.x0 - self.origin[0]) / cell).round() as i64, ((g.y0 - self.origin[1]) / cell).round() as i64);
        let (tile, n) = (TILE as i64, NODES as i64);
        // a tile holds the nodes of its cells and the far edge's: the last node of the box is in the tile before, when it is an edge
        let span = |a: i64, b: i64| (a.div_euclid(tile), (b - 1).max(a).div_euclid(tile));
        let ((tx0, tx1), (ty0, ty1)) = (span(gi + i0, gi + i1), span(gj + j0, gj + j1));
        let mut lacking = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let id = TileId { z, x: tx as u32, y: ty as u32 };
                if tx >= 0 && ty >= 0 && !self.tiles.contains_key(&id) {
                    if let Some(f) = self.files.get(&id) {
                        lacking.push(f.clone());
                    }
                }
            }
        }
        if !lacking.is_empty() {
            return Err(lacking);
        }
        let (sw, sh) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        let mut out = vec![f32::NAN; sw * sh];
        self.clock += 1;
        for ty in ty0.max(0)..=ty1 {
            for tx in tx0.max(0)..=tx1 {
                let Some(t) = self.tiles.get_mut(&TileId { z, x: tx as u32, y: ty as u32 }) else { continue };
                t.1 = self.clock;
                // the tile's nodes in the grid's own numbering
                let (ti, tj) = (tx * tile - gi, ty * tile - gj);
                for j in j0.max(tj)..=j1.min(tj + tile) {
                    let row = ((j - tj) * n) as usize;
                    for i in i0.max(ti)..=i1.min(ti + tile) {
                        let v = t.0[row + (i - ti) as usize];
                        if v != 0 {
                            out[(j - j0) as usize * sw + (i - i0) as usize] = self.zmin + (v as f32 - 1.0) * self.step;
                        }
                    }
                }
            }
        }
        Ok(Some(Window { x0: g.x0, y0: g.y0, cell: g.cell, w: g.w as usize, h: g.h as usize, i0: i0 as usize, j0: j0 as usize, sw, sh, z: out }))
    }

    /// Every grid over a box, finest first, in one go: the windows, or all the
    /// files any of them lacks. A grid the box misses has no window.
    pub fn windows(&mut self, b: [f64; 4], pad: i64) -> Result<Vec<Option<Window>>, Vec<String>> {
        let mut out = Vec::new();
        let mut lacking = Vec::new();
        for g in 0..self.grids.len() {
            match self.window(g, b, pad) {
                Ok(w) => out.push(w),
                Err(mut f) => lacking.append(&mut f),
            }
        }
        if lacking.is_empty() {
            Ok(out)
        } else {
            lacking.sort();
            lacking.dedup();
            Err(lacking)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Layer, Level, TileRef};
    use std::collections::BTreeMap;

    const O: [f64; 2] = [1000.0, 2000.0];
    /// The height the test's ground has at a lattice node of level 0: a plane, and a hole.
    fn ground(i: i64, j: i64) -> u16 {
        if (300..310).contains(&i) && (40..50).contains(&j) {
            return 0;
        }
        (1 + i + 2 * j) as u16
    }
    fn tile(x: u32, y: u32) -> Vec<u8> {
        let n = NODES as i64;
        let data: Vec<u16> = (0..n * n).map(|k| ground(x as i64 * 256 + k % n, y as i64 * 256 + k / n)).collect();
        HeightTile::new(0, x, y, 100.0, 0.5, data).to_bytes(6)
    }
    fn manifest() -> Manifest {
        // level 0: three tiles of a 2 x 2 block (the fourth was never surveyed)
        let tiles = vec![TileRef(0, 0, 0, "a".into()), TileRef(1, 0, 0, "b".into()), TileRef(0, 1, 0, "c".into())];
        let mut levels = BTreeMap::new();
        levels.insert(0, Level { cell: 1.0, partial: false, tiles });
        let mut layers = BTreeMap::new();
        layers.insert("h".to_string(), Layer { kind: "height".into(), mime: None, zmin: 100.0, step: 0.5, levels, origin: None, water: None });
        Manifest {
            version: 1,
            built: String::new(),
            origin: O,
            tile: TILE,
            layers,
            boot: Vec::new(),
            source: String::new(),
            chunks: BTreeMap::new(),
            extent: None,
            // a grid that starts 20 nodes in from the lattice's corner
            grids: vec![SourceGrid { name: "g".into(), x0: O[0] + 20.0, y0: O[1] + 10.0, cell: 1.0, w: 480, h: 300 }],
            lonlat: None,
        }
    }
    fn z(i: i64, j: i64) -> f32 {
        100.0 + (ground(i, j) as f32 - 1.0) * 0.5
    }

    #[test]
    fn a_box_of_a_grid_is_its_own_nodes_and_says_which_files_it_lacks() {
        let mut s = Survey::from_manifest(&manifest(), "h").unwrap();
        // a box across the join of tiles a and b
        let b = [O[0] + 250.0, O[1] + 30.0, O[0] + 330.5, O[1] + 60.0];
        assert_eq!(s.window(0, b, 2), Err(vec!["a".to_string(), "b".to_string()]));
        assert!(s.put(&tile(0, 0)).unwrap());
        assert_eq!(s.window(0, b, 2), Err(vec!["b".to_string()]));
        assert!(s.put(&tile(1, 0)).unwrap());
        let w = s.window(0, b, 2).unwrap().unwrap();
        // the grid's node (i, j) is the lattice's (i + 20, j + 10)
        assert_eq!((w.i0, w.j0, w.sw, w.sh), (228, 18, 86, 35));
        for (i, j) in [(228, 18), (236, 20), (235, 30), (313, 52), (260, 25)] {
            assert_eq!(w.node(i, j), z(i + 20, j + 10), "node {i},{j}");
        }
        // the hole is no ground, and outside the window nothing is known
        assert!(w.node(285, 35).is_nan() && w.node(227, 18).is_nan() && w.node(314, 20).is_nan());
        assert_eq!((w.x0, w.y0, w.w, w.h), (O[0] + 20.0, O[1] + 10.0, 480, 300), "the grid is described whole");
    }

    #[test]
    fn ground_never_surveyed_is_not_waited_for_and_a_box_off_the_grid_is_nothing() {
        let mut s = Survey::from_manifest(&manifest(), "h").unwrap();
        // the north-east tile does not exist: only c (north-west) is asked for, with a and b
        let b = [O[0] + 200.0, O[1] + 200.0, O[0] + 300.0, O[1] + 300.0];
        assert_eq!(s.window(0, b, 0), Err(vec!["a".to_string(), "b".to_string(), "c".to_string()]));
        for (x, y) in [(0, 0), (1, 0), (0, 1)] {
            s.put(&tile(x, y)).unwrap();
        }
        let w = s.window(0, b, 0).unwrap().unwrap();
        assert_eq!(w.node(190, 250), z(210, 260), "in tile c");
        assert!(w.node(250, 250).is_nan(), "where no tile is, no ground");
        // the grid's last node is kept; a box beyond it is nothing; a tile that is not the survey's is refused
        assert_eq!((w.i0 + w.sw - 1, w.j0 + w.sh - 1), (280, 290));
        assert_eq!(s.window(0, [0.0, 0.0, 10.0, 10.0], 2), Ok(None));
        assert!(!s.put(&HeightTile::new(3, 9, 9, 100.0, 0.5, vec![1; (NODES * NODES) as usize]).to_bytes(6)).unwrap());
        assert_eq!(s.windows(b, 0).unwrap().len(), 1);
    }

    #[test]
    fn a_node_on_a_tile_s_far_edge_is_read_from_that_tile() {
        let mut s = Survey::from_manifest(&manifest(), "h").unwrap();
        s.put(&tile(0, 0)).unwrap();
        // lattice node 256 is tile a's far edge: a box that ends on it needs only a
        let b = [O[0] + 240.0, O[1] + 20.0, O[0] + 256.0, O[1] + 30.0];
        let w = s.window(0, b, 0).unwrap().unwrap();
        assert_eq!(w.node(236, 15), z(256, 25));
    }
}
