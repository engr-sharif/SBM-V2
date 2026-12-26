//! What grows and lies on the ground close to the eye: grass, weeds and small
//! stones (`meadow.rs` and `meadow.wgsl` in sbmm-web draw them).
//!
//! None of it is surveyed and none of it is stored. It is planted on lattices
//! fixed to the world — a cell of ground has the same tuft in it whenever it is
//! looked at — in rings about the eye: close by, many small tufts; further off,
//! fewer and broader ones, until at a few hundred feet a blade is finer than a
//! pixel and the photograph alone is the ground. What a cell grows is decided
//! in the shader from the land cover, and its colour is the photograph's there.
//!
//! This half is arithmetic and is tested natively: the lattices, the map of the
//! ground round the eye that roots are set on, which blocks of a ring are in
//! view, and the shapes.

use crate::camera::View;
use glam::Vec3;
use std::ops::Range;

/// A ring of tufts about the eye.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    /// Feet between cells.
    pub spacing: f64,
    /// From how far off its tufts stand, and to where, feet from the eye.
    pub r0: f64,
    pub r1: f64,
    /// Blades to a tuft, and corners to one side of a blade below its tip.
    pub blades: usize,
    pub joints: usize,
}

/// Each ring takes over from the one before as that one's tufts sink into the ground.
pub const RINGS: [Ring; 3] = [
    Ring { spacing: 0.55, r0: 0.0, r1: 42.0, blades: 7, joints: 3 },
    Ring { spacing: 1.25, r0: 32.0, r1: 125.0, blades: 6, joints: 2 },
    Ring { spacing: 2.8, r0: 95.0, r1: 330.0, blades: 7, joints: 1 },
];
/// Stones lie on one lattice.
pub const STONES: Ring = Ring { spacing: 2.4, r0: 0.0, r1: 130.0, blades: 0, joints: 0 };
/// Nothing is planted further from the eye than this, feet.
pub const REACH: f64 = 330.0;

/// Cells along a side of a block: a ring is drawn a block at a time.
const BLOCK: i32 = 12;

/// The cells of a ring, counted from the cell the eye is over, a block after
/// another; and each block's own corner cells and place in the list.
pub struct Lattice {
    pub ring: Ring,
    pub cells: Vec<[i16; 2]>,
    blocks: Vec<([i32; 2], Range<u32>)>,
}

impl Lattice {
    pub fn new(ring: Ring) -> Lattice {
        let half = (ring.r1 / ring.spacing).ceil() as i32 + 1;
        let n = (half + BLOCK - 1) / BLOCK; // blocks each way from the middle
        let (mut cells, mut blocks) = (Vec::new(), Vec::new());
        for bj in -n..n {
            for bi in -n..n {
                let c = [bi * BLOCK, bj * BLOCK];
                // a block whose nearest corner is out of the ring's reach is never seen
                let near = |v: i32| if v > 0 { v } else if v + BLOCK < 0 { -(v + BLOCK) } else { 0 } as f64;
                if near(c[0]).hypot(near(c[1])) * ring.spacing > ring.r1 + ring.spacing * 2.0 {
                    continue;
                }
                let first = cells.len() as u32;
                for j in 0..BLOCK {
                    for i in 0..BLOCK {
                        cells.push([(c[0] + i) as i16, (c[1] + j) as i16]);
                    }
                }
                blocks.push((c, first..cells.len() as u32));
            }
        }
        Lattice { ring, cells, blocks }
    }

    /// The runs of cells to draw: the blocks in view and in reach of an eye
    /// `up` feet over the ground. `base` is the cell the eye is over (counted
    /// from the view's origin), `z` the lowest and highest ground about it, as drawn.
    pub fn in_view(&self, view: &View, base: [i64; 2], up: f64, z: [f32; 2], out: &mut Vec<Range<u32>>) {
        out.clear();
        let s = self.ring.spacing;
        let eye = [view.eye_rel.x as f64, view.eye_rel.y as f64];
        for (c, run) in &self.blocks {
            let lo = [(base[0] + c[0] as i64) as f64 * s, (base[1] + c[1] as i64) as f64 * s];
            let hi = [lo[0] + BLOCK as f64 * s, lo[1] + BLOCK as f64 * s];
            // how near and how far any of it is from the eye
            let near = |k: usize| (lo[k] - eye[k]).max(eye[k] - hi[k]).max(0.0);
            let far = |k: usize| (eye[k] - lo[k]).abs().max((hi[k] - eye[k]).abs());
            // (on a slope the ground is nearer or further than it is level: a share is left either side)
            if near(0).hypot(near(1)).hypot(up * 0.8) > self.ring.r1 || far(0).hypot(far(1)).hypot(up.abs() * 1.3 + 40.0) < self.ring.r0 {
                continue;
            }
            if view.culls_aabb(Vec3::new(lo[0] as f32 - 2.0, lo[1] as f32 - 2.0, z[0] - 1.0), Vec3::new(hi[0] as f32 + 2.0, hi[1] as f32 + 2.0, z[1] + 4.0)) {
                continue;
            }
            match out.last_mut() {
                Some(l) if l.end == run.start => l.end = run.end,
                _ => out.push(run.clone()),
            }
        }
    }
}

/// Nodes along a side of the map of the ground round the eye, and feet between them.
pub const NEAR_SIDE: usize = 337;
pub const NEAR_STEP: f64 = 2.0;
/// What a node with no ground holds.
pub const NO_GROUND: f32 = -1.0e9;
/// The map moves with the eye in steps of this many nodes.
const STRIDE: i64 = 12;

/// The ground round the eye: its height at every node of a square lattice
/// that moves with the eye. What was read stays read; only the strip the eye
/// has moved into is asked for.
pub struct NearGround {
    /// The south-west node, counted in nodes from the world's own zero.
    corner: Option<[i64; 2]>,
    pub z: Vec<f32>,
    stale: bool,
}

impl Default for NearGround {
    fn default() -> Self {
        NearGround { corner: None, z: vec![NO_GROUND; NEAR_SIDE * NEAR_SIDE], stale: true }
    }
}

impl NearGround {
    /// World feet of the south-west node.
    pub fn at(&self) -> [f64; 2] {
        self.corner.map_or([0.0; 2], |c| [c[0] as f64 * NEAR_STEP, c[1] as f64 * NEAR_STEP])
    }

    /// Finer ground has come in somewhere in this box: is any of it here? Then all of it is read again.
    pub fn changed(&mut self, b: [f64; 4]) {
        let (a, span) = (self.at(), (NEAR_SIDE - 1) as f64 * NEAR_STEP);
        if b[0] <= a[0] + span && b[2] >= a[0] && b[1] <= a[1] + span && b[3] >= a[1] {
            self.stale = true;
        }
    }

    /// Bring the map to an eye at `(x, y)`. True if it is another map than it was.
    pub fn follow(&mut self, x: f64, y: f64, height: impl Fn(f64, f64) -> Option<f32>) -> bool {
        let half = (NEAR_SIDE as i64 - 1) / 2;
        let want = |v: f64| ((v / NEAR_STEP / STRIDE as f64).round() as i64) * STRIDE - half;
        let to = [want(x), want(y)];
        let was = self.corner.filter(|_| !self.stale);
        if was == Some(to) {
            return false;
        }
        let n = NEAR_SIDE as i64;
        let mut z = vec![NO_GROUND; NEAR_SIDE * NEAR_SIDE];
        for j in 0..n {
            for i in 0..n {
                let old = was.map(|w| [to[0] + i - w[0], to[1] + j - w[1]]).filter(|o| o[0] >= 0 && o[1] >= 0 && o[0] < n && o[1] < n);
                z[(j * n + i) as usize] = match old {
                    Some(o) => self.z[(o[1] * n + o[0]) as usize],
                    None => height((to[0] + i) as f64 * NEAR_STEP, (to[1] + j) as f64 * NEAR_STEP).unwrap_or(NO_GROUND),
                };
            }
        }
        self.z = z;
        self.corner = Some(to);
        self.stale = false;
        true
    }

    /// The lowest and highest ground on the map; `None` when there is none.
    pub fn range(&self) -> Option<[f32; 2]> {
        let r = self.z.iter().filter(|v| **v > NO_GROUND).fold([f32::MAX, f32::MIN], |r, v| [r[0].min(*v), r[1].max(*v)]);
        (r[0] <= r[1]).then_some(r)
    }
}

/// A tuft: for each corner its blade, which side of it (-1, 1, or 0 at the
/// tip) and how far up (0 to 1); and the triangles.
pub fn tuft(ring: &Ring) -> (Vec<[f32; 3]>, Vec<u16>) {
    let (mut v, mut t) = (Vec::new(), Vec::new());
    for b in 0..ring.blades {
        let base = v.len() as u16;
        for j in 0..ring.joints {
            let up = j as f32 / ring.joints as f32;
            v.push([b as f32, -1.0, up]);
            v.push([b as f32, 1.0, up]);
        }
        v.push([b as f32, 0.0, 1.0]);
        for j in 0..ring.joints as u16 - 1 {
            let k = base + j * 2;
            t.extend([k, k + 1, k + 2, k + 2, k + 1, k + 3]);
        }
        let k = base + (ring.joints as u16 - 1) * 2;
        t.extend([k, k + 1, k + 2]);
    }
    (v, t)
}

/// A stone: the twenty faces of an icosahedron, its corners on the unit sphere (the shader makes each one its own).
pub fn stone() -> (Vec<[f32; 3]>, Vec<u16>) {
    let g = (1.0 + 5f32.sqrt()) * 0.5;
    let v = [[-1.0, g, 0.0], [1.0, g, 0.0], [-1.0, -g, 0.0], [1.0, -g, 0.0], [0.0, -1.0, g], [0.0, 1.0, g], [0.0, -1.0, -g], [0.0, 1.0, -g], [g, 0.0, -1.0], [g, 0.0, 1.0], [-g, 0.0, -1.0], [-g, 0.0, 1.0]]
        .iter()
        .map(|p: &[f32; 3]| (Vec3::from(*p).normalize()).to_array())
        .collect();
    let t = vec![0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8, 3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1];
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use glam::DVec3;
    use std::cell::Cell;
    use std::collections::HashSet;

    #[test]
    fn a_ring_has_every_cell_in_its_reach_once() {
        for r in RINGS.iter().chain([&STONES]) {
            let l = Lattice::new(*r);
            let set: HashSet<_> = l.cells.iter().copied().collect();
            assert_eq!(set.len(), l.cells.len(), "a cell twice");
            let n = (r.r1 / r.spacing) as i32;
            for j in -n..=n {
                for i in -n..=n {
                    if (i as f64).hypot(j as f64) * r.spacing <= r.r1 {
                        assert!(set.contains(&[i as i16, j as i16]), "{i}, {j} of the ring at {} ft", r.spacing);
                    }
                }
            }
            assert!(l.cells.len() < 90_000, "{} cells", l.cells.len());
        }
        // the rings hand over to one another with no gap between
        for w in RINGS.windows(2) {
            assert!(w[1].r0 < w[0].r1);
        }
        assert_eq!(RINGS[2].r1, REACH);
        assert!((NEAR_SIDE - 1) as f64 * NEAR_STEP * 0.5 >= REACH + STRIDE as f64 * NEAR_STEP * 0.5 - 6.0, "the map reaches as far as the last ring");
    }

    #[test]
    fn what_is_in_view_is_drawn_and_what_is_behind_is_not() {
        let origin = DVec3::new(6_369_000.0, 2_126_000.0, 0.0);
        let cam = Camera { target: DVec3::new(6_371_000.0, 2_129_000.0, 1400.0), azimuth: 0.7, elevation: 0.12, range: 60.0, aspect: 1.6, viewport_h: 900.0 };
        let v = cam.view(origin);
        let l = Lattice::new(RINGS[1]);
        let s = l.ring.spacing;
        let base = [(v.eye_rel.x as f64 / s).floor() as i64, (v.eye_rel.y as f64 / s).floor() as i64];
        let mut runs = Vec::new();
        l.in_view(&v, base, 7.0, [1395.0, 1405.0], &mut runs);
        let drawn: HashSet<u32> = runs.iter().flat_map(|r| r.clone()).collect();
        assert!(!drawn.is_empty() && drawn.len() * 2 < l.cells.len(), "{} of {}", drawn.len(), l.cells.len());
        for (k, c) in l.cells.iter().enumerate() {
            let p = Vec3::new(((base[0] + c[0] as i64) as f64 * s) as f32, ((base[1] + c[1] as i64) as f64 * s) as f32, 1400.0);
            let d = (p - v.eye_rel).length() as f64;
            if d > l.ring.r0 && d < l.ring.r1 && !v.culls_aabb(p, p) {
                assert!(drawn.contains(&(k as u32)), "a tuft {d:.0} ft off, in view, is not drawn");
            }
        }
    }

    #[test]
    fn the_ground_round_the_eye_follows_it_and_reads_only_what_is_new() {
        let asked = Cell::new(0usize);
        let h = |x: f64, y: f64| {
            asked.set(asked.get() + 1);
            (x < 700.0).then(|| ((x * 0.013).sin() * 40.0 + (y * 0.021).cos() * 25.0) as f32)
        };
        let mut a = NearGround::default();
        assert!(a.follow(100.0, 50.0, h));
        assert_eq!(asked.get(), NEAR_SIDE * NEAR_SIDE);
        assert!(!a.follow(103.0, 47.0, h), "the same map serves a few feet either way");
        asked.set(0);
        assert!(a.follow(160.0, 20.0, h));
        assert!(asked.get() < NEAR_SIDE * NEAR_SIDE / 5, "{} nodes asked", asked.get());
        let mut b = NearGround::default();
        b.follow(160.0, 20.0, h);
        assert_eq!(a.at(), b.at());
        assert_eq!(a.z, b.z, "moved to is the same as read afresh");
        // every node is the ground at its own place
        let o = a.at();
        for (i, j) in [(0usize, 0usize), (17, 200), (300, 336)] {
            let (x, y) = (o[0] + i as f64 * NEAR_STEP, o[1] + j as f64 * NEAR_STEP);
            assert_eq!(a.z[j * NEAR_SIDE + i], h(x, y).unwrap_or(NO_GROUND));
        }
        // finer ground come in under it is read; elsewhere is nothing to it
        a.changed([5000.0, 5000.0, 6000.0, 6000.0]);
        assert!(!a.follow(160.0, 20.0, h));
        a.changed([150.0, 0.0, 170.0, 30.0]);
        assert!(a.follow(160.0, 20.0, h));
        assert!(a.range().unwrap()[0] < a.range().unwrap()[1]);
    }

    #[test]
    fn the_shapes_are_whole() {
        for r in &RINGS {
            let (v, t) = tuft(r);
            assert_eq!(v.len(), r.blades * (r.joints * 2 + 1));
            assert_eq!(t.len(), r.blades * (r.joints * 2 - 1) * 3);
            assert!(t.iter().all(|i| (*i as usize) < v.len()));
        }
        let (v, t) = stone();
        assert_eq!((v.len(), t.len()), (12, 60));
        // closed, and every face looks outwards
        let mut edges = std::collections::HashMap::new();
        for f in t.chunks(3) {
            let p = |k: usize| Vec3::from(v[f[k] as usize]);
            assert!((p(1) - p(0)).cross(p(2) - p(0)).dot(p(0)) > 0.0, "a face turned in");
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|n| *n == 2));
    }
}
