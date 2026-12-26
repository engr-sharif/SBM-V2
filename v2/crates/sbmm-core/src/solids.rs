//! Things that stand on the ground and are not trees: buildings.
//!
//! A building is EA's footprint (its CAD), a height (the lidar's: the canopy
//! model inside the footprint, which the tree table carries), and the colour
//! the photograph has for its roof. What is NOT surveyed is the roof's shape,
//! and this says so by keeping it plain: a footprint of four corners is given a
//! low gable along its long side, any other a flat roof. The roof oversails its
//! walls by a common foot or so and the walls stand on a course of concrete:
//! that is what a building looks like, not what this one was measured to be.
//! There are no doors or windows: where they are is not known.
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
    /// What the face is made of (`PLAIN` … `RIBBED`): the view draws its courses.
    pub of: u8,
    /// How much of the sky is hidden from this corner, of 255: under an eave, at the foot of a wall.
    pub shade: u8,
}

/// What a face is made of.
pub const PLAIN: u8 = 0;
/// A wall of boards laid level.
pub const BOARDS: u8 = 1;
/// A roof of shingles, and one of ribbed metal: a house's, and a shed's or a great building's.
pub const SHINGLES: u8 = 2;
pub const RIBBED: u8 = 3;
/// A footprint larger than this has a ribbed roof, square feet.
pub const HALL_SQFT: f64 = 3000.0;
/// How far a roof reaches out past a wall under its slope and past a gable's end, feet; and a shed's.
pub const OVER_FT: [f64; 2] = [1.3, 1.0];
pub const SHED_OVER_FT: [f64; 2] = [0.6, 0.5];
/// How thick a roof is at its edge.
pub const ROOF_FT: f64 = 0.45;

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

/// A wall's colour: a light, neutral board, with a little of the roof's own colour in it. What a wall is painted is not known.
fn wall_of(roof: [u8; 3]) -> [u8; 3] {
    let board = [206.0, 202.0, 193.0];
    [0, 1, 2].map(|k| (board[k] * 0.86 + roof[k] as f32 * 0.14) as u8)
}
/// The edge of a roof, and the concrete a wall stands on.
const TRIM: [u8; 3] = [226, 223, 215];
const FOOTING: [u8; 3] = [148, 145, 138];

/// A ring moved out by `by` feet, each corner along its own bisector; `None` where it has a side too short for that.
fn outward(r: &[[f64; 2]], by: f64) -> Option<Vec<[f64; 2]>> {
    let n = r.len();
    // counter-clockwise: outside is to the right of every side
    let out = |k: usize| {
        let (a, b) = (r[k], r[(k + 1) % n]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        [(b[1] - a[1]) / l, (a[0] - b[0]) / l]
    };
    let moved: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let (u, v) = (out((k + n - 1) % n), out(k));
            let c = (1.0 + u[0] * v[0] + u[1] * v[1]).max(0.4);
            [r[k][0] + (u[0] + v[0]) / c * by, r[k][1] + (u[1] + v[1]) / c * by]
        })
        .collect();
    let kept = (0..n).all(|k| {
        let (a, b, p, q) = (r[k], r[(k + 1) % n], moved[k], moved[(k + 1) % n]);
        (b[0] - a[0]) * (q[0] - p[0]) + (b[1] - a[1]) * (q[1] - p[1]) > 0.0
    });
    kept.then_some(moved)
}

impl Solids {
    #[cfg(test)]
    fn face(&mut self, pts: &[[f64; 3]], rgb: [u8; 3]) {
        self.made(pts, rgb, PLAIN, &[0; 5]);
    }

    /// A flat face of something, counter-clockwise seen from outside, each corner with as much of the sky hidden from it
    /// as `shade` says.
    fn made(&mut self, pts: &[[f64; 3]], rgb: [u8; 3], of: u8, shade: &[u8]) {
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
        self.corners.extend(pts.iter().zip(shade).map(|(p, s)| Corner { p: *p, n, rgb, of, shade: *s }));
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
        let area = a2.abs() / 2.0;
        let shed = area < SHED_SQFT;
        let of = if shed || area > HALL_SQFT { RIBBED } else { SHINGLES };
        // the walls, from the ground up: concrete to a level a little over the highest ground, then boards, darker at
        // their foot and under the eave
        let step = ground[1] as f64 + if shed { 0.35 } else { 0.8 };
        for k in 0..n {
            let (a, b) = (r[k], r[(k + 1) % n]);
            let mut band = |lo: f64, hi: f64, rgb: [u8; 3], of: u8, s: [u8; 2]| self.made(&[[a[0], a[1], lo], [b[0], b[1], lo], [b[0], b[1], hi], [a[0], a[1], hi]], rgb, of, &[s[0], s[0], s[1], s[1]]);
            band(z0, step, FOOTING, PLAIN, [110, 40]);
            band(step, step + 1.6, wall, BOARDS, [46, 8]);
            band(step + 1.6, z1 - 1.2, wall, BOARDS, [8, 8]);
            band(z1 - 1.2, z1, wall, BOARDS, [8, 96]);
        }
        let under = roof.map(|c| (c as f32 * 0.72) as u8);
        if n == 4 {
            // a footprint of four corners: a gable along its long side, rising a fifth of the short one (7 ft at most)
            let side = |k: usize| (r[(k + 1) % 4][0] - r[k % 4][0]).hypot(r[(k + 1) % 4][1] - r[k % 4][1]);
            // the ends are the two shorter sides that face each other: 0 and 2, or 1 and 3
            let e = if side(0) + side(2) <= side(1) + side(3) { 0 } else { 1 };
            let short = (side(e) + side(e + 2)) / 2.0;
            let rise = (short / 5.0).min(7.0);
            let mid = |k: usize| [(r[k % 4][0] + r[(k + 1) % 4][0]) / 2.0, (r[k % 4][1] + r[(k + 1) % 4][1]) / 2.0, z1 + rise];
            let up = |k: usize| [r[k % 4][0], r[k % 4][1], z1];
            for k in [e, e + 2] {
                self.made(&[up(k), up(k + 1), mid(k)], wall, BOARDS, &[70, 70, 90]);
            }
            // the roof: a slab that lies on the walls and reaches past them, down its own slope and out over the ends
            let [oe, og] = if shed { SHED_OVER_FT } else { OVER_FT };
            let unit = |a: [f64; 3], b: [f64; 3]| {
                let (x, y) = (b[0] - a[0], b[1] - a[1]);
                let l = x.hypot(y).max(1e-9);
                [x / l, y / l]
            };
            let ridge = unit(mid(e), mid(e + 2));
            let drop = rise * oe / (short / 2.0);
            // the eave of the long side from corner `k` to the next: moved out from the wall, and on past both its ends
            let eave_of = |k: usize| -> [[f64; 3]; 2] {
                let (a, b) = (up(k), up(k + 1));
                let u = unit(a, b);
                let along = if u[0] * ridge[0] + u[1] * ridge[1] > 0.0 { 1.0 } else { -1.0 };
                let go = |p: [f64; 3], s: f64| [p[0] + u[1] * oe + ridge[0] * og * s, p[1] - u[0] * oe + ridge[1] * og * s, z1 - drop];
                [go(a, -along), go(b, along)]
            };
            let past = |p: [f64; 3], s: f64| [p[0] + ridge[0] * og * s, p[1] + ridge[1] * og * s, p[2]];
            let (ra, rb) = (past(mid(e), -1.0), past(mid(e + 2), 1.0));
            let top = |p: [f64; 3]| [p[0], p[1], p[2] + ROOF_FT];
            // (the side after the first end runs from it to the second; the one after that comes back)
            for (k, from, to) in [(e + 1, ra, rb), (e + 3, rb, ra)] {
                let [a, b] = eave_of(k);
                self.made(&[top(a), top(b), top(to), top(from)], roof, of, &[0; 4]);
                self.made(&[b, a, from, to], under, PLAIN, &[96; 4]);
                for (p, q) in [(a, b), (b, to), (from, a)] {
                    self.made(&[p, q, top(q), top(p)], TRIM, PLAIN, &[30, 30, 0, 0]);
                }
            }
        } else {
            // any other: a flat roof, a slab a little wider than the walls
            let edge = [if shed { 0.5 } else { 0.9 }, 0.4, 0.15].iter().find_map(|by| outward(&r, *by)).unwrap_or_else(|| r.clone());
            let z2 = z1 + ROOF_FT + 0.15;
            for k in 0..n {
                let (a, b) = (edge[k], edge[(k + 1) % n]);
                self.made(&[[a[0], a[1], z1], [b[0], b[1], z1], [b[0], b[1], z2], [a[0], a[1], z2]], TRIM, PLAIN, &[30, 30, 0, 0]);
            }
            self.lid(&edge, z2, roof, 0, true);
            self.lid(&edge, z1, under, 96, false);
        }
        Some(eave)
    }

    /// A level face over a whole ring at `z`, cut into triangles as a fill is: looking up, or down.
    fn lid(&mut self, r: &[[f64; 2]], z: f64, rgb: [u8; 3], shade: u8, up: bool) {
        let first = self.corners.len() as u32;
        let mut at = std::collections::HashMap::new();
        for t in crate::vector::triangulate(&[r]) {
            let mut ix = [0u32; 3];
            for (k, p) in t.iter().enumerate() {
                let next = first + at.len() as u32;
                ix[k] = *at.entry((p[0].to_bits(), p[1].to_bits())).or_insert_with(|| {
                    self.corners.push(Corner { p: [p[0], p[1], z], n: [0.0, 0.0, if up { 1.0 } else { -1.0 }], rgb, of: PLAIN, shade });
                    next
                });
            }
            // counter-clockwise seen from the side it looks to, whichever way the triangle came
            let c = cross(sub([t[1][0], t[1][1], 0.0], [t[0][0], t[0][1], 0.0]), sub([t[2][0], t[2][1], 0.0], [t[0][0], t[0][1], 0.0]));
            if (c[2] < 0.0) == up {
                ix.swap(1, 2);
            }
            self.tris.push(ix);
        }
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

    /// The foot of each wall: `[from x, y, to x, y, the foot, the highest ground its building stands on, the way it faces
    /// x, y]`, feet from `origin`. What stands on the ground keeps some of the sky off the ground beside it, and that is
    /// where from.
    pub fn feet(&self, origin: [f64; 2]) -> Vec<[f32; 8]> {
        let mut out = Vec::new();
        let mut first = 0;
        for t in &self.things {
            let tris = &self.tris[first..t.end as usize];
            first = t.end as usize;
            let at = |i: u32| self.corners[i as usize].p;
            let foot = tris.iter().flatten().map(|i| at(*i)[2]).fold(f64::MAX, f64::min);
            for tri in tris {
                let n = self.corners[tri[0] as usize].n;
                let low: Vec<[f64; 3]> = tri.iter().map(|i| at(*i)).filter(|p| p[2] - foot < 0.01).collect();
                if low.len() == 2 && n[2].abs() < 0.1 {
                    let to = |p: [f64; 3]| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32];
                    let (a, b) = (to(low[0]), to(low[1]));
                    out.push([a[0], a[1], b[0], b[1], foot as f32, t.ground_ft, n[0] as f32, n[1] as f32]);
                }
            }
        }
        out
    }

    /// `SBS1`, how many corners and triangles, the origin the places are
    /// counted from; then 20 bytes a corner (place as three floats from the
    /// origin, facing as three signed bytes and what it is of, colour as three
    /// bytes and its shade) and three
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
            out.push(c.of);
            out.extend_from_slice(&c.rgb);
            out.push(c.shade);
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
                Corner { p: [origin[0] + f(at) as f64, origin[1] + f(at + 4) as f64, f(at + 8) as f64], n: [b[at + 12] as i8 as f32 / 127.0, b[at + 13] as i8 as f32 / 127.0, b[at + 14] as i8 as f32 / 127.0], rgb: [b[at + 16], b[at + 17], b[at + 18]], of: b[at + 15], shade: b[at + 19] }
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

    /// Every triangle turns the way its corners say it looks.
    fn faces_look_out(s: &Solids) -> bool {
        s.tris.iter().all(|t| {
            let [a, b, c] = t.map(|i| s.corners[i as usize]);
            let n = cross(sub(b.p, a.p), sub(c.p, a.p));
            [a, b, c].iter().all(|q| (0..3).map(|k| n[k] * q.n[k] as f64).sum::<f64>() > 0.0)
        })
    }

    #[test]
    fn a_building_stands_on_its_footprint_and_every_face_looks_out() {
        // a house 40 by 24 on ground between 100 and 101: a gable along its 40-ft side
        let mut s = Solids::default();
        let house = [[0.0, 0.0], [40.0, 0.0], [40.0, 24.0], [0.0, 24.0], [0.0, 0.0]];
        assert_eq!(s.building(&house, [100.0, 101.0], 14.9, [200, 60, 40]), Some(14.9));
        assert!(faces_look_out(&s));
        let top = s.corners.iter().map(|c| c.p[2]).fold(f64::MIN, f64::max);
        let low = s.corners.iter().map(|c| c.p[2]).fold(f64::MAX, f64::min);
        let z1 = (101.0f32 + 14.9) as f64;
        assert!((top - (z1 + 24.0 / 5.0 + ROOF_FT)).abs() < 1e-6 && (low - 98.5).abs() < 1e-6, "{low} {top}");
        // open underneath and under its roof: with a floor and a lid on its gables it holds its walls and the prism they
        // make; and the roof is a slab of its own, closed all round
        let walls = 40.0 * 24.0 * (z1 - 98.5);
        let prism = 40.0 * 24.0 * 4.8 / 2.0;
        let slab = 42.0 * (24.0 + 2.6) * ROOF_FT;
        let close = |s: &mut Solids| {
            let (a, b) = ([0.0, 12.0, z1 + 4.8], [40.0, 12.0, z1 + 4.8]);
            s.face(&[[0.0, 24.0, 98.5], [40.0, 24.0, 98.5], [40.0, 0.0, 98.5], [0.0, 0.0, 98.5]], [0; 3]);
            s.face(&[[0.0, 0.0, z1], [40.0, 0.0, z1], b, a], [0; 3]);
            s.face(&[[40.0, 24.0, z1], [0.0, 24.0, z1], a, b], [0; 3]);
        };
        let mut closed = s.clone();
        close(&mut closed);
        assert!((volume(&closed) - (walls + prism + slab)).abs() < 0.01, "{} against {}", volume(&closed), walls + prism + slab);
        // the ridge runs along the long side, a foot past each end of it; the eaves are 1.3 ft out from the walls
        let ridge: Vec<[f64; 3]> = s.corners.iter().filter(|c| (c.p[2] - top).abs() < 1e-6).map(|c| c.p).collect();
        assert!(!ridge.is_empty() && ridge.iter().all(|p| (p[1] - 12.0).abs() < 1e-9 && ((p[0] + 1.0).abs() < 1e-9 || (p[0] - 41.0).abs() < 1e-9)));
        let eaves: Vec<f64> = s.corners.iter().filter(|c| c.of == SHINGLES && c.p[2] < top - 1.0).map(|c| c.p[1]).collect();
        assert!(eaves.len() == 4 && eaves.iter().all(|y| (y + 1.3).abs() < 1e-9 || (y - 25.3).abs() < 1e-9), "{eaves:?}");
        // the concrete stops at one level all round, a little over the highest ground
        assert!(s.corners.iter().filter(|c| c.rgb == FOOTING).all(|c| (c.p[2] - 98.5).abs() < 1e-6 || (c.p[2] - 101.8).abs() < 1e-6));
        // the same footprint the other way round, or begun at another corner, is the same building
        for back in [house.iter().rev().copied().collect::<Vec<_>>(), vec![house[1], house[2], house[3], house[0]]] {
            let mut b = Solids::default();
            b.building(&back, [100.0, 101.0], 14.9, [200, 60, 40]);
            assert!(faces_look_out(&b));
            close(&mut b);
            assert!((volume(&b) - volume(&closed)).abs() < 1e-6);
        }

        // an L of six corners: a flat roof; a tree overhanging it does not make it 51 ft tall
        let mut l = Solids::default();
        let ell = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 30.0], [0.0, 30.0]];
        assert_eq!(l.building(&ell, [50.0, 50.0], 51.3, [90, 90, 90]), Some(22.0));
        assert!(faces_look_out(&l));
        // its roof is the L nine tenths of a foot wider all round: its area, its girth of 120 ft by that, and its corners
        let area = 30.0 * 10.0 + 10.0 * 20.0 + 120.0 * 0.9 + (5.0 - 1.0) * 0.81;
        let up: f64 = l.tris.iter().filter(|t| l.corners[t[0] as usize].n[2] > 0.9).map(|t| { let [a, b, c] = t.map(|i| l.corners[i as usize].p); ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0 }).sum();
        assert!((up - area).abs() < 1e-6, "roof {up} against {area}");
        assert!(l.corners.iter().filter(|c| c.n[2] > 0.9).all(|c| (c.p[2] - 72.6).abs() < 1e-6));
        // a shed is held to a shed's height; a sliver is not a building
        let mut shed = Solids::default();
        assert_eq!(shed.building(&[[0.0, 0.0], [10.0, 0.0], [10.0, 12.0], [0.0, 12.0]], [0.0, 0.0], 30.0, [0; 3]), Some(10.0));
        assert!(shed.corners.iter().any(|c| c.of == RIBBED) && !shed.corners.iter().any(|c| c.of == SHINGLES));
        assert_eq!(Solids::default().building(&[[0.0, 0.0], [10.0, 0.0], [10.0, 0.01]], [0.0, 0.0], 9.0, [0; 3]), None);
    }

    #[test]
    fn every_wall_has_a_foot_that_faces_out() {
        let mut s = Solids::default();
        for (x, w) in [(0.0, 40.0), (100.0, 12.0)] {
            let ring = [[x, 0.0], [x + w, 0.0], [x + w, 24.0], [x, 24.0]];
            s.building(&ring, [100.0, 101.0], 14.0, [90, 90, 90]).unwrap();
            s.thing("Building", 14.0, 14.0, (w * 24.0) as f32, 101.0, [x + w / 2.0, 12.0]);
        }
        let f = s.feet([-10.0, 0.0]);
        assert_eq!(f.len(), 8);
        for q in &f {
            // its foot is under the lowest ground, and a step along the way it faces is a step away from its building's middle
            assert!((q[4] - (100.0 - UNDER_FT)).abs() < 1e-4 && q[5] == 101.0);
            let mid = [(q[0] + q[2]) / 2.0, (q[1] + q[3]) / 2.0];
            let c = if mid[0] < 80.0 { [30.0, 12.0] } else { [116.0, 12.0] };
            assert!((mid[0] - c[0]) * q[6] + (mid[1] - c[1]) * q[7] > 5.0, "{q:?}");
        }
        let round: f32 = f[..4].iter().map(|q| (q[2] - q[0]).hypot(q[3] - q[1])).sum();
        assert!((round - 128.0).abs() < 1e-3);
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
        // straight down on the first one's ridge (a fifth of 24 ft above a 12-ft eave, and the roof's own thickness)
        let down = s.pick([20.0, 12.0, 500.0], [0.0, 0.0, -1.0], 1.0, 1e4).unwrap();
        assert_eq!(down.0, 0);
        assert!((down.1 - (500.0 - 117.25)).abs() < 1e-6, "{}", down.1);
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
            assert!((0..3).all(|k| (a.p[k] - c.p[k]).abs() < 2e-3 && (a.n[k] - c.n[k]).abs() < 0.01) && a.rgb == c.rgb && a.of == c.of && a.shade == c.shade, "{a:?} {c:?}");
        }
        assert!(Solids::from_bytes(&b[..b.len() - 1]).is_err() && Solids::from_bytes(b"nope").is_err());
        let mut bad = b.clone();
        let n = bad.len();
        bad[n - 4..].copy_from_slice(&9999u32.to_le_bytes());
        assert!(Solids::from_bytes(&bad).is_err());
    }
}
