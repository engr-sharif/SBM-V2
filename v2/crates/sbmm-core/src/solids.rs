//! Things that stand on the ground and are not trees: buildings.
//!
//! A building is EA's footprint (its CAD), a height (the lidar's: the canopy
//! model inside the footprint, which the tree table carries), and the colour
//! the photograph has for its roof. What is NOT surveyed is the roof's shape,
//! and this says so by keeping it plain: a footprint of four corners is given a
//! low gable along its long side, any other a flat roof.
//!
//! The mesh is made when the pack is built and travels ready to draw: a list of
//! corners (place, facing, colour) and triangles. It is small — a hundred
//! buildings are a few thousand corners.

use crate::pack::PackError;

const MAGIC: &[u8; 4] = b"SBS1";
const CORNER: usize = 20;

/// The least and the most a building's eave stands above its ground, feet:
/// the canopy model reads a TREE where one overhangs a roof, and nothing at
/// all for a roof it missed.
pub const EAVE_FT: [f32; 2] = [7.5, 22.0];
/// The same for a footprint smaller than [`SHED_SQFT`]: a shed.
pub const SHED_EAVE_FT: [f32; 2] = [6.5, 10.0];
pub const SHED_SQFT: f64 = 250.0;
/// A wall goes this far under the lowest ground at its corners, so none shows a gap on a slope.
pub const UNDER_FT: f32 = 1.5;

/// One corner of a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// World feet; `p[2]` is an elevation.
    pub p: [f64; 3],
    /// The way the face it belongs to looks.
    pub n: [f32; 3],
    /// sRGB.
    pub rgb: [u8; 3],
}

/// One thing of a mesh — a building — and which of the triangles are its.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// Its triangles end before this one (and begin where the thing before it ends).
    pub end: u32,
    /// What it is called (`"Building"`, `"Shed"`).
    pub label: String,
    /// What the lidar read above the ground inside its footprint, feet — as it
    /// was read: a tree over a roof reads as the tree.
    pub height_ft: f32,
    /// The eave as it is drawn, above the highest ground at its corners.
    pub eave_ft: f32,
    /// Its footprint, square feet, and the highest ground at its corners.
    pub area_ft2: f32,
    pub ground_ft: f32,
    /// The middle of its footprint, world feet.
    pub at: [f64; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solids {
    pub corners: Vec<Corner>,
    pub tris: Vec<[u32; 3]>,
    /// What the triangles are, in their order; empty for a mesh that does not say.
    pub things: Vec<Thing>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn area2(r: &[[f64; 2]]) -> f64 {
    (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum()
}

/// A wall's colour from its roof's: what a roof's own material looks like in
/// its own shade is not known, so a wall is a paler, greyer version of it.
fn wall_of(roof: [u8; 3]) -> [u8; 3] {
    roof.map(|c| (c as f32 * 0.55 + 205.0 * 0.45) as u8)
}

impl Solids {
    /// A flat face of three or more corners, counter-clockwise seen from outside.
    fn face(&mut self, pts: &[[f64; 3]], rgb: [u8; 3]) {
        if pts.len() < 3 {
            return;
        }
        // the face's own direction, from its whole outline (Newell): a corner that is nearly straight cannot spoil it
        let mut n = [0f64; 3];
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l < 1e-9 {
            return;
        }
        let n = [(n[0] / l) as f32, (n[1] / l) as f32, (n[2] / l) as f32];
        let first = self.corners.len() as u32;
        self.corners.extend(pts.iter().map(|p| Corner { p: *p, n, rgb }));
        for k in 1..pts.len() as u32 - 1 {
            self.tris.push([first, first + k, first + k + 1]);
        }
    }

    /// Stand a building up: `ring` its footprint (closed or not, either way
    /// round), `ground` the lowest and the highest ground at its corners,
    /// `height` what the lidar read above the ground inside it, `roof` the
    /// photograph's colour there. Answers the eave's height above the highest
    /// ground, as it was drawn — `None` for a footprint that is not one.
    pub fn building(&mut self, ring: &[[f64; 2]], ground: [f32; 2], height: f32, roof: [u8; 3]) -> Option<f32> {
        let mut r: Vec<[f64; 2]> = ring.to_vec();
        if r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        // corners that repeat the one before them are not corners
        r.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05);
        if r.len() < 3 {
            return None;
        }
        let a2 = area2(&r);
        if a2.abs() < 2.0 {
            return None;
        }
        if a2 < 0.0 {
            r.reverse();
        }
        let range = if a2.abs() / 2.0 < SHED_SQFT { SHED_EAVE_FT } else { EAVE_FT };
        let eave = height.clamp(range[0], range[1]);
        let (z0, z1) = ((ground[0] - UNDER_FT) as f64, (ground[1] + eave) as f64);
        let wall = wall_of(roof);
        let n = r.len();
        // a footprint of four corners: a gable along its long side, rising a fifth of the short one (7 ft at most)
        let gable = (n == 4).then(|| {
            let side = |k: usize| (r[(k + 1) % 4][0] - r[k][0]).hypot(r[(k + 1) % 4][1] - r[k][1]);
            // the ends are the two shorter sides that face each other: 0 and 2, or 1 and 3
            let e = if side(0) + side(2) <= side(1) + side(3) { 0 } else { 1 };
            let short = (side(e) + side(e + 2)) / 2.0;
            (e, (short / 5.0).min(7.0))
        });
        match gable {
            Some((e, rise)) => {
                let mid = |k: usize| [(r[k][0] + r[(k + 1) % 4][0]) / 2.0, (r[k][1] + r[(k + 1) % 4][1]) / 2.0, z1 + rise];
                let (ra, rb) = (mid(e), mid(e + 2));
                let up = |k: usize| [r[k % 4][0], r[k % 4][1], z1];
                let down = |k: usize| [r[k % 4][0], r[k % 4][1], z0];
                // the two ends, each a wall with its gable; the two long walls; the two slopes of the roof
                self.face(&[down(e), down(e + 1), up(e + 1), ra, up(e)], wall);
                self.face(&[down(e + 2), down(e + 3), up(e + 3), rb, up(e + 2)], wall);
                self.face(&[down(e + 1), down(e + 2), up(e + 2), up(e + 1)], wall);
                self.face(&[down(e + 3), down(e), up(e), up(e + 3)], wall);
                self.face(&[up(e + 1), up(e + 2), rb, ra], roof);
                self.face(&[up(e + 3), up(e), ra, rb], roof);
            }
            None => {
                for k in 0..n {
                    let (a, b) = (r[k], r[(k + 1) % n]);
                    self.face(&[[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]], wall);
                }
                // the roof: flat, cut into triangles as a fill is
                let first = self.corners.len() as u32;
                let mut at = std::collections::HashMap::new();
                for t in crate::vector::triangulate(&[&r[..]]) {
                    let mut ix = [0u32; 3];
                    for (k, p) in t.iter().enumerate() {
                        let next = first + at.len() as u32;
                        ix[k] = *at.entry((p[0].to_bits(), p[1].to_bits())).or_insert_with(|| {
                            self.corners.push(Corner { p: [p[0], p[1], z1], n: [0.0, 0.0, 1.0], rgb: roof });
                            next
                        });
                    }
                    // counter-clockwise seen from above, whichever way the triangle came
                    let c = cross(sub([t[1][0], t[1][1], 0.0], [t[0][0], t[0][1], 0.0]), sub([t[2][0], t[2][1], 0.0], [t[0][0], t[0][1], 0.0]));
                    if c[2] < 0.0 {
                        ix.swap(1, 2);
                    }
                    self.tris.push(ix);
                }
            }
        }
        Some(eave)
    }

    /// Every triangle since the thing before is this thing.
    pub fn thing(&mut self, label: &str, height_ft: f32, eave_ft: f32, area_ft2: f32, ground_ft: f32, at: [f64; 2]) {
        self.things.push(Thing { end: self.tris.len() as u32, label: label.into(), height_ft, eave_ft, area_ft2, ground_ft, at });
    }

    /// The footprint's area, square feet (either way round, closed or not).
    pub fn footprint_ft2(ring: &[[f64; 2]]) -> f64 {
        area2(ring).abs() / 2.0
    }

    /// The thing a ray meets first within `far` feet of its start: its place
    /// in `things`, and how far along the ray. `d` is a unit direction;
    /// heights are stretched by `z_scale`, as the ground's are. A mesh that
    /// does not say what its triangles are has nothing to point at.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64)> {
        if self.things.is_empty() {
            return None;
        }
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let mut best: Option<(usize, f64)> = None;
        for (k, t) in self.tris.iter().enumerate() {
            let [a, b, c] = t.map(|i| { let p = self.corners[i as usize].p; [p[0], p[1], p[2] * z_scale] });
            // Moller-Trumbore, both faces: a wall is met from either side
            let (e1, e2) = (sub(b, a), sub(c, a));
            let h = cross(d, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = sub(o, a);
            let u = dot(s, h) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = dot(d, q) / det;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let at = dot(e2, q) / det;
            if at >= 0.0 && at <= far && best.is_none_or(|b| at < b.1) {
                best = Some((k, at));
            }
        }
        let (k, at) = best?;
        let thing = self.things.partition_point(|t| t.end as usize <= k);
        (thing < self.things.len()).then_some((thing, at))
    }

    /// `SBS1`, how many corners and triangles, the origin the places are
    /// counted from; then 20 bytes a corner (place as three floats from the
    /// origin, facing as three signed bytes, colour as three bytes) and three
    /// indices a triangle. A mesh that says what its triangles are goes on:
    /// how many things, then each — where its triangles end, its height, eave,
    /// footprint and ground as floats, its middle from the origin, its label.
    pub fn to_bytes(&self, origin: [f64; 2]) -> Vec<u8> {
        let mut out = Vec::with_capacity(28 + self.corners.len() * CORNER + self.tris.len() * 12);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.corners.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.tris.len() as u32).to_le_bytes());
        out.extend_from_slice(&origin[0].to_le_bytes());
        out.extend_from_slice(&origin[1].to_le_bytes());
        for c in &self.corners {
            for v in [(c.p[0] - origin[0]) as f32, (c.p[1] - origin[1]) as f32, c.p[2] as f32] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend(c.n.iter().map(|v| (v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8));
            out.push(0);
            out.extend_from_slice(&c.rgb);
            out.push(0);
        }
        for t in &self.tris {
            for i in t {
                out.extend_from_slice(&i.to_le_bytes());
            }
        }
        if !self.things.is_empty() {
            out.extend_from_slice(&(self.things.len() as u32).to_le_bytes());
            for t in &self.things {
                out.extend_from_slice(&t.end.to_le_bytes());
                for v in [t.height_ft, t.eave_ft, t.area_ft2, t.ground_ft, (t.at[0] - origin[0]) as f32, (t.at[1] - origin[1]) as f32] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                let label = &t.label.as_bytes()[..t.label.len().min(255)];
                out.push(label.len() as u8);
                out.extend_from_slice(label);
            }
        }
        out
    }

    /// Where the corners and the triangles are in a mesh's bytes: `(corners, triangles)`.
    pub fn spans(b: &[u8]) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        let u = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
        let (nc, nt) = (u(4)?, u(8)?);
        let base = 28 + nc.checked_mul(CORNER)?;
        let end = base.checked_add(nt.checked_mul(12)?)?;
        (end <= b.len()).then_some((28..base, base..end))
    }

    pub fn from_bytes(b: &[u8]) -> Result<Solids, PackError> {
        if b.len() < 28 {
            return Err(PackError::Truncated);
        }
        if &b[..4] != MAGIC {
            return Err(PackError::BadMagic);
        }
        let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let (nc, nt) = (u(4), u(8));
        let origin = [f64::from_le_bytes(b[12..20].try_into().unwrap()), f64::from_le_bytes(b[20..28].try_into().unwrap())];
        let body = nc.checked_mul(CORNER).and_then(|c| nt.checked_mul(12).and_then(|t| c.checked_add(t)?.checked_add(28))).ok_or(PackError::Corrupt("a mesh's counts are not counts"))?;
        if b.len() < body || (b.len() > body && b.len() < body + 4) {
            return Err(PackError::Corrupt("a mesh's length is not its counts"));
        }
        let f = |at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let corners: Vec<Corner> = (0..nc)
            .map(|k| {
                let at = 28 + k * CORNER;
                Corner { p: [origin[0] + f(at) as f64, origin[1] + f(at + 4) as f64, f(at + 8) as f64], n: [b[at + 12] as i8 as f32 / 127.0, b[at + 13] as i8 as f32 / 127.0, b[at + 14] as i8 as f32 / 127.0], rgb: [b[at + 16], b[at + 17], b[at + 18]] }
            })
            .collect();
        let base = 28 + nc * CORNER;
        let tris: Vec<[u32; 3]> = (0..nt).map(|k| [u(base + k * 12) as u32, u(base + k * 12 + 4) as u32, u(base + k * 12 + 8) as u32]).collect();
        if tris.iter().flatten().any(|&i| i as usize >= nc) {
            return Err(PackError::Corrupt("a mesh's triangle names a corner there is not"));
        }
        // what the triangles are, where the mesh says
        let mut things = Vec::new();
        if b.len() > body {
            let bad = PackError::Corrupt("a mesh's things are not what it counts");
            let n = u(body);
            let mut at = body + 4;
            for _ in 0..n {
                if b.len() < at + 29 {
                    return Err(bad);
                }
                let len = b[at + 28] as usize;
                let label = std::str::from_utf8(b.get(at + 29..at + 29 + len).ok_or(PackError::Corrupt("a mesh's things are not what it counts"))?).map_err(|_| PackError::Corrupt("a mesh's label is not text"))?;
                things.push(Thing { end: u(at) as u32, label: label.into(), height_ft: f(at + 4), eave_ft: f(at + 8), area_ft2: f(at + 12), ground_ft: f(at + 16), at: [origin[0] + f(at + 20) as f64, origin[1] + f(at + 24) as f64] });
                at += 29 + len;
            }
            let ordered = things.windows(2).all(|w| w[0].end <= w[1].end) && things.last().is_none_or(|t| t.end as usize <= nt);
            if at != b.len() || !ordered {
                return Err(bad);
            }
        }
        Ok(Solids { corners, tris, things })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The volume a closed mesh holds (the sum of its triangles' signed tetrahedra): positive when every face looks out.
    fn volume(s: &Solids) -> f64 {
        s.tris.iter().map(|t| { let [a, b, c] = t.map(|i| s.corners[i as usize].p); (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0 }).sum()
    }

    #[test]
    fn a_building_stands_on_its_footprint_and_every_face_looks_out() {
        // a house 40 by 24 on ground between 100 and 101: a gable along its 40-ft side
        let mut s = Solids::default();
        let house = [[0.0, 0.0], [40.0, 0.0], [40.0, 24.0], [0.0, 24.0], [0.0, 0.0]];
        assert_eq!(s.building(&house, [100.0, 101.0], 14.9, [200, 60, 40]), Some(14.9));
        let top = s.corners.iter().map(|c| c.p[2]).fold(f64::MIN, f64::max);
        let low = s.corners.iter().map(|c| c.p[2]).fold(f64::MAX, f64::min);
        assert!((top - (101.0 + 14.9 + 24.0 / 5.0) as f64).abs() < 1e-4 && (low - 98.5).abs() < 1e-6, "{low} {top}");
        // open underneath: with its floor it would hold walls + the roof's prism
        let walls = 40.0 * 24.0 * (115.9 - 98.5);
        let roof = 40.0 * 24.0 * 4.8 / 2.0;
        let mut closed = s.clone();
        closed.face(&[[0.0, 24.0, 98.5], [40.0, 24.0, 98.5], [40.0, 0.0, 98.5], [0.0, 0.0, 98.5]], [0; 3]);
        assert!((volume(&closed) - (walls + roof)).abs() < 1e-3 * (walls + roof), "{} against {}", volume(&closed), walls + roof);
        // the ridge runs along the long side: both its ends are at the middle of the short sides
        let ridge: Vec<[f64; 3]> = s.corners.iter().filter(|c| (c.p[2] - top).abs() < 1e-6).map(|c| c.p).collect();
        assert!(ridge.iter().all(|p| (p[1] - 12.0).abs() < 1e-9 && (p[0] == 0.0 || p[0] == 40.0)));
        // the same footprint the other way round is the same building
        let mut back = Solids::default();
        let rev: Vec<[f64; 2]> = house.iter().rev().copied().collect();
        back.building(&rev, [100.0, 101.0], 14.9, [200, 60, 40]);
        back.face(&[[0.0, 24.0, 98.5], [40.0, 24.0, 98.5], [40.0, 0.0, 98.5], [0.0, 0.0, 98.5]], [0; 3]);
        assert!((volume(&back) - volume(&closed)).abs() < 1e-6);

        // an L of six corners: a flat roof; a tree overhanging it does not make it 51 ft tall
        let mut l = Solids::default();
        let ell = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 30.0], [0.0, 30.0]];
        assert_eq!(l.building(&ell, [50.0, 50.0], 51.3, [90, 90, 90]), Some(22.0));
        let area = 30.0 * 10.0 + 10.0 * 20.0;
        let mut closed = l.clone();
        closed.face(&[[0.0, 30.0, 48.5], [10.0, 30.0, 48.5], [10.0, 10.0, 48.5], [30.0, 10.0, 48.5], [30.0, 0.0, 48.5], [0.0, 0.0, 48.5]], [0; 3]);
        // (the floor is not convex: its fan is not its area, so the walls and roof are checked by their own faces)
        let up: f64 = l.tris.iter().filter(|t| l.corners[t[0] as usize].n[2] > 0.9).map(|t| { let [a, b, c] = t.map(|i| l.corners[i as usize].p); ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0 }).sum();
        assert!((up - area).abs() < 1e-6, "roof {up} against {area}");
        assert!(l.corners.iter().filter(|c| c.n[2] > 0.9).all(|c| (c.p[2] - 72.0).abs() < 1e-6));
        // a shed is held to a shed's height; a sliver is not a building
        assert_eq!(Solids::default().building(&[[0.0, 0.0], [10.0, 0.0], [10.0, 12.0], [0.0, 12.0]], [0.0, 0.0], 30.0, [0; 3]), Some(10.0));
        assert_eq!(Solids::default().building(&[[0.0, 0.0], [10.0, 0.0], [10.0, 0.01]], [0.0, 0.0], 9.0, [0; 3]), None);
    }

    #[test]
    fn a_ray_meets_the_building_in_front_and_says_which() {
        let mut s = Solids::default();
        let house = |x: f64| [[x, 0.0], [x + 40.0, 0.0], [x + 40.0, 24.0], [x, 24.0]];
        s.building(&house(0.0), [100.0, 100.0], 12.0, [200, 60, 40]);
        s.thing("Building", 12.0, 12.0, 960.0, 100.0, [20.0, 12.0]);
        s.building(&house(100.0), [100.0, 100.0], 9.0, [90, 90, 90]);
        s.thing("Shed", 30.0, 9.0, 960.0, 100.0, [120.0, 12.0]);
        // along the row at wall height, from the west: the first house's west wall, 50 ft off
        let west = s.pick([-50.0, 12.0, 105.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(west.0, 0);
        assert!((west.1 - 50.0).abs() < 1e-9);
        // from between them looking east: the second; and its label is its own
        let east = s.pick([60.0, 12.0, 105.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!((east.0, s.things[east.0].label.as_str()), (1, "Shed"));
        assert!((east.1 - 40.0).abs() < 1e-9);
        // straight down on the first one's ridge (a fifth of 24 ft above a 12-ft eave)
        let down = s.pick([20.0, 12.0, 500.0], [0.0, 0.0, -1.0], 1.0, 1e4).unwrap();
        assert_eq!(down.0, 0);
        assert!((down.1 - (500.0 - 116.8)).abs() < 1e-6, "{}", down.1);
        // over the roofs, beside the row, or nearer than the wall: nothing
        assert_eq!(s.pick([-50.0, 12.0, 130.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        assert_eq!(s.pick([-50.0, 40.0, 105.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        assert_eq!(s.pick([-50.0, 12.0, 105.0], [1.0, 0.0, 0.0], 1.0, 49.0), None);
        // heights stretch with the ground's
        assert_eq!(s.pick([-50.0, 12.0, 210.0], [1.0, 0.0, 0.0], 2.0, 1e4).map(|h| h.0), Some(0));
        // a mesh that does not say what its triangles are has nothing to point at
        let mute = Solids { things: Vec::new(), ..s.clone() };
        assert_eq!(mute.pick([-50.0, 12.0, 105.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        // and what it says travels: the things, after the triangles; a mesh without them reads as it always did
        let o = [-1000.0, -1000.0];
        let b = s.to_bytes(o);
        let back = Solids::from_bytes(&b).unwrap();
        assert_eq!(back.things, s.things);
        let (corners, tris) = Solids::spans(&b).unwrap();
        assert_eq!((corners.len(), tris.len()), (s.corners.len() * 20, s.tris.len() * 12));
        assert_eq!(Solids::from_bytes(&mute.to_bytes(o)).unwrap().things.len(), 0);
        assert!(Solids::from_bytes(&b[..b.len() - 2]).is_err());
        assert_eq!(Solids::footprint_ft2(&house(0.0)), 960.0);
    }

    #[test]
    fn a_mesh_round_trips() {
        let mut s = Solids::default();
        let o = [6_368_100.0, 2_122_800.0];
        s.building(&[[o[0] + 100.0, o[1] + 50.0], [o[0] + 140.0, o[1] + 50.0], [o[0] + 140.0, o[1] + 74.0], [o[0] + 100.0, o[1] + 74.0]], [1400.0, 1401.5], 12.0, [216, 214, 204]);
        let b = s.to_bytes(o);
        let back = Solids::from_bytes(&b).unwrap();
        assert_eq!((back.corners.len(), back.tris.clone()), (s.corners.len(), s.tris.clone()));
        for (a, c) in s.corners.iter().zip(&back.corners) {
            assert!((0..3).all(|k| (a.p[k] - c.p[k]).abs() < 2e-3 && (a.n[k] - c.n[k]).abs() < 0.01) && a.rgb == c.rgb, "{a:?} {c:?}");
        }
        assert!(Solids::from_bytes(&b[..b.len() - 1]).is_err() && Solids::from_bytes(b"nope").is_err());
        let mut bad = b.clone();
        let n = bad.len();
        bad[n - 4..].copy_from_slice(&9999u32.to_le_bytes());
        assert!(Solids::from_bytes(&bad).is_err());
    }
}
