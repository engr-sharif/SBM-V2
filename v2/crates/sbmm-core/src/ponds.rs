//! Still water: which body of it a place is in or beside, how high it stands,
//! and the same water raised.
//!
//! The ground says where water ends (`terrain.wgsl`: a pixel under the level
//! of the body it is in is wet), so all the shader is told of a body is its
//! level and, on an 8-ft lattice over the survey, the places it may reach.
//! Raising water is then another level, over a map that reaches as far as the
//! water will: nothing is meshed, and a level between two rows of a stage
//! table is as good as one of them.

use crate::pack::Pool;

/// How many bodies of water the shader has room for.
pub const BODIES: usize = 16;
/// The lattice, feet.
pub const CELL: f64 = 8.0;
/// How far from its mapped outline a body of water may still be found (the outline is not the lidar's shore).
const NEAR: f64 = 20.0;

/// The numbers a shader takes for the water, relative to the view's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told {
    pub levels: [f32; BODIES],
    /// The place furthest from its shore in each: where its own colour is read.
    pub mids: [f32; BODIES * 2],
    /// xy = the map's first node; z = 1 / its cell (0 = no water anywhere).
    pub map: [f32; 4],
}

/// Water raised: a body the site has (by its outline or by a place in it), or one it has not, to a level, as far as `rings` goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Raised {
    pub at: [f64; 2],
    pub level: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
}

/// The site's still water and the map of where each body of it may be: its number from 1, 0 for none.
pub struct Still {
    pools: Vec<Pool>,
    corner: [f64; 2],
    origin: [f64; 2],
    pub w: usize,
    pub h: usize,
    /// As the survey found it, and as it stands now.
    first: Vec<u8>,
    pub of: Vec<u8>,
    mids: Vec<[f64; 2]>,
    raised: Vec<Raised>,
    /// What the map was last painted for: a level alone changes nothing in it.
    painted: Vec<(usize, Vec<Vec<[f64; 2]>>)>,
}

/// Is a point inside, by the even–odd rule over every ring (a ring inside a ring is an island)?
pub fn inside(rings: &[Vec<[f64; 2]>], x: f64, y: f64) -> bool {
    let mut c = false;
    for r in rings {
        let mut j = r.len().wrapping_sub(1);
        for i in 0..r.len() {
            let (a, b) = (r[i], r[j]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
            j = i;
        }
    }
    c
}

/// Feet from a point to the nearest of the rings' edges.
pub fn to_edge(rings: &[Vec<[f64; 2]>], x: f64, y: f64) -> f64 {
    let mut near = f64::MAX;
    for r in rings {
        for s in 0..r.len() {
            let (a, c) = (r[s], r[(s + 1) % r.len()]);
            let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
            let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            near = near.min((x - a[0] - t * dx).hypot(y - a[1] - t * dy));
        }
    }
    near
}

impl Still {
    pub fn new(pools: &[Pool], extent: Option<[f64; 4]>, origin: [f64; 2]) -> Still {
        let e = extent.unwrap_or([0.0; 4]);
        let (w, h) = if extent.is_some() { (((e[2] - e[0]) / CELL).ceil() as usize + 1, ((e[3] - e[1]) / CELL).ceil() as usize + 1) } else { (1, 1) };
        let mut s = Still { pools: pools.iter().take(BODIES).cloned().collect(), corner: [e[0], e[1]], origin, w, h, first: vec![0; w * h], of: Vec::new(), mids: Vec::new(), raised: Vec::new(), painted: Vec::new() };
        let mut map = std::mem::take(&mut s.first);
        for k in 0..s.pools.len() {
            let ring = [s.pools[k].ring.clone()];
            let mid = s.paint(&mut map, k as u8 + 1, &ring, NEAR);
            s.mids.push(mid);
        }
        s.of = map.clone();
        s.first = map;
        s
    }

    /// Number the nodes inside `rings` or within `near` feet of them; answers the node inside that is furthest from an edge.
    /// A node another body of water has is left to it, unless this one's outline holds it.
    fn paint(&self, map: &mut [u8], n: u8, rings: &[Vec<[f64; 2]>], near: f64) -> [f64; 2] {
        let b = rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[0]), b[3].max(c[1])]);
        if !(b[0] <= b[2]) {
            return [0.0; 2];
        }
        let at = |v: f64, lo: f64, top: usize| (((v - lo) / CELL).floor().max(0.0) as usize).min(top - 1);
        let mut mid = ([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], -1.0);
        for j in at(b[1] - near - 4.0, self.corner[1], self.h)..=at(b[3] + near + 4.0, self.corner[1], self.h) {
            let y = self.corner[1] + j as f64 * CELL;
            for i in at(b[0] - near - 4.0, self.corner[0], self.w)..=at(b[2] + near + 4.0, self.corner[0], self.w) {
                let x = self.corner[0] + i as f64 * CELL;
                let (within, edge) = (inside(rings, x, y), to_edge(rings, x, y));
                if within && edge > mid.1 {
                    mid = ([x, y], edge);
                }
                let c = &mut map[j * self.w + i];
                if within || (edge < near && *c == 0) {
                    *c = n;
                }
            }
        }
        mid.0
    }

    /// The body of water a place is in (or beside), as its number less one.
    fn body(&self, p: [f64; 2]) -> Option<usize> {
        self.pools.iter().position(|q| inside(std::slice::from_ref(&q.ring), p[0], p[1])).or_else(|| self.pools.iter().position(|q| to_edge(std::slice::from_ref(&q.ring), p[0], p[1]) < NEAR))
    }

    /// Stand the water at other levels (none: as the survey found it). Answers whether the map itself changed, which
    /// is then to be handed over again; a level changing over the same reach changes only what is `told`.
    pub fn raise(&mut self, to: Vec<Raised>) -> bool {
        self.raised = to.into_iter().filter(|r| r.level.is_finite() && r.at.iter().chain(r.rings.iter().flatten().flatten()).all(|v| v.is_finite())).collect();
        let mut spare = self.pools.len();
        let mut want: Vec<(usize, Vec<Vec<[f64; 2]>>)> = Vec::new();
        for r in &self.raised {
            let k = self.body(r.at).unwrap_or_else(|| { spare += 1; spare - 1 });
            if k < BODIES {
                want.push((k, r.rings.clone()));
            }
        }
        if want == self.painted {
            return false;
        }
        let mut map = self.first.clone();
        self.mids.truncate(self.pools.len());
        for (k, rings) in &want {
            // (its reach is the lidar's own, cell by cell, so only the lattice's own coarseness is added to it)
            let mid = self.paint(&mut map, *k as u8 + 1, rings, CELL * 1.5);
            if *k >= self.pools.len() {
                self.mids.push(mid);
            }
        }
        self.of = map;
        self.painted = want;
        true
    }

    /// Each body the survey found, and the middle of it.
    pub fn bodies(&self) -> impl Iterator<Item = (&Pool, [f64; 2])> {
        self.pools.iter().zip(self.mids.iter().copied())
    }

    /// What the shader is told now.
    pub fn told(&self) -> Told {
        let mut t = Told { levels: [-1.0e6; BODIES], mids: [0.0; BODIES * 2], map: [0.0; 4] };
        for (k, p) in self.pools.iter().enumerate() {
            t.levels[k] = p.level as f32;
        }
        for (r, (k, _)) in self.raised.iter().zip(&self.painted) {
            t.levels[*k] = r.level as f32;
        }
        for (k, m) in self.mids.iter().enumerate().take(BODIES) {
            t.mids[k * 2] = (m[0] - self.origin[0]) as f32;
            t.mids[k * 2 + 1] = (m[1] - self.origin[1]) as f32;
        }
        if !self.pools.is_empty() || !self.painted.is_empty() {
            t.map = [(self.corner[0] - self.origin[0]) as f32, (self.corner[1] - self.origin[1]) as f32, (1.0 / CELL) as f32, 0.0];
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }
    fn site() -> Still {
        Still::new(&[Pool { name: "A".into(), level: 10.0, ring: square(100.0, 100.0, 80.0) }, Pool { name: "B".into(), level: 20.0, ring: square(400.0, 100.0, 80.0) }], Some([0.0, 0.0, 800.0, 400.0]), [0.0, 0.0])
    }
    fn at(s: &Still, x: f64, y: f64) -> u8 {
        s.of[(y / CELL).round() as usize * s.w + (x / CELL).round() as usize]
    }

    #[test]
    fn each_place_knows_its_water() {
        let s = site();
        assert_eq!([at(&s, 140.0, 140.0), at(&s, 440.0, 140.0), at(&s, 300.0, 140.0), at(&s, 88.0, 140.0)], [1, 2, 0, 1]);
        let t = s.told();
        assert_eq!(t.levels[..2], [10.0, 20.0]);
        assert!((t.mids[0] - 140.0).abs() <= 8.0 && (t.mids[3] - 140.0).abs() <= 8.0, "its colour is read in the middle of it");
    }

    #[test]
    fn a_level_alone_leaves_the_map() {
        let mut s = site();
        let up = |level: f64| vec![Raised { at: [140.0, 140.0], level, rings: vec![square(60.0, 60.0, 160.0)] }];
        assert!(s.raise(up(12.0)));
        assert_eq!(at(&s, 208.0, 208.0), 1, "the map reaches as far as the water will");
        assert!(!s.raise(up(12.7)), "another level over the same reach");
        assert_eq!(s.told().levels[..2], [12.7, 20.0]);
        assert!(s.raise(vec![]));
        assert_eq!((at(&s, 208.0, 208.0), s.told().levels[0]), (0, 10.0), "and it is as the survey found it");
    }

    #[test]
    fn water_the_site_has_not() {
        let mut s = site();
        s.raise(vec![Raised { at: [650.0, 200.0], level: 5.0, rings: vec![square(600.0, 160.0, 96.0), square(632.0, 192.0, 32.0)] }]);
        assert_eq!((at(&s, 616.0, 176.0), s.told().levels[2]), (3, 5.0));
        // the rest of them have no water to say
        assert!(s.told().levels[3] < -1.0e5);
        // no map at all until there is water
        let mut dry = Still::new(&[], Some([0.0, 0.0, 80.0, 80.0]), [0.0, 0.0]);
        assert_eq!(dry.told().map[2], 0.0);
        dry.raise(vec![Raised { at: [40.0, 40.0], level: 1.0, rings: vec![square(16.0, 16.0, 48.0)] }]);
        assert!(dry.told().map[2] > 0.0 && at(&dry, 40.0, 40.0) == 1);
    }
}
