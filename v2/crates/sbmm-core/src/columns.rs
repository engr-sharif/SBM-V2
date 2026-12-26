//! Holes in the ground, standing in it: a column down each boring, test pit
//! and well, coloured by what was found down it.
//!
//! The pack carries them as one small chunk (`c/columns`, JSON): for every
//! hole of a layer whose features have a depth, where it is, the ground it
//! was put down from (read by the builder from the survey's own grids, so the
//! view stands a column in the ground without asking the ground for
//! anything), how deep it went, and its BANDS — each a stretch of the hole
//! and what that stretch is:
//!
//! * a hole with a log: mine waste from the ground to the native contact the
//!   logger wrote down, native soil from there to the top of bedrock, bedrock
//!   from there to the bottom of the hole. These are the LOGGED CONTACTS and
//!   nothing else — the rule a fence's section draws its class bands by — so
//!   a column and a section say the same of a hole;
//! * a hole with laboratory results by depth and no log (the 2025 test pits):
//!   mercury against the two screening levels, the worst of the samples that
//!   cover a depth, and "not sampled" where none does;
//! * any other hole: one band, "not logged", to its depth.
//!
//! A column is drawn as a twelve-sided prism a band (made here: `prism`), one
//! instance each (`instances`), with a wider collar at the native contact and
//! at the water level. It is never thinner on the ground than `MIN_FT` across
//! and never thinner on the screen than `MIN_PX`; the same two numbers say
//! how near a pointer must come to be on it (`pick`).

use serde::{Deserialize, Serialize};

/// What a band is. The first four are a log's; the next three mercury against
/// its two levels.
pub const WASTE: u8 = 0;
pub const NATIVE: u8 = 1;
pub const BEDROCK: u8 = 2;
pub const NOT_LOGGED: u8 = 3;
pub const OVER_ROD: u8 = 4;
pub const OVER_PMB: u8 = 5;
pub const BELOW: u8 = 6;
pub const NOT_SAMPLED: u8 = 7;

/// Each class: its key, what a card calls it, and its colour (sRGB). The
/// first three and the grey are the boring logs' own palette (the page's
/// `borelog.ts`), which a test of the pack holds this table to; the three
/// levels are the current app's for a test pit's stick.
pub const CLASSES: [(&str, &str, [u8; 3]); 8] = [
    ("waste", "mine waste", [0xE0, 0x73, 0x3F]),
    ("native", "native soil", [0x7F, 0xC7, 0x7A]),
    ("bedrock", "bedrock", [0x9B, 0x8B, 0xD6]),
    ("unlogged", "not logged", [0x6C, 0x7F, 0x8A]),
    ("rod", "mercury over the ROD level", [0xE5, 0x58, 0x4C]),
    ("pmb", "mercury over the PMB level", [0xE6, 0xA9, 0x3F]),
    ("below", "mercury under both levels", [0x6D, 0xBB, 0x7A]),
    ("unsampled", "not sampled", [0x6C, 0x7F, 0x8A]),
];
/// The collar at the native contact, and at the water level.
pub const CONTACT: [u8; 3] = [0xFF, 0xD3, 0x4D];
pub const WATER: [u8; 3] = [0x55, 0xC1, 0xFF];

/// A column is never thinner than this across, feet: what a hole is drawn as
/// from beside it (the current app's width for it; a real one is a few inches).
pub const MIN_FT: f64 = 2.4;
/// Nor thinner than this on the screen, CSS pixels: a hole seen from across the site.
pub const MIN_PX: f64 = 3.0;
/// How many sides the prism has: enough that, turned, its width changes by a thirtieth.
pub const SIDES: usize = 12;
/// How much wider than its column a collar is, at the contact and at the water.
const COLLAR: [f32; 2] = [2.3, 1.9];
/// Half a collar's height, feet, close by (from far the shader keeps it thick enough to be seen).
const COLLAR_FT: f32 = 0.2;
/// A stretch of a hole thinner than this is not a band.
const THIN_FT: f64 = 0.01;

/// A stretch of a hole: from `0` to `1` feet below the ground, of class `2`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band(pub f64, pub f64, pub u8);

/// One hole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hole {
    /// Which of the chunk's layers it is a feature of, and which feature.
    #[serde(rename = "l")]
    pub layer: u32,
    #[serde(rename = "f")]
    pub feature: u32,
    #[serde(rename = "n")]
    pub name: String,
    /// Where it is, world feet.
    pub x: f64,
    pub y: f64,
    /// The ground it was put down from, feet: the survey's, as the view draws it.
    pub z: f64,
    /// How deep it went, feet.
    #[serde(rename = "d")]
    pub depth: f64,
    /// What it went through, from the ground down, end to end.
    #[serde(rename = "b")]
    pub bands: Vec<Band>,
    /// The native contact as logged, feet below the ground, where there is a log.
    #[serde(rename = "c", default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<f64>,
    /// The water level, feet below the ground, where water was met.
    #[serde(rename = "w", default, skip_serializing_if = "Option::is_none")]
    pub water: Option<f64>,
}

/// The chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Columns {
    /// The catalog ids of the layers the holes are features of.
    pub layers: Vec<String>,
    pub holes: Vec<Hole>,
}

impl Columns {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("columns serialise")
    }

    pub fn from_json(s: &str) -> Result<Columns, String> {
        let c: Columns = serde_json::from_str(s).map_err(|e| format!("columns: {e}"))?;
        c.check()?;
        Ok(c)
    }

    /// A hole is of a layer the chunk names, has a depth, and its bands run
    /// from the ground to that depth with no gap, each of a class there is.
    pub fn check(&self) -> Result<(), String> {
        for h in &self.holes {
            let ok = (h.layer as usize) < self.layers.len() && h.depth > 0.0 && h.x.is_finite() && h.y.is_finite() && h.z.is_finite() && !h.bands.is_empty();
            let mut at = 0.0;
            let mut whole = ok;
            for b in &h.bands {
                whole &= (b.0 - at).abs() < 1e-6 && b.1 > b.0 && (b.2 as usize) < CLASSES.len();
                at = b.1;
            }
            if !whole || (at - h.depth).abs() > 1e-6 {
                return Err(format!("columns: hole {} is not a depth and the bands that make it up", h.name));
            }
        }
        Ok(())
    }

    /// The class of a hole at a depth below its ground (the last band's at, or past, its foot).
    pub fn class_at(h: &Hole, depth: f64) -> u8 {
        h.bands.iter().find(|b| depth < b.1).or(h.bands.last()).map_or(NOT_LOGGED, |b| b.2)
    }
}

/// A logged hole's bands, from its contacts (feet below the ground; `None`
/// where the log states none): waste to the native contact, native soil to the
/// top of bedrock, bedrock to the bottom. The rule is the fence's own
/// (`bandsOf` in the page's fence module), said in depths: a band a hundredth
/// of a foot thick or less is not one, and a contact below the bottom of the
/// hole is the bottom.
pub fn bands_logged(depth: f64, native: Option<f64>, bedrock: Option<f64>) -> Vec<Band> {
    let a = native.map_or(0.0, |n| n.clamp(0.0, depth));
    let a = if a > THIN_FT { a } else { 0.0 };
    let b = bedrock.map_or(depth, |r| r.clamp(a, depth));
    let b = if b - a > THIN_FT { b } else { a };
    // (a hole that stops a hair into rock has no bedrock band: the soil above runs to its foot)
    let b = if depth - b > THIN_FT { b } else { depth };
    let mut out = Vec::with_capacity(3);
    if a > 0.0 {
        out.push(Band(0.0, a, WASTE));
    }
    if b > a {
        out.push(Band(a, b, NATIVE));
    }
    if depth > b {
        out.push(Band(b, depth, BEDROCK));
    }
    if out.is_empty() {
        out.push(Band(0.0, depth, NOT_LOGGED));
    }
    out
}

/// A value against the two levels, the way the laboratory table's card reads
/// it: over the ROD level, else over the PMB level, else under both.
pub fn level(v: f64, rod: Option<f64>, pmb: Option<f64>) -> u8 {
    if rod.is_some_and(|l| v > l) {
        OVER_ROD
    } else if pmb.is_some_and(|l| v > l) {
        OVER_PMB
    } else {
        BELOW
    }
}

/// A sampled hole's bands: `samples` are `(top, base, class)` — a sample's
/// interval and what its mercury was against the levels, `None` for a sample
/// mercury was not read in. Samples overlap (a grab sample inside a
/// composite): a depth takes the WORST of the samples that cover it; where
/// none does, or none that read mercury, it is "not sampled".
pub fn bands_sampled(depth: f64, samples: &[(f64, f64, Option<u8>)]) -> Vec<Band> {
    let mut cuts: Vec<f64> = vec![0.0, depth];
    for s in samples {
        cuts.extend([s.0, s.1].into_iter().filter(|v| *v > 0.0 && *v < depth));
    }
    cuts.sort_by(|a, b| a.total_cmp(b));
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut out: Vec<Band> = Vec::new();
    for w in cuts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        // (the classes of the levels are numbered worst first)
        let class = samples.iter().filter(|s| s.0 <= mid && mid < s.1).filter_map(|s| s.2).min().unwrap_or(NOT_SAMPLED);
        match out.last_mut() {
            Some(b) if b.2 == class => b.1 = w[1],
            _ => out.push(Band(w[0], w[1], class)),
        }
    }
    out
}

// -------------------------------------------------------------------- shapes

/// The prism every band is drawn with: corners as `[x, y, t, nx, ny, nz]` —
/// `x, y` on the unit circle, `t` 0 at the band's top and 1 at its foot, and
/// the way the face looks (out from the axis on the sides, so that flat
/// sides shade as a round one; up and down on the two ends) — and its
/// triangles, wound counter-clockwise seen from outside.
pub fn prism() -> (Vec<[f32; 6]>, Vec<u16>) {
    let n = SIDES as u16;
    let ring: Vec<[f32; 2]> = (0..SIDES).map(|i| { let a = i as f32 / SIDES as f32 * std::f32::consts::TAU; [a.cos(), a.sin()] }).collect();
    let mut v: Vec<[f32; 6]> = Vec::with_capacity(SIDES * 4);
    // the sides' two rings, then the top's and the foot's
    for (t, nz) in [(0.0, None), (1.0, None), (0.0, Some(1.0)), (1.0, Some(-1.0))] {
        for p in &ring {
            v.push(match nz { None => [p[0], p[1], t, p[0], p[1], 0.0], Some(z) => [p[0], p[1], t, 0.0, 0.0, z] });
        }
    }
    let mut ix: Vec<u16> = Vec::with_capacity(SIDES * 6 + (SIDES - 2) * 6);
    for i in 0..n {
        let j = (i + 1) % n;
        ix.extend_from_slice(&[i, n + i, n + j, i, n + j, j]);
    }
    for i in 1..n - 1 {
        ix.extend_from_slice(&[2 * n, 2 * n + i, 2 * n + i + 1]);
        ix.extend_from_slice(&[3 * n, 3 * n + i + 1, 3 * n + i]);
    }
    (v, ix)
}

/// One prism as the shader takes it: where its axis is and the elevation of
/// its top (feet from the pack's origin; unstretched), how long it is; how
/// much wider than a column, and half its height when it is a collar (0 for a
/// band); its colour.
pub type Inst = ([f32; 4], [f32; 3], [u8; 4]);

/// The prisms of the holes `shown` lets through: every band, then the collars
/// (so that, drawn over what the ground hides, a collar is over its column).
/// A collar marks the native contact where there is waste above it, and the
/// water level; neither below the bottom of the hole.
pub fn instances(c: &Columns, origin: [f64; 2], shown: impl Fn(usize, &Hole) -> bool) -> Vec<Inst> {
    let mut out = Vec::new();
    let at = |h: &Hole, depth: f64, len: f64| [(h.x - origin[0]) as f32, (h.y - origin[1]) as f32, (h.z - depth) as f32, len as f32];
    let holes: Vec<&Hole> = c.holes.iter().enumerate().filter(|(i, h)| shown(*i, h)).map(|(_, h)| h).collect();
    for h in &holes {
        for b in &h.bands {
            let rgb = CLASSES[(b.2 as usize).min(CLASSES.len() - 1)].2;
            out.push((at(h, b.0, b.1 - b.0), [1.0, 0.0, 0.0], [rgb[0], rgb[1], rgb[2], 255]));
        }
    }
    for h in &holes {
        for (depth, wide, rgb) in [(h.contact.filter(|d| *d > THIN_FT), COLLAR[0], CONTACT), (h.water, COLLAR[1], WATER)] {
            if let Some(d) = depth.filter(|d| *d <= h.depth) {
                out.push((at(h, d, 0.0), [wide, COLLAR_FT, 0.0], [rgb[0], rgb[1], rgb[2], 255]));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------- pick

/// A column a pointer is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Its place among the chunk's holes.
    pub hole: usize,
    /// How far along the ray the ray is nearest its axis, feet.
    pub along: f64,
    /// How far below the hole's ground that is, feet, and what the hole is there.
    pub depth: f64,
    pub class: u8,
    /// How far the pointer is from the column as drawn, pixels: 0 on it.
    pub px: f64,
}

/// The column a ray points at: of the holes `shown` lets through, the one
/// whose column, as drawn, the ray passes nearest — within `reach_px` pixels
/// of it, and no farther along the ray than `far` (for a caller with
/// something a column is not seen through). `d` and `forward` (the view's own
/// direction) are unit vectors; heights are stretched by `z_scale`, as the
/// ground's are; `px_ft` is how many feet a pixel is across, a foot of depth
/// into the view.
///
/// The ground is not asked: a column is seen through it.
#[allow(clippy::too_many_arguments)]
pub fn pick(c: &Columns, shown: impl Fn(usize, &Hole) -> bool, o: [f64; 3], d: [f64; 3], forward: [f64; 3], z_scale: f64, px_ft: f64, reach_px: f64, far: f64) -> Option<Hit> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // how nearly the ray runs down a hole: straight down one, no depth along it is pointed at
    let across = 1.0 - d[2] * d[2];
    let mut best: Option<Hit> = None;
    for (i, h) in c.holes.iter().enumerate().filter(|(i, h)| shown(*i, h)) {
        let (top, len) = (h.z * z_scale, h.depth * z_scale);
        // from the top of the hole to the ray's start; the hole runs down from its top
        let w = [o[0] - h.x, o[1] - h.y, o[2] - top];
        let (b, dw, e) = (-d[2], dot(d, w), -w[2]);
        let s = if across > 1e-9 { ((e - b * dw) / across).clamp(0.0, len) } else { 0.0 };
        let t = (b * s - dw).max(0.0);
        let gap = [w[0] + t * d[0], w[1] + t * d[1], w[2] + t * d[2] + s];
        let off = dot(gap, gap).sqrt();
        // a pixel there, feet; and the column as it is drawn there
        let ft = (t * dot(d, forward)).max(1e-6) * px_ft;
        let px = ((off - (MIN_FT * 0.5).max(MIN_PX * 0.5 * ft)) / ft).max(0.0);
        if t > far || px > reach_px {
            continue;
        }
        if best.is_none_or(|k| px < k.px || (px == k.px && t < k.along)) {
            let depth = (s / z_scale).clamp(0.0, h.depth);
            best = Some(Hit { hole: i, along: t, depth, class: Columns::class_at(h, depth), px });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(name: &str, x: f64, bands: Vec<Band>) -> Hole {
        let depth = bands.last().unwrap().1;
        Hole { layer: 0, feature: 0, name: name.into(), x, y: 0.0, z: 100.0, depth, bands, contact: None, water: None }
    }

    #[test]
    fn a_logged_hole_is_waste_to_the_contact_native_to_rock_and_rock_to_its_foot() {
        assert_eq!(bands_logged(80.0, Some(7.5), Some(60.0)), vec![Band(0.0, 7.5, WASTE), Band(7.5, 60.0, NATIVE), Band(60.0, 80.0, BEDROCK)]);
        // no waste: native from the ground; no rock met: native to the foot
        assert_eq!(bands_logged(45.4, Some(0.0), Some(5.5)), vec![Band(0.0, 5.5, NATIVE), Band(5.5, 45.4, BEDROCK)]);
        assert_eq!(bands_logged(30.0, Some(12.0), None), vec![Band(0.0, 12.0, WASTE), Band(12.0, 30.0, NATIVE)]);
        // waste on rock: no native band; a contact past the foot is the foot
        assert_eq!(bands_logged(20.0, Some(9.0), Some(9.0)), vec![Band(0.0, 9.0, WASTE), Band(9.0, 20.0, BEDROCK)]);
        assert_eq!(bands_logged(20.0, Some(25.0), None), vec![Band(0.0, 20.0, WASTE)]);
        // every answer is a whole hole
        for (d, n, r) in [(80.0, Some(7.5), Some(60.0)), (10.0, None, None), (10.0, Some(10.0), Some(10.0)), (10.0, Some(4.0), Some(2.0)), (10.0, Some(0.005), Some(9.995))] {
            let c = Columns { layers: vec!["a/b".into()], holes: vec![hole("h", 0.0, bands_logged(d, n, r))] };
            c.check().unwrap_or_else(|e| panic!("{d} {n:?} {r:?}: {e}"));
        }
    }

    #[test]
    fn a_sampled_hole_takes_the_worst_of_the_samples_over_a_depth() {
        assert_eq!(level(250.0, Some(204.0), Some(58.0)), OVER_ROD);
        assert_eq!(level(204.0, Some(204.0), Some(58.0)), OVER_PMB);
        assert_eq!(level(58.0, Some(204.0), Some(58.0)), BELOW);
        assert_eq!(level(1e6, None, None), BELOW);
        // a grab sample inside a composite, a gap, a sample mercury was not read in, and the unsampled foot
        let got = bands_sampled(20.0, &[(0.0, 5.0, Some(BELOW)), (2.0, 3.0, Some(OVER_ROD)), (5.0, 10.0, Some(OVER_PMB)), (12.0, 15.0, None), (15.0, 17.0, Some(BELOW))]);
        assert_eq!(got, vec![Band(0.0, 2.0, BELOW), Band(2.0, 3.0, OVER_ROD), Band(3.0, 5.0, BELOW), Band(5.0, 10.0, OVER_PMB), Band(10.0, 15.0, NOT_SAMPLED), Band(15.0, 17.0, BELOW), Band(17.0, 20.0, NOT_SAMPLED)]);
        // samples past the foot stop at it, and equal neighbours are one band
        assert_eq!(bands_sampled(8.0, &[(0.0, 5.0, Some(BELOW)), (5.0, 10.0, Some(BELOW))]), vec![Band(0.0, 8.0, BELOW)]);
        assert_eq!(bands_sampled(8.0, &[]), vec![Band(0.0, 8.0, NOT_SAMPLED)]);
    }

    #[test]
    fn the_chunk_round_trips_and_refuses_a_hole_that_is_not_whole() {
        let mut h = hole("SB-9", 10.0, bands_logged(80.0, Some(7.5), Some(60.0)));
        h.contact = Some(7.5);
        h.water = Some(32.0);
        let c = Columns { layers: vec!["invest/borings".into()], holes: vec![h, hole("TP01", 20.0, vec![Band(0.0, 10.0, NOT_SAMPLED)])] };
        let j = c.to_json();
        assert_eq!(Columns::from_json(&j).unwrap(), c);
        // a hole that states no contact or water says nothing of them
        assert_eq!(j.matches("\"c\":").count(), 1);
        assert_eq!(j.matches("\"w\":").count(), 1);
        let mut gap = c.clone();
        gap.holes[0].bands[1].0 = 9.0;
        assert!(gap.check().is_err());
        let mut short = c.clone();
        short.holes[1].depth = 12.0;
        assert!(short.check().is_err());
        let mut whose = c.clone();
        whose.holes[1].layer = 3;
        assert!(whose.check().is_err());
        assert_eq!(Columns::class_at(&c.holes[0], 7.4), WASTE);
        assert_eq!(Columns::class_at(&c.holes[0], 7.5), NATIVE);
        assert_eq!(Columns::class_at(&c.holes[0], 80.0), BEDROCK);
    }

    #[test]
    fn the_prism_is_closed_and_every_face_looks_outward() {
        let (v, ix) = prism();
        assert_eq!(v.len(), SIDES * 4);
        assert_eq!(ix.len(), SIDES * 6 + (SIDES - 2) * 6);
        // top at z 1, foot at z 0 (t runs down the hole)
        let p = |i: u16| { let c = v[i as usize]; [c[0] as f64, c[1] as f64, 1.0 - c[2] as f64] };
        let mut edges = std::collections::HashMap::new();
        for t in ix.chunks_exact(3) {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let (e1, e2) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let face = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            // the way the triangle is wound is the way its corners say it looks, and away from the middle
            let n = v[t[0] as usize];
            let mid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0 - 0.5];
            assert!(face[0] * n[3] as f64 + face[1] * n[4] as f64 + face[2] * n[5] as f64 > 0.0, "{t:?}");
            assert!(face[0] * mid[0] + face[1] * mid[1] + face[2] * mid[2] > 0.0, "{t:?}");
            // (edges are counted by place: the ends' corners are the sides' corners again)
            let key = |q: [f64; 3]| [(q[0] * 1e4).round() as i64, (q[1] * 1e4).round() as i64, (q[2] * 1e4).round() as i64];
            for (s, e) in [(a, b), (b, c), (c, a)] {
                *edges.entry((key(s), key(e))).or_insert(0) += 1;
            }
        }
        // closed: every edge is walked once each way
        assert!(edges.iter().all(|((s, e), n)| *n == 1 && edges.get(&(*e, *s)) == Some(&1)));
    }

    #[test]
    fn a_hole_is_a_prism_a_band_and_a_collar_at_its_contact_and_its_water() {
        let mut a = hole("A", 1010.0, bands_logged(80.0, Some(7.5), Some(60.0)));
        a.contact = Some(7.5);
        a.water = Some(32.0);
        let mut b = hole("B", 1020.0, bands_logged(40.0, Some(0.0), None));
        // no waste: no collar at the ground; water below the foot is not drawn
        b.contact = Some(0.0);
        b.water = Some(55.0);
        let c = Columns { layers: vec!["a/b".into()], holes: vec![a, b] };
        let all = instances(&c, [1000.0, 0.0], |_, _| true);
        assert_eq!(all.len(), 3 + 1 + 2);
        // bands first, in order, end to end, from the ground down
        assert_eq!(all[0].0, [10.0, 0.0, 100.0, 7.5]);
        assert_eq!(all[1].0, [10.0, 0.0, 92.5, 52.5]);
        assert_eq!(all[2].0, [10.0, 0.0, 40.0, 20.0]);
        assert_eq!(all[2].2, [0x9B, 0x8B, 0xD6, 255]);
        assert_eq!(all[3].0, [20.0, 0.0, 100.0, 40.0]);
        // then the collars: wider than a column, at their depths, no length of their own
        assert_eq!(all[4].0, [10.0, 0.0, 92.5, 0.0]);
        assert!(all[4].1[0] > 1.0 && all[4].1[1] > 0.0 && all[4].2 == [0xFF, 0xD3, 0x4D, 255]);
        assert_eq!(all[5].0, [10.0, 0.0, 68.0, 0.0]);
        assert_eq!(all[5].2, [0x55, 0xC1, 0xFF, 255]);
        // a hole that is not shown has neither
        assert_eq!(instances(&c, [1000.0, 0.0], |i, _| i == 1).len(), 1);
        assert!(instances(&c, [1000.0, 0.0], |_, _| false).is_empty());
    }

    #[test]
    fn a_ray_points_at_the_column_it_passes_nearest_and_says_how_deep() {
        let c = Columns { layers: vec!["a/b".into()], holes: vec![hole("A", 0.0, bands_logged(80.0, Some(10.0), Some(60.0))), hole("B", 30.0, bands_logged(40.0, None, None))] };
        let all = |_: usize, _: &Hole| true;
        // level, from the south, at 70 ft elevation: 30 ft down hole A, in its native soil
        let (f, px_ft) = ([0.0, 1.0, 0.0], 0.001);
        let hit = pick(&c, all, [0.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert_eq!((hit.hole, hit.class), (0, NATIVE));
        assert!((hit.depth - 30.0).abs() < 1e-9 && (hit.along - 200.0).abs() < 1e-9 && hit.px == 0.0);
        // a foot to one side is still on a column 2.4 ft across; 2.2 ft is five pixels off it there (0.2 ft a pixel)
        assert_eq!(pick(&c, all, [1.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap().px, 0.0);
        let near = pick(&c, all, [MIN_FT * 0.5 + 1.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert!((near.px - 5.0).abs() < 1e-9, "{near:?}");
        assert!(pick(&c, all, [MIN_FT * 0.5 + 1.4, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).is_none());
        // from far a column is three pixels across however thin it is on the ground: at 4000 ft, 4 ft a pixel
        let far = pick(&c, all, [4.0, -4000.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert_eq!(far.px, 0.0);
        // below the foot of the hole the ray is nearest the foot; above its top, the top
        let foot = pick(&c, all, [0.0, -200.0, 18.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert!((foot.depth - 80.0).abs() < 1e-9 && foot.class == BEDROCK && (foot.px - (2.0 - MIN_FT * 0.5) / 0.2).abs() < 1e-9);
        // heights stretched: the same ray is half as deep down a hole drawn twice as tall
        let tall = pick(&c, all, [0.0, -200.0, 140.0], f, f, 2.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert!((tall.depth - 30.0).abs() < 1e-9);
        // something standing in front of it hides it; a hole not shown is not pointed at
        assert!(pick(&c, all, [0.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, 150.0).is_none());
        assert_eq!(pick(&c, |i, _| i == 1, [30.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap().hole, 1);
        assert!(pick(&c, |i, _| i == 1, [0.0, -200.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).is_none());
        // of two within reach, the nearer to the pointer
        let between = pick(&c, all, [14.0, -4000.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert_eq!(between.hole, 0);
        let other = pick(&c, all, [16.0, -4000.0, 70.0], f, f, 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert_eq!(other.hole, 1);
        // looking down across it: the depth is where the ray passes the axis
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let down = pick(&c, all, [0.0, -150.0, 250.0 - 45.0], [0.0, s, -s], [0.0, s, -s], 1.0, px_ft, 6.0, f64::INFINITY).unwrap();
        assert!((down.depth - 45.0).abs() < 1e-6 && down.class == NATIVE, "{down:?}");
    }
}
