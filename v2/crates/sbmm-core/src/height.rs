//! Height data: a quantised grid and its pyramid.
//!
//! THE QUANTISATION IS THE APP'S OWN. The survey ships as terrain-RGB:
//! `v = R*256 + G`, `z = zmin + (v - 1) * step`, `v == 0` is NoData. That is a
//! 16-bit integer per node, and it is kept as one all the way to the GPU
//! (`R16Uint`, read with `textureLoad`): what is drawn and what is analysed are
//! the same integers, so the two cannot disagree by rounding.
//!
//! A coarser level is a DECIMATION (every second node), never an average. A
//! level-`l` sample at an even node is therefore exactly the level-`l+1` sample
//! there, which is what lets two levels of detail meet without a crack.

/// NoData in the quantised grid.
pub const NODATA: u16 = 0;

/// One level of a height pyramid: `w * h` quantised nodes, row 0 = SOUTH.
#[derive(Clone, Debug)]
pub struct Level {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u16>,
}

impl Level {
    #[inline]
    pub fn at(&self, i: u32, j: u32) -> u16 {
        self.data[(j * self.w + i) as usize]
    }
}

/// A height grid with its decimation pyramid and a min/max tree for culling.
#[derive(Clone, Debug)]
pub struct HeightPyramid {
    /// World position of node (0, 0) of level 0 — the south-west node.
    pub x0: f64,
    pub y0: f64,
    /// Node spacing of level 0, feet.
    pub cell: f64,
    pub zmin: f32,
    pub step: f32,
    pub levels: Vec<Level>,
}

impl HeightPyramid {
    /// Build the pyramid from level 0. `levels` is how many levels to keep in
    /// all (level 0 included); decimation stops early when a side reaches 1.
    pub fn build(x0: f64, y0: f64, cell: f64, zmin: f32, step: f32, w: u32, h: u32, data: Vec<u16>, levels: u32) -> Self {
        assert_eq!(data.len(), (w * h) as usize, "height data does not match its size");
        let mut out = vec![Level { w, h, data }];
        while (out.len() as u32) < levels {
            let p = out.last().unwrap();
            if p.w <= 1 || p.h <= 1 {
                break;
            }
            let (nw, nh) = (p.w.div_ceil(2), p.h.div_ceil(2));
            let mut d = Vec::with_capacity((nw * nh) as usize);
            for j in 0..nh {
                let row = (j * 2 * p.w) as usize;
                for i in 0..nw {
                    d.push(p.data[row + (i * 2) as usize]);
                }
            }
            out.push(Level { w: nw, h: nh, data: d });
        }
        HeightPyramid { x0, y0, cell, zmin, step, levels: out }
    }

    #[inline]
    pub fn decode(&self, v: u16) -> f32 {
        if v == NODATA {
            f32::NAN
        } else {
            self.zmin + (v as f32 - 1.0) * self.step
        }
    }

    /// Elevation range over the whole grid, ignoring NoData.
    pub fn range(&self) -> (f32, f32) {
        let top = self.levels.last().unwrap();
        // the top level is a decimation, so scan level 0 for the true range
        let _ = top;
        let (mut lo, mut hi) = (u16::MAX, 0u16);
        for &v in &self.levels[0].data {
            if v != NODATA {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        if lo > hi {
            return (0.0, 0.0);
        }
        (self.decode(lo), self.decode(hi))
    }
}

/// Min/max elevation of every quadtree node, for culling and for measuring a
/// node's distance from the eye in three dimensions.
///
/// Level `l` of the tree holds nodes of `leaf << l` cells a side; entry
/// `(i, j)` covers level-0 nodes `[i*n, (i+1)*n]` inclusive (a node's mesh
/// reaches its far edge), with `n = leaf << l`.
#[derive(Clone, Debug)]
pub struct MinMaxTree {
    pub leaf: u32,
    pub levels: Vec<MinMaxLevel>,
}

#[derive(Clone, Debug)]
pub struct MinMaxLevel {
    pub nx: u32,
    pub ny: u32,
    /// `(min, max)` quantised; `(u16::MAX, 0)` where the node holds no data.
    pub mm: Vec<(u16, u16)>,
}

impl MinMaxTree {
    pub fn build(p: &HeightPyramid, leaf: u32, levels: u32) -> Self {
        let l0 = &p.levels[0];
        let nx = (l0.w - 1).div_ceil(leaf).max(1);
        let ny = (l0.h - 1).div_ceil(leaf).max(1);
        let mut mm = vec![(u16::MAX, 0u16); (nx * ny) as usize];
        for nj in 0..ny {
            for ni in 0..nx {
                let (mut lo, mut hi) = (u16::MAX, 0u16);
                let j1 = ((nj + 1) * leaf).min(l0.h - 1);
                let i1 = ((ni + 1) * leaf).min(l0.w - 1);
                for j in nj * leaf..=j1 {
                    let row = (j * l0.w) as usize;
                    for i in ni * leaf..=i1 {
                        let v = l0.data[row + i as usize];
                        if v != NODATA {
                            lo = lo.min(v);
                            hi = hi.max(v);
                        }
                    }
                }
                mm[(nj * nx + ni) as usize] = (lo, hi);
            }
        }
        let mut out = vec![MinMaxLevel { nx, ny, mm }];
        while (out.len() as u32) < levels {
            let p = out.last().unwrap();
            let (nx, ny) = (p.nx.div_ceil(2), p.ny.div_ceil(2));
            let mut mm = vec![(u16::MAX, 0u16); (nx * ny) as usize];
            for j in 0..p.ny {
                for i in 0..p.nx {
                    let (lo, hi) = p.mm[(j * p.nx + i) as usize];
                    let e = &mut mm[((j / 2) * nx + i / 2) as usize];
                    e.0 = e.0.min(lo);
                    e.1 = e.1.max(hi);
                }
            }
            out.push(MinMaxLevel { nx, ny, mm });
        }
        MinMaxTree { leaf, levels: out }
    }

    /// `(min, max)` of node `(i, j)` at `level`, or `None` where it has no data
    /// or lies outside the grid.
    #[inline]
    pub fn get(&self, level: u32, i: u32, j: u32) -> Option<(u16, u16)> {
        let l = self.levels.get(level as usize)?;
        if i >= l.nx || j >= l.ny {
            return None;
        }
        let (lo, hi) = l.mm[(j * l.nx + i) as usize];
        (lo <= hi).then_some((lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(w: u32, h: u32) -> HeightPyramid {
        let mut d = Vec::new();
        for j in 0..h {
            for i in 0..w {
                d.push((1 + i + j * 3) as u16);
            }
        }
        HeightPyramid::build(1000.0, 2000.0, 2.0, 100.0, 0.02, w, h, d, 6)
    }

    #[test]
    fn a_coarser_level_is_a_decimation() {
        let p = ramp(65, 49);
        for l in 1..p.levels.len() {
            let (a, b) = (&p.levels[l - 1], &p.levels[l]);
            assert_eq!(b.w, a.w.div_ceil(2));
            for j in 0..b.h {
                for i in 0..b.w {
                    assert_eq!(b.at(i, j), a.at(i * 2, j * 2), "level {l} node {i},{j}");
                }
            }
        }
    }

    #[test]
    fn decode_is_the_terrain_rgb_rule() {
        let p = ramp(4, 4);
        assert!(p.decode(0).is_nan());
        assert_eq!(p.decode(1), 100.0);
        assert!((p.decode(51) - 101.0).abs() < 1e-4);
    }

    #[test]
    fn the_minmax_tree_bounds_every_node_it_covers() {
        let p = ramp(130, 70);
        let t = MinMaxTree::build(&p, 16, 4);
        let l0 = &p.levels[0];
        for (lv, tl) in t.levels.iter().enumerate() {
            let n = 16u32 << lv;
            for nj in 0..tl.ny {
                for ni in 0..tl.nx {
                    let (lo, hi) = t.get(lv as u32, ni, nj).unwrap();
                    for j in nj * n..=((nj + 1) * n).min(l0.h - 1) {
                        for i in ni * n..=((ni + 1) * n).min(l0.w - 1) {
                            let v = l0.at(i, j);
                            assert!(v >= lo && v <= hi);
                        }
                    }
                }
            }
        }
    }
}
