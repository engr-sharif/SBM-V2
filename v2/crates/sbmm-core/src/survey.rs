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
//! ONE THING the tiles do not say. A tile node takes the value of the first
//! grid, finest first, that has ground there — which is what a view wants and
//! not always what a grid holds: where the 1-ft survey has a hole, the 1-ft
//! level's even nodes carry the 2-ft survey's ground. An analysis of the 1-ft
//! grid must see the hole; and the 2-ft survey is its own product, not the
//! 1-ft thinned, so under the 1-ft surveys its level's tiles are not its
//! values at all. So where a grid's tiles are not purely its own the pack
//! carries a second tile beside the first — in the layer `own-<grid>`, the
//! same form, each node 0 (as the level's tile has it), 0xFFFF (this grid has
//! no ground here) or the grid's own value — and a window is answered from both.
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

/// In a grid's own tile: this node is as the level's tile has it.
pub const AS_TILE: u16 = 0;
/// In a grid's own tile: the grid has no ground at this node (though the level's tile does).
pub const NONE: u16 = 0xFFFF;

/// The manifest's layer that holds a grid's own tiles, if it has any.
pub fn own_layer(grid: &str) -> String {
    format!("own-{grid}")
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
    /// Per grid: its own tiles, where the pack has them, and those in hand.
    own_files: Vec<HashMap<TileId, String>>,
    owns: Vec<HashMap<TileId, Vec<u16>>>,
    /// What each file is: a tile of the survey (`None`) or of a grid's own.
    /// A file is named for its content, so two grids' own tiles that say the
    /// same of the same square are one file.
    by_file: HashMap<String, Vec<(Option<usize>, TileId)>>,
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
        let mut by_file: HashMap<String, Vec<(Option<usize>, TileId)>> = HashMap::new();
        for (id, f) in &files {
            by_file.entry(f.clone()).or_default().push((None, *id));
        }
        let mut own_files = Vec::new();
        for (k, g) in m.grids.iter().enumerate() {
            let mut own = HashMap::new();
            for (&z, lv) in m.layers.get(&own_layer(&g.name)).iter().flat_map(|l| &l.levels) {
                for t in &lv.tiles {
                    let id = TileId { z, x: t.0, y: t.1 };
                    by_file.entry(t.3.clone()).or_default().push((Some(k), id));
                    own.insert(id, t.3.clone());
                }
            }
            own_files.push(own);
        }
        Some(Survey { origin: l.origin.unwrap_or(m.origin), zmin: l.zmin, step: l.step, grids: m.grids.clone(), files, tiles: HashMap::new(), owns: vec![HashMap::new(); own_files.len()], own_files, by_file, clock: 0, keep: 600 })
    }

    /// A file asked for has arrived. True if it was one of the survey's.
    pub fn put(&mut self, file: &str, bytes: &[u8]) -> Result<bool, PackError> {
        let Some(what) = self.by_file.get(file).cloned() else { return Ok(false) };
        let t = HeightTile::from_bytes(bytes)?;
        if what.iter().any(|(_, id)| (t.z, t.x, t.y) != (id.z, id.x, id.y)) {
            return Err(PackError::Corrupt("a tile is not the one its file is named for"));
        }
        for (own, id) in what {
            match own {
                Some(g) => {
                    self.owns[g].insert(id, t.data.clone());
                }
                None => {
                    self.clock += 1;
                    self.tiles.insert(id, (t.data.clone(), self.clock));
                }
            }
        }
        // the least lately read go when there are too many
        if self.tiles.len() > self.keep {
            let mut by_age: Vec<(u64, TileId)> = self.tiles.iter().map(|(id, t)| (t.1, *id)).collect();
            by_age.sort_unstable();
            for (_, id) in by_age.iter().take(self.tiles.len() - self.keep / 4 * 3) {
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
        for ty in ty0.max(0)..=ty1 {
            for tx in tx0.max(0)..=tx1 {
                let id = TileId { z, x: tx as u32, y: ty as u32 };
                lacking.extend(self.files.get(&id).filter(|_| !self.tiles.contains_key(&id)).cloned());
                lacking.extend(self.own_files[grid].get(&id).filter(|_| !self.owns[grid].contains_key(&id)).cloned());
            }
        }
        if !lacking.is_empty() {
            return Err(lacking);
        }
        let (sw, sh) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        let mut out = vec![f32::NAN; sw * sh];
        // a height as the survey's own raster gives it: worked in double precision and kept in
        // single, which is what the current app's grids hold (the tile's own scale, where a pack does not say)
        let (zmin, step) = if g.step > 0.0 { (g.zmin, g.step) } else { (self.zmin as f64, self.step as f64) };
        let decode = |v: u16| (zmin + (v as f64 - 1.0) * step) as f32;
        self.clock += 1;
        for ty in ty0.max(0)..=ty1 {
            for tx in tx0.max(0)..=tx1 {
                let id = TileId { z, x: tx as u32, y: ty as u32 };
                let Some(t) = self.tiles.get_mut(&id) else { continue };
                t.1 = self.clock;
                // where this grid's own tile says otherwise, it is the one that is read
                let own = self.owns[grid].get(&id);
                // the tile's nodes in the grid's own numbering
                let (ti, tj) = (tx * tile - gi, ty * tile - gj);
                for j in j0.max(tj)..=j1.min(tj + tile) {
                    let row = ((j - tj) * n) as usize;
                    for i in i0.max(ti)..=i1.min(ti + tile) {
                        let v = match own.map_or(AS_TILE, |o| o[row + (i - ti) as usize]) {
                            AS_TILE => t.0[row + (i - ti) as usize],
                            NONE => 0,
                            mine => mine,
                        };
                        if v != 0 {
                            out[(j - j0) as usize * sw + (i - i0) as usize] = decode(v);
                        }
                    }
                }
            }
        }
        Ok(Some(Window { x0: g.x0, y0: g.y0, cell: g.cell, w: g.w as usize, h: g.h as usize, i0: i0 as usize, j0: j0 as usize, sw, sh, z: out }))
    }

    /// The coarsest height step of the survey's grids: what a comparison with
    /// another raster allows the ground (the current app's `zstepGround`).
    pub fn zstep(&self) -> f64 {
        self.grids.iter().map(|g| if g.step > 0.0 { g.step } else { self.step as f64 }).fold(0.0, f64::max)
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
            grids: vec![SourceGrid { name: "g".into(), x0: O[0] + 20.0, y0: O[1] + 10.0, cell: 1.0, w: 480, h: 300, zmin: 0.0, step: 0.0 }],
            lonlat: None,
            pools: Vec::new(),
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
        assert!(s.put("a", &tile(0, 0)).unwrap());
        assert_eq!(s.window(0, b, 2), Err(vec!["b".to_string()]));
        assert!(s.put("b", &tile(1, 0)).unwrap());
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
        for (f, x, y) in [("a", 0, 0), ("b", 1, 0), ("c", 0, 1)] {
            s.put(f, &tile(x, y)).unwrap();
        }
        let w = s.window(0, b, 0).unwrap().unwrap();
        assert_eq!(w.node(190, 250), z(210, 260), "in tile c");
        assert!(w.node(250, 250).is_nan(), "where no tile is, no ground");
        // the grid's last node is kept; a box beyond it is nothing; a tile that is not the survey's is refused
        assert_eq!((w.i0 + w.sw - 1, w.j0 + w.sh - 1), (280, 290));
        assert_eq!(s.window(0, [0.0, 0.0, 10.0, 10.0], 2), Ok(None));
        assert!(!s.put("z", &tile(0, 0)).unwrap(), "a file the survey does not name");
        assert!(s.put("a", &tile(1, 0)).is_err(), "a tile that is not the one its file is named for");
        assert_eq!(s.windows(b, 0).unwrap().len(), 1);
    }

    #[test]
    fn what_a_grid_s_tiles_hold_that_is_not_its_own_is_taken_out_and_its_own_put_in() {
        let mut m = manifest();
        // the grid's own tile beside tile a: no ground at lattice node (255, 30) though the tile has it,
        // and a value of its own at (250, 40), the grid's node (230, 30). (A node on a tile's edge is in
        // two tiles, and a pack's builder writes it the same in both.)
        let n = NODES as usize;
        let mut own = vec![AS_TILE; n * n];
        own[30 * n + 255] = NONE;
        own[40 * n + 250] = 77;
        let own = HeightTile::new(0, 0, 0, 100.0, 0.5, own).to_bytes(6);
        let mut levels = BTreeMap::new();
        levels.insert(0, Level { cell: 1.0, partial: true, tiles: vec![TileRef(0, 0, 0, "own-a".into())] });
        m.layers.insert(own_layer("g"), Layer { kind: "own".into(), mime: None, zmin: 100.0, step: 0.5, levels, origin: None, water: None });
        let mut s = Survey::from_manifest(&m, "h").unwrap();
        s.put("a", &tile(0, 0)).unwrap();
        s.put("b", &tile(1, 0)).unwrap();
        let b = [O[0] + 250.0, O[1] + 30.0, O[0] + 330.5, O[1] + 60.0];
        assert_eq!(s.window(0, b, 2), Err(vec!["own-a".to_string()]), "a window is not answered until the grid's own tile is in hand");
        assert!(s.put("own-a", &own).unwrap());
        let w = s.window(0, b, 2).unwrap().unwrap();
        // a second grid whose own tile is the same bytes shares the file, and one arrival serves both
        let mut m2 = m.clone();
        m2.grids.push(SourceGrid { name: "g2".into(), ..m.grids[0].clone() });
        m2.layers.insert(own_layer("g2"), m.layers[&own_layer("g")].clone());
        let mut s2 = Survey::from_manifest(&m2, "h").unwrap();
        for (f, t) in [("a", tile(0, 0)), ("b", tile(1, 0)), ("own-a", own.clone())] {
            s2.put(f, &t).unwrap();
        }
        let bits = |z: &[f32]| z.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert!(bits(&s2.window(1, b, 2).unwrap().unwrap().z) == bits(&w.z), "the second grid reads as the first");
        assert!(w.node(235, 20).is_nan());
        assert_eq!(w.node(230, 30), 100.0 + 76.0 * 0.5);
        assert_eq!((w.node(234, 20), w.node(313, 52)), (z(254, 30), z(333, 62)), "and every other node is the tile's");
    }

    #[test]
    fn a_node_on_a_tile_s_far_edge_is_read_from_that_tile() {
        let mut s = Survey::from_manifest(&manifest(), "h").unwrap();
        s.put("a", &tile(0, 0)).unwrap();
        // lattice node 256 is tile a's far edge: a box that ends on it needs only a
        let b = [O[0] + 240.0, O[1] + 20.0, O[0] + 256.0, O[1] + 30.0];
        let w = s.window(0, b, 0).unwrap().unwrap();
        assert_eq!(w.node(236, 15), z(256, 25));
    }
}
