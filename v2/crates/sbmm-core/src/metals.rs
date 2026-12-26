//! What the laboratory found down a hole: a table of samples by depth, a
//! metal's scale, and a hole's column read as that metal.
//!
//! The pack carries a table (`m/holes`, `m/ea`: JSON) of every sample of every
//! hole of a layer, as the source wrote it: a row is one string, a word a
//! metal in the order of `symbols` — `9900` a result, `1.2U` not detected at a
//! limit of 1.2, `-` nothing reported. The words are parsed here for the view
//! and in the page for a card; neither keeps a copy of the numbers in a form
//! of its own.
//!
//! THE SCALE of a metal that has a cleanup level (the ROD's) is about that
//! level: two decades under it in one run of colours, a decade and a half over
//! it in another, and nothing between them, so that which side a sample is on
//! is seen before how far. A metal with no level has one run of colours over
//! what its samples hold, and says that it has no level.
//!
//! A NON-DETECT IS NOT A VALUE. It is its limit, drawn thin and hollow, never
//! over a level however high the limit was, and counted by itself.
//!
//! Samples overlap (a grab sample inside a composite): a depth is the highest
//! RESULT of the samples that cover it, a non-detect only where there is no
//! result, and "not sampled" where there is neither.

use crate::columns::Hole;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One sample: top and base, feet; its name; its date; its results; and its
/// field duplicate's, where one was taken.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample(pub f64, pub f64, pub String, pub String, pub String, #[serde(default, skip_serializing_if = "Option::is_none")] pub Option<String>);

/// The table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub units: String,
    pub symbols: Vec<String>,
    /// Each named level's value for each metal it has one for.
    pub levels: BTreeMap<String, BTreeMap<String, f64>>,
    /// Where the samples are from, for a card's line.
    #[serde(default)]
    pub source: String,
    pub records: BTreeMap<String, Vec<Sample>>,
}

/// The level a scale is about.
pub const LEVEL: &str = "ROD";
/// How far a levelled scale runs either side of its level, times it.
const UNDER: f64 = 100.0;
const OVER: f64 = 30.0;

impl Table {
    pub fn from_json(s: &str) -> Result<Table, String> {
        let t: Table = serde_json::from_str(s).map_err(|e| format!("metals: {e}"))?;
        t.check()?;
        Ok(t)
    }

    /// Every row has a word a metal, each a word there can be, over an interval with a length.
    pub fn check(&self) -> Result<(), String> {
        for (hole, list) in &self.records {
            for s in list {
                let ok = |row: &str| row.split(' ').count() == self.symbols.len() && row.split(' ').all(|w| w == "-" || read(w).is_some());
                if !(s.1 > s.0 && s.0 >= 0.0) || !ok(&s.4) || !s.5.as_deref().is_none_or(ok) {
                    return Err(format!("metals: {hole} {}: not an interval and a word a metal", s.2));
                }
            }
        }
        Ok(())
    }

    pub fn metal(&self, symbol: &str) -> Option<usize> {
        self.symbols.iter().position(|s| s == symbol)
    }
}

/// What a word says: a result, or the limit it was not detected at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Read {
    Found(f64),
    Under(f64),
}

/// Read a word (`None`: nothing was reported, or it is no word).
pub fn read(word: &str) -> Option<Read> {
    let end = word.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(word.len());
    let v: f64 = word[..end].parse().ok()?;
    match &word[end..] {
        "U" | "UJ" => Some(Read::Under(v)),
        "" | "J" | "J+" | "J-" => Some(Read::Found(v)),
        _ => None,
    }
}

impl Sample {
    pub fn read(&self, metal: usize) -> Option<Read> {
        read(self.4.split(' ').nth(metal)?)
    }
}

/// A metal's scale.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scale {
    pub metal: String,
    pub units: String,
    /// The level it is about; none: one run from `lo` to `hi`.
    pub level: Option<f64>,
    pub lo: f64,
    pub hi: f64,
    /// The colours: under the level (or all of it), and over it. Even along the logarithm.
    pub under: Vec<String>,
    pub over: Vec<String>,
}

/// Under a level: from slate through teal to a pale green. Over it: amber, red, magenta.
const COOL: [[u8; 3]; 3] = [[0x4A, 0x6C, 0x8F], [0x3F, 0xA9, 0xA4], [0xCF, 0xE3, 0x9A]];
const HOT: [[u8; 3]; 3] = [[0xFF, 0xB0, 0x2E], [0xF2, 0x4A, 0x3A], [0xD0, 0x1F, 0xA0]];
/// A metal with no level: one run, slate to a pale yellow, with no warning colour in it.
const PLAIN: [[u8; 3]; 4] = [[0x4A, 0x6C, 0x8F], [0x3F, 0xA9, 0xA4], [0x9F, 0xD0, 0x7E], [0xF3, 0xEB, 0x9B]];
/// A non-detect's outline, and a stretch no sample covers.
pub const LIMIT: [u8; 3] = [0xB4, 0xC6, 0xD2];
pub const UNSAMPLED: [u8; 3] = [0x6C, 0x7F, 0x8A];

fn along(run: &[[u8; 3]], t: f64) -> [u8; 3] {
    let at = t.clamp(0.0, 1.0) * (run.len() - 1) as f64;
    let i = (at as usize).min(run.len() - 2);
    let f = at - i as f64;
    std::array::from_fn(|k| (run[i][k] as f64 + (run[i + 1][k] as f64 - run[i][k] as f64) * f).round() as u8)
}

fn hexes(run: &[[u8; 3]]) -> Vec<String> {
    run.iter().map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])).collect()
}

/// A number to one figure: down, or up.
fn round_to(v: f64, up: bool) -> f64 {
    let p = 10f64.powf(v.log10().floor());
    let q = v / p;
    (if up { (q - 1e-9).ceil() } else { (q + 1e-9).floor() }) * p
}

impl Scale {
    /// The scale of a metal over what every table holds of it. None: nothing was ever found of it.
    pub fn of(tables: &[&Table], metal: &str) -> Option<Scale> {
        let units = tables.first()?.units.clone();
        let level = tables.iter().find_map(|t| t.levels.get(LEVEL)?.get(metal).copied());
        if let Some(l) = level {
            return Some(Scale { metal: metal.into(), units, level, lo: l / UNDER, hi: l * OVER, under: hexes(&COOL), over: hexes(&HOT) });
        }
        let mut v: Vec<f64> = Vec::new();
        for t in tables {
            let Some(m) = t.metal(metal) else { continue };
            v.extend(t.records.values().flatten().filter_map(|s| match s.read(m) { Some(Read::Found(v)) if v > 0.0 => Some(v), _ => None }));
        }
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q).round() as usize).copied();
        let (lo, hi) = (round_to(at(0.02)?, false), round_to(at(0.98)?, true));
        Some(Scale { metal: metal.into(), units, level: None, lo, hi: hi.max(lo * 10.0), under: hexes(&PLAIN), over: Vec::new() })
    }

    pub fn over(&self, v: f64) -> bool {
        self.level.is_some_and(|l| v > l)
    }

    pub fn colour(&self, v: f64) -> [u8; 3] {
        let t = |a: f64, b: f64| (v.max(1e-9) / a).ln() / (b / a).ln();
        match self.level {
            Some(l) if v > l => along(&HOT, t(l, self.hi)),
            Some(l) => along(&COOL, t(self.lo, l)),
            None => along(&PLAIN, t(self.lo, self.hi)),
        }
    }
}

/// A stretch of a hole, and which of its samples speaks for it (none: not sampled).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub top: f64,
    pub base: f64,
    pub sample: Option<usize>,
}

/// A hole of `depth` feet as one metal: the stretches that make it up, from the ground down.
pub fn stretches(depth: f64, samples: &[Sample], metal: usize) -> Vec<Stretch> {
    let mut cuts = vec![0.0, depth];
    for s in samples {
        cuts.extend([s.0, s.1].into_iter().filter(|v| *v > 0.0 && *v < depth));
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut out: Vec<Stretch> = Vec::new();
    for w in cuts.windows(2) {
        let sample = speaks(samples, metal, (w[0] + w[1]) * 0.5);
        match out.last_mut() {
            Some(b) if b.sample == sample => b.base = w[1],
            _ => out.push(Stretch { top: w[0], base: w[1], sample }),
        }
    }
    out
}

/// The sample that speaks for a depth: the highest result of those that cover it, else a non-detect of the lowest limit.
pub fn speaks(samples: &[Sample], metal: usize, at: f64) -> Option<usize> {
    let rank = |r: Read| match r { Read::Found(v) => (1, v), Read::Under(v) => (0, -v) };
    let mut best: Option<(usize, (i32, f64))> = None;
    for (i, s) in samples.iter().enumerate().filter(|(_, s)| s.0 <= at && at < s.1) {
        let Some(k) = s.read(metal).map(rank) else { continue };
        if best.is_none_or(|b| k.0 > b.1 .0 || (k.0 == b.1 .0 && k.1 > b.1 .1)) {
            best = Some((i, k));
        }
    }
    best.map(|b| b.0)
}

/// How many samples of a metal there are: found, over the level, not detected, and not detected at a limit over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Count {
    pub holes: usize,
    /// Holes with a sample over the level.
    pub holes_over: usize,
    pub samples: usize,
    pub over: usize,
    pub under_limit: usize,
    pub limit_over: usize,
}

impl Count {
    pub fn add(&mut self, samples: &[Sample], metal: usize, scale: &Scale) {
        let (mut any, mut hot) = (false, false);
        for r in samples.iter().filter_map(|s| s.read(metal)) {
            any = true;
            self.samples += 1;
            match r {
                Read::Found(v) => {
                    self.over += scale.over(v) as usize;
                    hot |= scale.over(v);
                }
                Read::Under(v) => {
                    self.under_limit += 1;
                    self.limit_over += scale.over(v) as usize;
                }
            }
        }
        self.holes += any as usize;
        self.holes_over += hot as usize;
    }
}

/// How a stretch is drawn: how wide of a column, and in which way (`columns.wgsl`).
pub const THREAD: [f32; 3] = [0.42, 0.0, 0.0];
pub const HOLLOW: [f32; 3] = [0.8, 0.0, 1.0];
pub const PLAIN_WIDE: [f32; 3] = [1.15, 0.0, 0.0];
pub const GLOWING: [f32; 3] = [1.9, 0.0, 2.0];

/// The prisms of one hole as a metal, into `out`: what is over the level last of all, by the caller's own list (`hot`).
pub fn instances(h: &Hole, samples: &[Sample], metal: usize, scale: &Scale, origin: [f64; 2], out: &mut Vec<crate::columns::Inst>, hot: &mut Vec<crate::columns::Inst>) {
    for s in stretches(h.depth, samples, metal) {
        let at = [(h.x - origin[0]) as f32, (h.y - origin[1]) as f32, (h.z - s.top) as f32, (s.base - s.top) as f32];
        let (wide, rgb) = match s.sample.and_then(|i| samples[i].read(metal)) {
            None => (THREAD, UNSAMPLED),
            Some(Read::Under(_)) => (HOLLOW, LIMIT),
            Some(Read::Found(v)) => (if scale.over(v) { GLOWING } else { PLAIN_WIDE }, scale.colour(v)),
        };
        let i = (at, wide, [rgb[0], rgb[1], rgb[2], 255]);
        if wide == GLOWING { hot.push(i) } else { out.push(i) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(top: f64, base: f64, row: &str) -> Sample {
        Sample(top, base, format!("{top}/{base}"), "2025-01-01".into(), row.into(), None)
    }

    fn table(rows: &[(f64, f64, &str)]) -> Table {
        Table {
            units: "mg/kg".into(),
            symbols: vec!["Hg".into(), "Pb".into()],
            levels: BTreeMap::from([("ROD".into(), BTreeMap::from([("Hg".into(), 204.0)]))]),
            source: String::new(),
            records: BTreeMap::from([("A".into(), rows.iter().map(|r| s(r.0, r.1, r.2)).collect())]),
        }
    }

    #[test]
    fn a_word_is_a_result_a_limit_or_nothing() {
        assert_eq!(read("9900"), Some(Read::Found(9900.0)));
        assert_eq!(read("0.48J"), Some(Read::Found(0.48)));
        assert_eq!(read("3.1J+"), Some(Read::Found(3.1)));
        assert_eq!(read("7J-"), Some(Read::Found(7.0)));
        assert_eq!(read("0.095U"), Some(Read::Under(0.095)));
        assert_eq!(read("1UJ"), Some(Read::Under(1.0)));
        assert_eq!(read("-"), None);
        assert_eq!(read("12R"), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_table_round_trips_and_refuses_a_row_that_is_not_one() {
        let mut t = table(&[(0.0, 5.0, "150 11J"), (5.0, 10.0, "0.1U -")]);
        t.records.get_mut("A").unwrap()[0].5 = Some("140 12".into());
        let j = serde_json::to_string(&t).unwrap();
        assert_eq!(Table::from_json(&j).unwrap(), t);
        assert!(table(&[(0.0, 5.0, "150")]).check().is_err());
        assert!(table(&[(0.0, 5.0, "150 high")]).check().is_err());
        assert!(table(&[(5.0, 5.0, "150 11")]).check().is_err());
        t.records.get_mut("A").unwrap()[0].5 = Some("140".into());
        assert!(t.check().is_err());
    }

    #[test]
    fn a_depth_is_its_highest_result_and_a_limit_only_where_there_is_no_result() {
        let v = [s(0.0, 10.0, "50 1"), s(2.0, 3.0, "500J 1"), s(4.0, 5.0, "900U 1"), s(12.0, 15.0, "0.2U 1"), s(13.0, 14.0, "0.1U 1"), s(15.0, 18.0, "- 7")];
        let got: Vec<(f64, f64, Option<usize>)> = stretches(20.0, &v, 0).iter().map(|s| (s.top, s.base, s.sample)).collect();
        // (the grab sample's 500 inside the composite; the 900 that is only a limit says nothing against a result)
        assert_eq!(got, vec![(0.0, 2.0, Some(0)), (2.0, 3.0, Some(1)), (3.0, 10.0, Some(0)), (10.0, 12.0, None), (12.0, 13.0, Some(3)), (13.0, 14.0, Some(4)), (14.0, 15.0, Some(3)), (15.0, 20.0, None)]);
        // a sample past the foot of the hole stops at it; no samples is one stretch
        assert_eq!(stretches(1.5, &v, 0), vec![Stretch { top: 0.0, base: 1.5, sample: Some(0) }]);
        assert_eq!(stretches(9.0, &[], 0), vec![Stretch { top: 0.0, base: 9.0, sample: None }]);
    }

    #[test]
    fn a_scale_breaks_at_its_level_and_a_limit_is_never_over_it() {
        let t = table(&[(0.0, 5.0, "150 11"), (5.0, 10.0, "2200 40"), (10.0, 15.0, "300U 3"), (15.0, 20.0, "0.1U 0.9U")]);
        let hg = Scale::of(&[&t], "Hg").unwrap();
        assert_eq!((hg.level, hg.lo, hg.hi), (Some(204.0), 2.04, 6120.0));
        // just at the level and just over it are two colours, not one
        assert_eq!(hg.colour(204.0), COOL[2]);
        assert_eq!(hg.colour(204.0001), HOT[0]);
        assert_eq!(hg.colour(0.001), COOL[0]);
        assert_eq!(hg.colour(1e6), HOT[2]);
        // half way along the logarithm is the middle colour
        assert_eq!(hg.colour(20.4), COOL[1]);
        let pb = Scale::of(&[&t], "Pb").unwrap();
        assert_eq!((pb.level, pb.lo, pb.hi), (None, 3.0, 40.0));
        assert!(!pb.over(1e9) && pb.over.is_empty());
        assert!(Scale::of(&[&t], "Xx").is_none());
        let mut n = Count::default();
        n.add(&t.records["A"], 0, &hg);
        assert_eq!(n, Count { holes: 1, holes_over: 1, samples: 4, over: 1, under_limit: 2, limit_over: 1 });
    }

    #[test]
    fn a_hole_as_a_metal_is_a_thread_where_it_was_not_sampled_and_broad_where_it_is_over() {
        let t = table(&[(0.0, 5.0, "150 11"), (5.0, 10.0, "2200 40"), (12.0, 15.0, "300U 3")]);
        let h = Hole { layer: 0, feature: 0, name: "A".into(), x: 1010.0, y: 0.0, z: 100.0, depth: 15.0, bands: vec![crate::columns::Band(0.0, 15.0, 3)], contact: None, water: None };
        let (mut out, mut hot) = (Vec::new(), Vec::new());
        instances(&h, &t.records["A"], 0, &Scale::of(&[&t], "Hg").unwrap(), [1000.0, 0.0], &mut out, &mut hot);
        assert_eq!(out.iter().map(|i| (i.0[2], i.0[3], i.1)).collect::<Vec<_>>(), vec![(100.0, 5.0, PLAIN_WIDE), (90.0, 2.0, THREAD), (88.0, 3.0, HOLLOW)]);
        assert_eq!(hot.iter().map(|i| (i.0, i.1)).collect::<Vec<_>>(), vec![([10.0, 0.0, 95.0, 5.0], GLOWING)]);
        // broad over, thin under a limit, thinnest where there is nothing
        const { assert!(GLOWING[0] > PLAIN_WIDE[0] && PLAIN_WIDE[0] > HOLLOW[0] && HOLLOW[0] > THREAD[0]) };
    }
}
