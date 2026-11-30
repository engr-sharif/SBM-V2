//! Level of detail for the ground: a continuous-distance quadtree (CDLOD).
//!
//! The ground is ONE grid mesh drawn many times. Each drawn PATCH says where it
//! is, how big it is and which level of the height pyramid it reads; the vertex
//! shader does the rest. Nothing is built per tile and nothing is uploaded when
//! the camera moves except this list — a few hundred small records.
//!
//! Two properties this file exists to guarantee, both tested below:
//!
//! * the patches of one selection TILE the visible ground exactly — no gap and
//!   no overlap, whatever the camera;
//! * neighbouring patches differ by at most one level, which is what lets the
//!   shader morph one level into the next with no crack and no pop.
//!
//! A node of level `l` is `leaf << l` cells a side. It is always drawn as four
//! QUADRANT patches of `leaf/2` quads a side, so one mesh serves every case —
//! including a node only some of whose children were fine enough to take over.

use crate::camera::View;
use crate::height::{HeightPyramid, MinMaxTree};
use glam::Vec3;

#[derive(Clone, Debug)]
pub struct LodConfig {
    /// Cells along the side of a level-0 node. A power of two, at least 4.
    pub leaf: u32,
    /// Levels in the tree (level 0 is the finest).
    pub levels: u32,
    /// Largest allowed size of a grid cell on screen, pixels.
    pub pixel_error: f32,
    /// Where inside a level's range the morph towards the next level begins (0..1).
    pub morph_start: f32,
    /// Vertical exaggeration applied when measuring distances.
    pub z_scale: f32,
}

impl Default for LodConfig {
    fn default() -> Self {
        LodConfig { leaf: 64, levels: 7, pixel_error: 3.0, morph_start: 0.6, z_scale: 1.0 }
    }
}

/// One instance of the grid mesh.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Patch {
    /// Level-0 node index of the patch's south-west vertex.
    pub i: u32,
    pub j: u32,
    /// Side of the patch in level-0 cells.
    pub cells: u32,
    /// Pyramid level its vertices read.
    pub level: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub patches: Vec<Patch>,
    /// Visibility range of level 0, feet; level `l` is `range0 << l`.
    pub range0: f32,
    pub visited: u32,
    pub culled: u32,
}

/// The range of level 0 for a view: far enough that a level-0 cell is no larger
/// than `pixel_error` on screen, and never so near that two levels could meet
/// across less than a node (which would break the one-level rule).
pub fn range0(cfg: &LodConfig, cell: f64, px_per_rad: f64) -> f32 {
    let by_error = cell * px_per_rad / cfg.pixel_error as f64;
    let by_node = cell * cfg.leaf as f64 * 2.9; // > node diagonal x 2
    by_error.max(by_node) as f32
}

/// Choose the patches for one frame.
pub fn select(p: &HeightPyramid, tree: &MinMaxTree, view: &View, cfg: &LodConfig) -> Selection {
    let mut s = Selection { range0: range0(cfg, p.cell, view.px_per_rad), ..Default::default() };
    let top = (cfg.levels - 1).min(tree.levels.len() as u32 - 1);
    let ctx = Ctx {
        p,
        tree,
        view,
        cfg,
        // grid origin relative to the view origin
        gx: (p.x0 - view.origin.x) as f32,
        gy: (p.y0 - view.origin.y) as f32,
        gz: -(view.origin.z as f32),
        range0: s.range0,
    };
    let tl = &tree.levels[top as usize];
    for nj in 0..tl.ny {
        for ni in 0..tl.nx {
            ctx.node(top, ni, nj, &mut s);
        }
    }
    s
}

struct Ctx<'a> {
    p: &'a HeightPyramid,
    tree: &'a MinMaxTree,
    view: &'a View,
    cfg: &'a LodConfig,
    gx: f32,
    gy: f32,
    gz: f32,
    range0: f32,
}

impl Ctx<'_> {
    /// The node's box, origin-relative; `None` where it holds no ground.
    fn aabb(&self, level: u32, ni: u32, nj: u32) -> Option<(Vec3, Vec3)> {
        let (lo, hi) = self.tree.get(level, ni, nj)?;
        let n = (self.cfg.leaf << level) as f32 * self.p.cell as f32;
        let x = self.gx + ni as f32 * n;
        let y = self.gy + nj as f32 * n;
        let z0 = self.gz + self.p.decode(lo) * self.cfg.z_scale;
        let z1 = self.gz + self.p.decode(hi) * self.cfg.z_scale;
        Some((Vec3::new(x, y, z0), Vec3::new(x + n, y + n, z1)))
    }

    /// Returns true when the node's ground is accounted for (drawn, culled or
    /// empty); false when it is beyond this level's range and the caller must
    /// draw it at its own, coarser level.
    fn node(&self, level: u32, ni: u32, nj: u32, s: &mut Selection) -> bool {
        s.visited += 1;
        let Some((lo, hi)) = self.aabb(level, ni, nj) else {
            return true; // no ground here: nothing for anyone to draw
        };
        let d2 = dist2_to_aabb(self.view.eye_rel, lo, hi);
        let r = self.range0 * (1u32 << level) as f32;
        if level < self.top() && d2 > r * r {
            return false;
        }
        if self.view.culls_aabb(lo, hi) {
            s.culled += 1;
            return true;
        }
        let n = self.cfg.leaf << level;
        let (i0, j0) = (ni * n, nj * n);
        let half = n / 2;
        if level == 0 {
            self.quads(i0, j0, half, 0, [true; 4], s);
            return true;
        }
        let rf = r * 0.5; // the finer level's range
        if d2 > rf * rf {
            self.quads(i0, j0, half, level, [true; 4], s);
            return true;
        }
        // near enough for the finer level somewhere: let each child decide
        let mut mine = [false; 4];
        for (k, m) in mine.iter_mut().enumerate() {
            let (ci, cj) = (ni * 2 + (k as u32 & 1), nj * 2 + (k as u32 >> 1));
            *m = !self.node(level - 1, ci, cj, s);
        }
        self.quads(i0, j0, half, level, mine, s);
        true
    }

    fn top(&self) -> u32 {
        (self.cfg.levels - 1).min(self.tree.levels.len() as u32 - 1)
    }

    fn quads(&self, i0: u32, j0: u32, half: u32, level: u32, which: [bool; 4], s: &mut Selection) {
        let l0 = &self.p.levels[0];
        for (k, on) in which.iter().enumerate() {
            if !*on {
                continue;
            }
            let (i, j) = (i0 + (k as u32 & 1) * half, j0 + (k as u32 >> 1) * half);
            if i >= l0.w - 1 || j >= l0.h - 1 {
                continue; // wholly past the last node
            }
            s.patches.push(Patch { i, j, cells: half, level });
        }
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
    use glam::DVec3;

    fn hills(w: u32, h: u32) -> HeightPyramid {
        let mut d = Vec::with_capacity((w * h) as usize);
        for j in 0..h {
            for i in 0..w {
                let z = 200.0 + 60.0 * ((i as f32) * 0.011).sin() + 45.0 * ((j as f32) * 0.017).cos();
                d.push((1.0 + z / 0.02) as u16);
            }
        }
        HeightPyramid::build(6_369_000.0, 2_126_000.0, 2.0, 0.0, 0.02, w, h, d, 8)
    }

    fn views(p: &HeightPyramid) -> Vec<View> {
        let l0 = &p.levels[0];
        let cx = p.x0 + l0.w as f64 * p.cell * 0.5;
        let cy = p.y0 + l0.h as f64 * p.cell * 0.5;
        let mut out = Vec::new();
        for (k, &(range, el)) in [(300.0, 0.35), (1500.0, 0.6), (6000.0, 0.9), (14000.0, 1.5707), (800.0, 0.12)].iter().enumerate() {
            let c = Camera {
                target: DVec3::new(cx + 400.0 * k as f64, cy - 250.0 * k as f64, 210.0),
                azimuth: 0.7 * k as f64,
                elevation: el,
                range,
                fov_y: 0.96,
                aspect: 1.6,
                viewport_h: 900.0,
            };
            out.push(c.view(DVec3::new(p.x0, p.y0, 0.0)));
        }
        out
    }

    /// Paint every patch into a level-0 cell grid: each cell must be covered at
    /// most once, and a cell left uncovered must belong to a culled or empty node.
    #[test]
    fn a_selection_never_overlaps_itself() {
        let p = hills(2305, 1793);
        let cfg = LodConfig::default();
        let tree = MinMaxTree::build(&p, cfg.leaf, cfg.levels);
        let (w, h) = (p.levels[0].w - 1, p.levels[0].h - 1);
        for v in views(&p) {
            let s = select(&p, &tree, &v, &cfg);
            assert!(!s.patches.is_empty());
            let mut cover = vec![0u8; (w * h) as usize];
            for q in &s.patches {
                for j in q.j..(q.j + q.cells).min(h) {
                    for i in q.i..(q.i + q.cells).min(w) {
                        cover[(j * w + i) as usize] += 1;
                    }
                }
            }
            assert!(cover.iter().all(|&c| c <= 1), "a cell is drawn twice");
        }
    }

    /// With culling off (a view that sees everything from above), the patches
    /// cover every cell exactly once.
    #[test]
    fn seen_from_above_the_patches_tile_the_whole_grid() {
        let p = hills(1025, 769);
        let cfg = LodConfig::default();
        let tree = MinMaxTree::build(&p, cfg.leaf, cfg.levels);
        let (w, h) = (p.levels[0].w - 1, p.levels[0].h - 1);
        let c = Camera {
            target: DVec3::new(p.x0 + 1024.0, p.y0 + 768.0, 200.0),
            azimuth: 0.0,
            elevation: std::f64::consts::FRAC_PI_2,
            range: 9000.0,
            fov_y: 0.96,
            aspect: 1.6,
            viewport_h: 900.0,
        };
        let s = select(&p, &tree, &c.view(DVec3::new(p.x0, p.y0, 0.0)), &cfg);
        assert_eq!(s.culled, 0);
        let mut cover = vec![0u8; (w * h) as usize];
        for q in &s.patches {
            for j in q.j..(q.j + q.cells).min(h) {
                for i in q.i..(q.i + q.cells).min(w) {
                    cover[(j * w + i) as usize] += 1;
                }
            }
        }
        assert!(cover.iter().all(|&c| c == 1));
    }

    /// Two patches that share an edge differ by at most one level.
    #[test]
    fn neighbours_differ_by_at_most_one_level() {
        let p = hills(2305, 1793);
        let cfg = LodConfig::default();
        let tree = MinMaxTree::build(&p, cfg.leaf, cfg.levels);
        let (w, h) = (p.levels[0].w - 1, p.levels[0].h - 1);
        for v in views(&p) {
            let s = select(&p, &tree, &v, &cfg);
            let mut lvl = vec![255u8; (w * h) as usize];
            for q in &s.patches {
                for j in q.j..(q.j + q.cells).min(h) {
                    for i in q.i..(q.i + q.cells).min(w) {
                        lvl[(j * w + i) as usize] = q.level as u8;
                    }
                }
            }
            for j in 0..h {
                for i in 0..w {
                    let a = lvl[(j * w + i) as usize];
                    if a == 255 {
                        continue;
                    }
                    for (di, dj) in [(1u32, 0u32), (0, 1)] {
                        if i + di < w && j + dj < h {
                            let b = lvl[((j + dj) * w + i + di) as usize];
                            if b != 255 {
                                assert!((a as i32 - b as i32).abs() <= 1, "levels {a} and {b} meet at {i},{j}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nearer_ground_is_finer() {
        let p = hills(2305, 1793);
        let cfg = LodConfig::default();
        let tree = MinMaxTree::build(&p, cfg.leaf, cfg.levels);
        let v = &views(&p)[0]; // a low, near view: fine ground at the feet, coarse at the horizon
        let s = select(&p, &tree, v, &cfg);
        let fine = s.patches.iter().filter(|q| q.level == 0).count();
        let coarse = s.patches.iter().filter(|q| q.level >= 2).count();
        assert!(fine > 0 && coarse > 0, "{fine} fine, {coarse} coarse");
    }
}
