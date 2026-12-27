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

impl Pair {
    pub fn whole(&self) -> bool {
        let n = self.nx * self.ny;
        n > 0 && self.cell > 0.0 && self.ground.len() == n && self.z.iter().all(|z| z.len() == n) && self.fade.iter().all(|f| f.len() == n)
    }
    /// The elevation at a node on the date.
    pub fn node(&self, k: usize) -> f32 {
        self.z[0][k] + (self.z[1][k] - self.z[0][k]) * self.mix
    }
    /// The water at a place on the date, read between the four nodes round it; none where it is not drawn.
    pub fn at(&self, x: f64, y: f64) -> Option<At> {
        if !self.whole() {
            return None;
        }
        let (u, v) = ((x - self.x0) / self.cell, (y - self.y0) / self.cell);
        if !(u >= 0.0 && v >= 0.0 && u < (self.nx - 1) as f64 && v < (self.ny - 1) as f64) {
            return None;
        }
        let (i, j) = (u as usize, v as usize);
        let (fu, fv) = (u - i as f64, v - j as f64);
        let k = [j * self.nx + i, j * self.nx + i + 1, (j + 1) * self.nx + i, (j + 1) * self.nx + i + 1];
        let w = [(1.0 - fu) * (1.0 - fv), fu * (1.0 - fv), (1.0 - fu) * fv, fu * fv];
        let read = |f: &dyn Fn(usize) -> f32| k.iter().zip(w).map(|(k, w)| f(*k) as f64 * w).sum::<f64>();
        let fade = read(&|k| self.fade[0][k] + (self.fade[1][k] - self.fade[0][k]) * self.mix);
        if fade < 0.1 {
            return None;
        }
        let h = |k: usize| self.node(k) as f64;
        let gx = ((h(k[1]) - h(k[0])) * (1.0 - fv) + (h(k[3]) - h(k[2])) * fv) / self.cell;
        let gy = ((h(k[2]) - h(k[0])) * (1.0 - fu) + (h(k[3]) - h(k[1])) * fu) / self.cell;
        Some(At { z: read(&|k| self.node(k)), fall: gx.hypot(gy), towards: (-gx).atan2(-gy).to_degrees().rem_euclid(360.0) })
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
        // the two shares travel in one number and come apart again
        p.fade = [vec![0.5; nx * ny], vec![0.2; nx * ny]];
        let t = p.texels()[7];
        assert!(((t[2].fract() * 2.0) - 0.5).abs() < 1e-4 && (t[2].floor() / 255.0 - 0.2).abs() < 1e-6);
    }
}
