//! Monitoring wells as they stand in the ground, with the water that is in
//! them; and the water table they are read as one surface by.
//!
//! A well is a pipe: blank casing from the cap that stands over the ground
//! down to its screen, the screen (which is what lets the water in, and is
//! drawn with its slots), and the short sump under it. The water in it on a
//! date fills it from its foot to the level that was read, and the level is
//! marked where it stands with the draughtsman's sign for one: a triangle on
//! its point. So a dry well, a well whose water is above its screen, and one
//! whose water is only in the sump are told apart by looking.
//!
//! The water table ([`Pair`]) is two surfaces on one lattice — the rounds
//! either side of the date looked at — and how far the date is between them.

use crate::columns::{self, Band, Columns, Hole};
use serde::Deserialize;

/// A well, as the page hands it over.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Well {
    /// Its place in the wells' layer.
    #[serde(rename = "f")]
    pub feature: u32,
    #[serde(rename = "n")]
    pub name: String,
    pub x: f64,
    pub y: f64,
    /// The ground, and the top of the casing where that was surveyed: elevations, feet.
    pub ground: f64,
    #[serde(default)]
    pub toc: Option<f64>,
    /// The screen, and the foot of the well, feet below ground; none where not recorded.
    #[serde(default)]
    pub top: Option<f64>,
    #[serde(default)]
    pub bot: Option<f64>,
    #[serde(default)]
    pub depth: Option<f64>,
}

/// What a stretch of a well is, as the shader takes it.
pub const CASING: f32 = 0.0;
pub const SCREEN: f32 = 1.0;
/// The mark of the water's level.
pub const MARK: f32 = 2.0;
/// The cap.
pub const CAP: f32 = 3.0;

/// The colours (sRGB): a pipe with nothing in it, its screen, water in either, the mark.
pub const DRY: [u8; 3] = [0xC6, 0xCF, 0xD6];
pub const DRY_SCREEN: [u8; 3] = [0xE9, 0xE3, 0xCB];
pub const WET: [u8; 3] = [0x3A, 0x9B, 0xE0];
pub const WET_SCREEN: [u8; 3] = [0x2C, 0xC6, 0xF2];
pub const LEVEL: [u8; 3] = [0xF2, 0xFB, 0xFF];
pub const LID: [u8; 3] = [0xF0, 0xB9, 0x3A];

/// How wide a screen is drawn, of a casing: it is the part that matters.
const WIDE: f32 = 1.35;
/// How far a casing with no surveyed top stands over the ground, feet.
const STICKUP: f64 = 2.5;

impl Well {
    /// The top of the pipe, an elevation.
    pub fn head(&self) -> f64 {
        self.toc.filter(|t| *t > self.ground).unwrap_or(self.ground + STICKUP)
    }
    /// The foot of the pipe, an elevation: its depth, or its screen's foot; none where neither is recorded.
    pub fn foot(&self) -> Option<f64> {
        let d = self.depth.unwrap_or(0.0).max(self.bot.unwrap_or(0.0));
        (d > 0.0).then_some(self.ground - d)
    }
    /// What the well is at an elevation, in words.
    pub fn word(&self, z: f64, level: Option<f64>) -> String {
        let on = |a: Option<f64>, b: Option<f64>| matches!((a, b), (Some(a), Some(b)) if self.ground - z >= a && self.ground - z <= b);
        let part = if z > self.ground { "casing over the ground" } else if on(self.top, self.bot) { "screen" } else if self.bot.is_some_and(|b| self.ground - z > b) { "sump" } else { "casing" };
        match level {
            Some(l) if z <= l => format!("{part} · water"),
            Some(_) => format!("{part} · above the water"),
            None => part.into(),
        }
    }
}

/// The prisms of the wells `shown` lets through (`columns::Inst`; the third number of a prism's shape is what it is):
/// each well's pipe from its cap down, in water where the water is; then the marks, over all of them. `level` is the
/// elevation of the water in each, none where it is not known.
pub fn instances(wells: &[Well], level: &[Option<f64>], origin: [f64; 2], shown: impl Fn(usize) -> bool) -> Vec<columns::Inst> {
    let mut out = Vec::new();
    let mut marks = Vec::new();
    for (i, w) in wells.iter().enumerate().filter(|(i, _)| shown(*i)) {
        let Some(foot) = w.foot() else { continue };
        let (head, z) = (w.head(), level.get(i).copied().flatten());
        let at = |z: f64, len: f64| [(w.x - origin[0]) as f32, (w.y - origin[1]) as f32, z as f32, len as f32];
        // the stretches: where what the pipe is changes, and where the water stands in it
        let (st, sb) = (w.top.map(|t| w.ground - t), w.bot.map(|b| w.ground - b));
        let mut cuts = vec![head, foot];
        cuts.extend([st, sb, z].into_iter().flatten().filter(|c| *c < head && *c > foot));
        cuts.sort_by(|a, b| b.total_cmp(a));
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        for c in cuts.windows(2) {
            let mid = (c[0] + c[1]) * 0.5;
            let screen = matches!((st, sb), (Some(t), Some(b)) if mid < t && mid > b);
            let wet = z.is_some_and(|l| mid < l);
            let rgb = match (screen, wet) { (true, true) => WET_SCREEN, (true, false) => DRY_SCREEN, (false, true) => WET, (false, false) => DRY };
            out.push((at(c[0], c[0] - c[1]), [if screen { WIDE } else { 1.0 }, 0.0, if screen { SCREEN } else { CASING }], [rgb[0], rgb[1], rgb[2], 255]));
        }
        out.push((at(head, 0.0), [1.3, 0.35, CAP], [LID[0], LID[1], LID[2], 255]));
        if let Some(l) = z.filter(|l| *l > foot && *l < head) {
            marks.push((at(l, 0.0), [1.9, 0.0, MARK], [LEVEL[0], LEVEL[1], LEVEL[2], 255]));
        }
    }
    out.extend(marks);
    out
}

/// The wells as holes a ray is pointed at (`columns::pick`): from the cap to the foot.
pub fn holes(wells: &[Well]) -> Columns {
    let holes = wells
        .iter()
        .filter_map(|w| {
            let depth = w.head() - w.foot()?;
            Some(Hole { layer: 0, feature: w.feature, name: w.name.clone(), x: w.x, y: w.y, z: w.head(), depth, bands: vec![Band(0.0, depth, columns::NOT_LOGGED)], contact: None, water: None })
        })
        .collect();
    Columns { layers: vec![String::new()], holes }
}

/// Two rounds' surfaces on one lattice, and the date between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    /// The water's elevation and how strongly it is drawn, 0 to 1: the round before the date and the one after.
    pub z: [Vec<f32>; 2],
    pub fade: [Vec<f32>; 2],
    /// The ground at each node; NaN where there is none.
    pub ground: Vec<f32>,
    /// How far the date is from the first towards the second, 0 to 1.
    pub mix: f32,
}

/// The water at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub z: f64,
    /// Feet of fall a foot, and the compass way the water falls, degrees.
    pub fall: f64,
    pub towards: f64,
}

/// A place on a contour where it could be named: the water's elevation there, the way the line runs, what it is the
/// line of, and how steep that is across it, feet a foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub along: [f64; 2],
    pub level: f64,
    pub fall: f64,
}

/// How far apart the contours are at so many feet to a pixel, and which of them are drawn heavy: of the water's
/// elevation, or of its depth, whose lines have the ground's own shape in them and are closer together.
pub fn interval(depth: bool, ft_px: f64) -> (f64, f64) {
    let of = |t: [(f64, f64, f64); 4], far: (f64, f64)| t.iter().find(|s| ft_px < s.0).map_or(far, |s| (s.1, s.2));
    if depth {
        of([(0.35, 2.0, 10.0), (0.8, 5.0, 20.0), (6.0, 10.0, 50.0), (f64::MAX, 20.0, 100.0)], (20.0, 100.0))
    } else {
        of([(0.4, 0.5, 5.0), (1.2, 1.0, 5.0), (3.0, 2.0, 10.0), (8.0, 5.0, 10.0)], (10.0, 50.0))
    }
}

impl Pair {
    pub fn whole(&self) -> bool {
        let n = self.nx * self.ny;
        n > 0 && self.cell > 0.0 && self.ground.len() == n && self.z.iter().all(|z| z.len() == n) && self.fade.iter().all(|f| f.len() == n)
    }
    /// The elevation at a node on the date.
    pub fn node(&self, k: usize) -> f32 {
        self.z[0][k] + (self.z[1][k] - self.z[0][k]) * self.mix
    }
    /// How strongly the date is drawn at a node.
    fn ink(&self, k: usize) -> f32 {
        self.fade[0][k] + (self.fade[1][k] - self.fade[0][k]) * self.mix
    }
    /// The cell a place is in, and how far across it; none off the lattice.
    fn cell_of(&self, x: f64, y: f64) -> Option<(usize, usize, f64, f64)> {
        let (u, v) = ((x - self.x0) / self.cell, (y - self.y0) / self.cell);
        (self.whole() && u >= 0.0 && v >= 0.0 && u < (self.nx - 1) as f64 && v < (self.ny - 1) as f64).then(|| (u as usize, v as usize, u.fract(), v.fract()))
    }
    /// A quantity of the nodes at a place, and how it rises to the east and to the north, a foot: smooth from cell to
    /// cell and exactly a node's own at the node (Catmull and Rom's cubic, as the shader draws the lines by,
    /// `watertable.wgsl` `fine`).
    fn smooth(&self, f: &dyn Fn(usize) -> f64, x: f64, y: f64) -> Option<(f64, [f64; 2])> {
        let (i, j, u, v) = self.cell_of(x, y)?;
        let w = |t: f64| [((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t];
        let d = |t: f64| [(-1.5 * t + 2.0) * t - 0.5, (4.5 * t - 5.0) * t, (-4.5 * t + 4.0) * t + 0.5, (1.5 * t - 1.0) * t];
        let (wu, wv, du, dv) = (w(u), w(v), d(u), d(v));
        let mut o = (0.0, [0.0; 2]);
        for b in 0..4 {
            let row = (j + b).saturating_sub(1).min(self.ny - 1) * self.nx;
            for a in 0..4 {
                let z = f(row + (i + a).saturating_sub(1).min(self.nx - 1));
                o.0 += z * wu[a] * wv[b];
                o.1[0] += z * du[a] * wv[b];
                o.1[1] += z * wu[a] * dv[b];
            }
        }
        (o.0.is_finite()).then_some((o.0, [o.1[0] / self.cell, o.1[1] / self.cell]))
    }
    /// The water at a place on the date; none where it is not drawn.
    pub fn at(&self, x: f64, y: f64) -> Option<At> {
        let (i, j, u, v) = self.cell_of(x, y)?;
        let k = j * self.nx + i;
        let shown: f64 = [(k, (1.0 - u) * (1.0 - v)), (k + 1, u * (1.0 - v)), (k + self.nx, (1.0 - u) * v), (k + self.nx + 1, u * v)].iter().map(|(k, w)| self.ink(*k) as f64 * w).sum();
        if shown < 0.1 {
            return None;
        }
        let (z, g) = self.smooth(&|k| self.node(k) as f64, x, y)?;
        Some(At { z, fall: g[0].hypot(g[1]), towards: (-g[0]).atan2(-g[1]).to_degrees().rem_euclid(360.0) })
    }
    /// Places on the contours where one could be named, every `iv` feet of the water's elevation or — `depth` — of the
    /// ground over it: on the line as it is drawn, `apart` feet or more between two of one line.
    pub fn marks(&self, depth: bool, iv: f64, apart: f64) -> Vec<Mark> {
        let mut out: Vec<Mark> = Vec::new();
        if !self.whole() || !(iv > 0.0 && apart > 0.0) {
            return out;
        }
        let f = |k: usize| if depth { (self.ground[k] - self.node(k)) as f64 } else { self.node(k) as f64 };
        // where each line has been marked, by the squares of a net as wide as marks are kept apart
        let mut near: std::collections::HashMap<(i64, i64, i64), Vec<[f64; 2]>> = Default::default();
        for j in 0..self.ny - 1 {
            for i in 0..self.nx - 1 {
                let k = [j * self.nx + i, j * self.nx + i + 1, (j + 1) * self.nx + i + 1, (j + 1) * self.nx + i];
                if k.iter().any(|k| self.ink(*k) < 0.35) {
                    continue;
                }
                let h = k.map(&f);
                let (lo, hi) = h.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
                // (no ground there, or so steep that its lines run together)
                if !(hi - lo).is_finite() || (hi - lo) / iv > 40.0 {
                    continue;
                }
                let corner = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                let mut n = (lo / iv).ceil() as i64;
                while n as f64 * iv <= hi {
                    let level = n as f64 * iv;
                    n += 1;
                    let cut: Vec<[f64; 2]> = (0..4)
                        .filter_map(|e| {
                            let (a, b) = (h[e], h[(e + 1) % 4]);
                            ((a < level) != (b < level)).then(|| { let t = (level - a) / (b - a); std::array::from_fn(|q| corner[e][q] + (corner[(e + 1) % 4][q] - corner[e][q]) * t) })
                        })
                        .collect();
                    if cut.len() != 2 || (depth && level <= 0.0) {
                        continue;
                    }
                    let mid = |q: usize| (cut[0][q] + cut[1][q]) * 0.5;
                    let mut p = [self.x0 + (i as f64 + mid(0)) * self.cell, self.y0 + (j as f64 + mid(1)) * self.cell];
                    // from the straight line across the cell onto the line that is drawn
                    let mut g = [0.0; 2];
                    let mut off = f64::MAX;
                    for _ in 0..4 {
                        let Some((v, s)) = self.smooth(&f, p[0], p[1]) else { break };
                        g = s;
                        off = v - level;
                        let steep = s[0] * s[0] + s[1] * s[1];
                        if off.abs() < 1e-3 || steep < 1e-12 {
                            break;
                        }
                        p = [p[0] - s[0] * off / steep, p[1] - s[1] * off / steep];
                    }
                    let fall = g[0].hypot(g[1]);
                    if off.abs() > 0.02 * iv.max(1.0) || fall < 1e-6 {
                        continue;
                    }
                    let net = |p: [f64; 2]| ((p[0] / apart).floor() as i64, (p[1] / apart).floor() as i64);
                    let (a, b) = net(p);
                    let taken = (-1..=1).any(|di| (-1..=1).any(|dj| near.get(&(n, a + di, b + dj)).is_some_and(|v| v.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < apart))));
                    if taken {
                        continue;
                    }
                    let Some((z, _)) = self.smooth(&|k| self.node(k) as f64, p[0], p[1]) else { continue };
                    near.entry((n, a, b)).or_default().push(p);
                    out.push(Mark { x: p[0], y: p[1], z, along: [-g[1] / fall, g[0] / fall], level, fall });
                }
            }
        }
        out
    }
    /// The nodes as the shader reads them, four numbers each: the two elevations, how strongly the date is drawn
    /// there, and the ground (far below the water where there is none).
    pub fn texels(&self) -> Vec<[f32; 4]> {
        (0..self.nx * self.ny).map(|k| [self.z[0][k], self.z[1][k], self.fade[0][k] * 0.5 + self.fade[1][k].floor_to(), if self.ground[k].is_nan() { -1.0e6 } else { self.ground[k] }]).collect()
    }
}

/// Two shares of one in one number: the second to the 255th in its whole part, the first in halves under it.
trait Packed {
    fn floor_to(self) -> f32;
}
impl Packed for f32 {
    fn floor_to(self) -> f32 {
        (self.clamp(0.0, 1.0) * 255.0).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn well() -> Well {
        Well { feature: 3, name: "MW-1".into(), x: 100.0, y: 50.0, ground: 1340.0, toc: Some(1342.0), top: Some(20.0), bot: Some(30.0), depth: Some(32.0) }
    }

    #[test]
    fn a_well_is_its_pipe_from_the_cap_to_the_foot_in_water_where_the_water_is() {
        let w = [well()];
        let span = |v: &[columns::Inst]| -> Vec<(f32, f32, f32, [u8; 3])> { v.iter().map(|i| (i.0[2], i.0[2] - i.0[3], i.1[2], [i.2[0], i.2[1], i.2[2]])).collect() };
        // the water a few feet over the screen
        let v = instances(&w, &[Some(1324.0)], [0.0, 0.0], |_| true);
        assert_eq!(
            span(&v),
            vec![(1342.0, 1324.0, CASING, DRY), (1324.0, 1320.0, CASING, WET), (1320.0, 1310.0, SCREEN, WET_SCREEN), (1310.0, 1308.0, CASING, WET), (1342.0, 1342.0, CAP, LID), (1324.0, 1324.0, MARK, LEVEL)]
        );
        // down in the screen; and not known at all: the pipe is there, and nothing in it
        let v = instances(&w, &[Some(1315.0)], [0.0, 0.0], |_| true);
        assert_eq!(span(&v)[..3], [(1342.0, 1320.0, CASING, DRY), (1320.0, 1315.0, SCREEN, DRY_SCREEN), (1315.0, 1310.0, SCREEN, WET_SCREEN)]);
        let v = instances(&w, &[None], [0.0, 0.0], |_| true);
        assert_eq!(v.len(), 4);
        assert!(v.iter().all(|i| i.1[2] != MARK));
        assert!(instances(&w, &[None], [0.0, 0.0], |_| false).is_empty());
        // a well with no depth and no screen is not drawn as one of no depth
        assert!(instances(&[Well { top: None, bot: None, depth: None, ..well() }], &[Some(1.0)], [0.0; 2], |_| true).is_empty());
        assert_eq!((w[0].word(1341.0, None).as_str(), w[0].word(1315.0, Some(1316.0)).as_str(), w[0].word(1330.0, Some(1316.0)).as_str(), w[0].word(1309.0, None).as_str()), ("casing over the ground", "screen · water", "casing · above the water", "sump"));
    }

    #[test]
    fn a_ray_at_a_well_finds_it_by_its_depth_below_the_cap() {
        let c = holes(&[well(), Well { top: None, bot: None, depth: None, ..well() }]);
        assert_eq!(c.holes.len(), 1);
        c.check().unwrap();
        let hit = columns::pick(&c, |_, _| true, [100.0, -200.0, 1330.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], 1.0, 0.001, 8.0, f64::INFINITY).unwrap();
        assert!((hit.depth - 12.0).abs() < 1e-9 && c.holes[hit.hole].feature == 3);
    }

    #[test]
    fn the_table_is_read_between_its_nodes_and_between_its_rounds() {
        // a plane that falls a foot in a hundred towards the east, and one two feet higher
        let (nx, ny) = (6, 5);
        let z = |up: f32| (0..nx * ny).map(|k| up - (k % nx) as f32 * 0.2).collect::<Vec<f32>>();
        let mut p = Pair { x0: 1000.0, y0: 2000.0, cell: 20.0, nx, ny, z: [z(1330.0), z(1332.0)], fade: [vec![1.0; nx * ny], vec![1.0; nx * ny]], ground: vec![1350.0; nx * ny], mix: 0.0 };
        assert!(p.whole());
        let a = p.at(1030.0, 2030.0).unwrap();
        assert!((a.z - 1329.7).abs() < 1e-3 && (a.fall - 0.01).abs() < 1e-5 && (a.towards - 90.0).abs() < 0.1, "{a:?}");
        p.mix = 0.25;
        assert!((p.at(1030.0, 2030.0).unwrap().z - 1330.2).abs() < 1e-3);
        assert!(p.at(990.0, 2030.0).is_none() && p.at(1101.0, 2030.0).is_none());
        p.fade = [vec![0.0; nx * ny], vec![0.0; nx * ny]];
        assert!(p.at(1030.0, 2030.0).is_none());
        // a place on each of its lines, on the line, running along it, and none nearer another of its own than was asked
        p.fade = [vec![1.0; nx * ny], vec![1.0; nx * ny]];
        p.mix = 0.0;
        let m = p.marks(false, 0.25, 30.0);
        assert!(!m.is_empty() && m.iter().all(|m| (p.at(m.x, m.y).unwrap().z - m.level).abs() < 2e-3 && m.along[0].abs() < 1e-3 && (m.fall - 0.01).abs() < 6e-3), "{m:?}");
        assert!(m.iter().enumerate().all(|(i, a)| m[..i].iter().all(|b| a.level != b.level || (a.x - b.x).hypot(a.y - b.y) >= 30.0)));
        let d = p.marks(true, 0.25, 30.0);
        assert!(!d.is_empty() && d.iter().all(|m| (1350.0 - p.at(m.x, m.y).unwrap().z - m.level).abs() < 2e-3));
        // it is a node's own at a node, and smooth across from one cell to the next
        let hill: Vec<f32> = (0..nx * ny).map(|k| 1330.0 + ((k * 7919) % 13) as f32 * 0.3).collect();
        let q = Pair { z: [hill.clone(), hill.clone()], ..p.clone() };
        assert!((q.at(1040.0, 2040.0).unwrap().z - hill[2 * nx + 2] as f64).abs() < 1e-9);
        let (a, b) = (q.at(1039.999, 2030.0).unwrap(), q.at(1040.001, 2030.0).unwrap());
        assert!((a.z - b.z).abs() < 1e-3 && (a.fall - b.fall).abs() < 1e-3 && (a.towards - b.towards).abs() < 0.5);
        // the closer it is looked at, the closer they are, and a heavy one is one of them
        for depth in [false, true] {
            let v: Vec<(f64, f64)> = [0.1, 0.5, 1.0, 2.5, 5.0, 20.0].iter().map(|f| interval(depth, *f)).collect();
            assert!(v.windows(2).all(|w| w[0].0 <= w[1].0) && v.iter().all(|(a, b)| b > a && (b / a).fract() == 0.0), "{v:?}");
        }
        // the two shares travel in one number and come apart again
        p.fade = [vec![0.5; nx * ny], vec![0.2; nx * ny]];
        let t = p.texels()[7];
        assert!(((t[2].fract() * 2.0) - 0.5).abs() < 1e-4 && (t[2].floor() / 255.0 - 0.2).abs() < 1e-6);
    }
}
