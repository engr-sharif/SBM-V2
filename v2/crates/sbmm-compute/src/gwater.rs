//! The water table of a round of readings, as the page and the engine take it.
//!
//! The chunk `g/gwater` has the wells and every level read in them; which of
//! them one surface is held to, the surface and its error are the kernel's
//! (`sbmm_kernels::watertable`). What is worked out here is what is said and
//! drawn: the rounds there are, the levels a round is held to, how strongly
//! each node is drawn, where the water is at the ground, and where the
//! contours are named.

use base64::Engine as _;
use sbmm_core::surface::Surface;
use sbmm_kernels::watertable::{self as wt, End, Held, Lattice, Out, Slope, Well};
use serde_json::{json, Value};

pub const CHUNK: &str = "g/gwater";
pub const GROUND: &str = "g/gwground";
/// Two measures of open water this near one another say it stood there between them, feet.
const AGREE_FT: f64 = 0.5;
/// A gauge read this near a round, days, says how its water stood on it; and one read either side of it, no further
/// apart than this, says it between them.
const GAUGE_DAYS: i64 = 7;
const GAUGE_APART: i64 = 62;
/// A shore holds the surface where a well is this near it, feet: the far side of a lake says nothing of the wells.
const SHORE_NEAR_FT: f64 = 600.0;
/// Feet along a shore between the places it holds the surface at.
const SHORE_FT: f64 = 150.0;
/// The surface is drawn whole within this of a well, and fainter from there to as far as this, feet.
pub const NEAR_FT: f64 = 300.0;
pub const FAR_FT: f64 = 1000.0;
/// The ways the water goes that are drawn: feet between the places round the impoundment they begin at, how near another
/// a way begins, and how near one it comes before it is that one.
const RIM_FT: f64 = 250.0;
const APART_FT: f64 = 170.0;
const JOIN_FT: f64 = 40.0;
/// A well this near a shore says how the ground's water stands against the open water's, feet; and it stands level with
/// it within this much, feet: what the gauge's zero is known to.
const BESIDE_FT: f64 = 500.0;
const WITHIN_FT: f64 = 0.16;
/// The waters the site's stands between.
/// What a level handed over with a job was read by.
const ADDED: &str = "a reading added on this computer";
pub const HIGH: &str = "Herman Impoundment";
pub const LAKE: &str = "Clear Lake";
/// What it is drawn at out there, of its strength.
const FAINT: f64 = 0.25;

struct Reading {
    day: i64,
    z: Option<f64>,
}

/// A body of open water whose level was read: by a gauge, or measured on a few days by something else.
struct Water {
    name: String,
    /// Where it holds the surface: its shore, or — a pool smaller than what is drawn of it — the place of its gauge.
    ring: Vec<[f64; 2]>,
    at: Option<[f64; 2]>,
    /// A day, the level, and which of `bys` read it.
    gauge: Vec<(i64, f64, usize)>,
    /// How many of those, from the first, are the pack's: the rest were handed over with a job.
    own: usize,
    by: String,
    bys: Vec<String>,
    note: String,
    measured: Vec<(i64, f64, String)>,
}

pub struct Wells {
    ids: Vec<String>,
    wells: Vec<Well>,
    levels: Vec<Vec<Reading>>,
    unit: Vec<Option<Out>>,
    rounds: Vec<(i64, i64)>,
    at: Lattice,
    open: Vec<(String, Vec<[f64; 2]>)>,
    waters: Vec<Water>,
}

/// A round as it is read: for each well what was read and, of that, what is used.
struct Round {
    level: Vec<Option<f64>>,
    said: Vec<Option<Option<Out>>>,
    used: Vec<usize>,
    dry: usize,
}

impl Wells {
    pub fn from_json(text: &str) -> Result<Wells, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let ring = |r: &Value| -> Vec<[f64; 2]> { r.as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect() };
        let (mut ids, mut wells, mut levels) = (Vec::new(), Vec::new(), Vec::new());
        for w in v["wells"].as_array().ok_or("no wells")? {
            let g = w["ground"].as_f64();
            let at = |k: &str| Some(g? - w[k].as_f64()?);
            ids.push(w["id"].as_str().unwrap_or("").to_string());
            wells.push(Well { x: w["x"].as_f64().ok_or("a well with no place")?, y: w["y"].as_f64().ok_or("a well with no place")?, top: at("top"), foot: at("bot") });
            levels.push(w["levels"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(|l| Some(Reading { day: l[0].as_i64()?, z: l[2].as_f64() })).collect::<Vec<_>>());
        }
        let usual: Vec<Option<f64>> = levels.iter().map(|l| wt::median(&l.iter().filter_map(|r| r.z).collect::<Vec<_>>())).collect();
        let unit = wt::unit(&wells, &usual);
        let rounds = v["rounds"].as_array().ok_or("no rounds")?.iter().filter_map(|r| Some((r[0].as_i64()?, r[1].as_i64()?))).collect();
        let l = &v["lattice"];
        let at = Lattice { x0: l["x0"].as_f64().ok_or("no lattice")?, y0: l["y0"].as_f64().ok_or("no lattice")?, cell: l["cell"].as_f64().filter(|c| *c > 0.0).ok_or("no lattice")?, nx: l["nx"].as_u64().unwrap_or(0) as usize, ny: l["ny"].as_u64().unwrap_or(0) as usize };
        let open: Vec<(String, Vec<[f64; 2]>)> = v["open"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().map(|o| (o["name"].as_str().unwrap_or("").to_string(), ring(&o["ring"]))).filter(|o| o.1.len() >= 3).collect();
        let measured: Vec<(i64, f64, String)> = v["known"]["levels"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(|l| Some((l["day"].as_i64()?, l["z"].as_f64()?, l["by"].as_str()?.to_string()))).collect();
        let waters = v["waters"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter_map(|w| {
                let name = w["name"].as_str()?.to_string();
                let at = w["at"].as_array().and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?]));
                let ring = open.iter().find(|o| o.0 == name).map(|o| o.1.clone()).unwrap_or_default();
                let gauge: Vec<(i64, f64, usize)> = w["levels"].as_array()?.iter().filter_map(|l| Some((l[0].as_i64()?, l[1].as_f64()?, l[2].as_u64().unwrap_or(0) as usize))).collect();
                let by = w["by"].as_str().unwrap_or("").to_string();
                let bys = w["bys"].as_array().map_or_else(|| vec![by.clone()], |b| b.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect());
                let measured = if v["known"]["name"] == name.as_str() { measured.clone() } else { Vec::new() };
                (at.is_some() || !ring.is_empty()).then(|| Water { name, ring, at, own: gauge.len(), gauge, by, bys, note: w["note"].as_str().unwrap_or("").into(), measured })
            })
            .collect();
        Ok(Wells { ids, wells, levels, unit, rounds, at, open, waters })
    }

    /// Levels of the impoundment read since, handed over with a job in place of any handed over before.
    pub fn add(&mut self, read: &[(i64, f64)]) {
        let Some(w) = self.waters.iter_mut().find(|w| w.name == HIGH) else { return };
        w.gauge.truncate(w.own);
        w.gauge.sort_by_key(|g| g.0);
        if read.is_empty() {
            return;
        }
        let by = w.bys.iter().position(|b| b == ADDED).unwrap_or_else(|| {
            w.bys.push(ADDED.into());
            w.bys.len() - 1
        });
        w.gauge.extend(read.iter().map(|r| (r.0, r.1, by)));
    }

    fn round(&self, k: usize) -> Round {
        let (a, b) = self.rounds[k];
        let on = |l: &'_ [Reading]| -> Vec<Option<f64>> { l.iter().filter(|r| r.day >= a && r.day <= b).map(|r| r.z).collect() };
        // the last level read in each well over the round's days
        let level: Vec<Option<f64>> = self.levels.iter().map(|l| on(l).into_iter().flatten().next_back()).collect();
        let dry = self.levels.iter().zip(&level).filter(|(l, z)| z.is_none() && !on(l).is_empty()).count();
        let said = wt::choose(&self.wells, &self.unit, &level);
        let used = (0..self.wells.len()).filter(|&i| said[i] == Some(None)).collect();
        Round { level, said, used, dry }
    }

    /// A water's level on a round's days, and by what: its gauge, read in them or either side of them; else two measures
    /// of it, one either side, that agree.
    fn level(&self, w: &Water, k: usize) -> Option<(f64, String)> {
        let (a, b) = self.rounds[k];
        let hundredth = |z: f64| (z * 100.0).round() / 100.0;
        // (on the round's own days where it was read on them: the lake can come up two feet in the week about them)
        for about in [0, GAUGE_DAYS] {
            let near: Vec<&(i64, f64, usize)> = w.gauge.iter().filter(|g| g.0 >= a - about && g.0 <= b + about).collect();
            if let Some(z) = wt::median(&near.iter().map(|g| g.1).collect::<Vec<_>>()) {
                return Some((hundredth(z), w.bys.get(near.last().expect("there is one").2).unwrap_or(&w.by).clone()));
            }
        }
        let mid = (a + b) as f64 * 0.5;
        let mut all = w.gauge.clone();
        all.sort_by_key(|g| g.0);
        let between = |p: (i64, f64), q: (i64, f64)| p.1 + (q.1 - p.1) * (mid - p.0 as f64) / (q.0 - p.0) as f64;
        if let (Some(p), Some(q)) = (all.iter().rfind(|g| g.0 <= a), all.iter().find(|g| g.0 >= b)) {
            if q.0 > p.0 && q.0 - p.0 <= GAUGE_APART {
                return Some((hundredth(between((p.0, p.1), (q.0, q.1))), format!("{}, between two readings", w.bys.get(p.2).unwrap_or(&w.by))));
            }
        }
        let (p, q) = (w.measured.iter().rfind(|m| m.0 <= a)?, w.measured.iter().find(|m| m.0 >= b)?);
        if (p.1 - q.1).abs() > AGREE_FT || p.0 == q.0 {
            return None;
        }
        Some((hundredth(between((p.0, p.1), (q.0, q.1))), format!("{} by {}, {} by {}", feet(p.1, 2), p.2, feet(q.1, 2), q.2)))
    }

    fn points(&self, r: &Round) -> Vec<Held> {
        r.used.iter().map(|&i| Held { x: self.wells[i].x, y: self.wells[i].y, z: r.level[i].expect("a used well was read") }).collect()
    }

    /// Where a water holds the surface at its level: its gauge's place, or its shore every so many feet where one of the
    /// wells of the round is near it.
    fn shore(&self, w: &Water, z: f64, wells: &[Held]) -> Vec<Held> {
        if let Some([x, y]) = w.at {
            return vec![Held { x, y, z }];
        }
        along(&w.ring, SHORE_FT).into_iter().filter(|p| wells.iter().any(|h| (h.x - p[0]).hypot(h.y - p[1]) <= SHORE_NEAR_FT)).map(|[x, y]| Held { x, y, z }).collect()
    }

    /// The rounds that have the wells for a surface: which, when, how many wells were read and used, and the error. And
    /// the ground at the lattice's nodes, which is every round's: 32-bit floats, the south row first, in base64.
    pub fn rounds_json(&self, ground: &Surface) -> Value {
        let rounds: Vec<Value> = (0..self.rounds.len())
            .filter_map(|k| {
                let r = self.round(k);
                let e = (r.used.len() >= wt::LEAST).then(|| wt::leave_one_out(&self.points(&r), r.used.len()).and_then(|l| wt::error(&l)))??;
                // the two waters it lies between, and how far the wells by the shore stand over the lake
                let of = |n: &str| self.waters.iter().find(|w| w.name == n).and_then(|w| self.level(w, k));
                let (lake, hi) = (of(LAKE).map(|l| l.0), of(HIGH));
                let over: Vec<f64> = lake.map_or_else(Vec::new, |z| self.beside(&r, z).iter().map(|b| b.1).collect());
                Some(json!({ "round": k, "from": self.rounds[k].0, "to": self.rounds[k].1, "read": r.level.iter().flatten().count(), "used": r.used.len(), "dry": r.dry, "error": e.map(r2), "lake": lake, "hi": hi.as_ref().map(|h| h.0), "hi_by": hi.as_ref().map(|h| h.1.as_str()), "shore": over.len(), "over": wt::median(&over).map(r2) }))
            })
            .collect();
        let shallow = self.unit.iter().filter(|u| u.is_none()).count();
        let bytes: Vec<u8> = (0..self.at.ny).flat_map(|j| (0..self.at.nx).map(move |i| (i, j))).flat_map(|(i, j)| ground.z(i, j).to_le_bytes()).collect();
        json!({
            "ground": base64::engine::general_purpose::STANDARD.encode(bytes),
            "rounds": rounds, "of": self.rounds.len(), "least": wt::LEAST, "shallow": shallow, "wells": self.wells.len(),
            "lattice": { "x0": self.at.x0, "y0": self.at.y0, "cell": self.at.cell, "nx": self.at.nx, "ny": self.at.ny },
            "rule": format!("{shallow} of {} wells are shallow: the screen begins no more than {} ft below the water in it · of a nest, the shallowest with water in its screen", self.wells.len(), wt::DEEP_FT),
            "note": format!("kriged, one range for every round · drawn within the wells' hull and {} ft of it, fainter past {NEAR_FT} ft from a well · interpolated, planning-level", wt::MARGIN_FT),
        })
    }

    fn why(&self, o: &Out) -> String {
        match o {
            Out::NoScreen => "screen not recorded".into(),
            Out::Deep(d) => format!("deep: screen begins {d:.0} ft below its water"),
            Out::Sump => "water at the foot of the screen".into(),
            Out::Nested(j) => format!("{} beside it is shallower", self.ids[*j]),
            Out::Perched(j, d) => format!("perched: {d:.0} ft over {} beside it", self.ids[*j]),
        }
    }

    /// The surface of a round: the water's elevation at each node of the lattice and how strongly it is drawn there,
    /// both the south row first, little-endian and in base64.
    pub fn table_json(&self, k: usize, ground: &Surface) -> Result<Value, String> {
        if k >= self.rounds.len() {
            return Err("no such round".into());
        }
        let r = self.round(k);
        if r.used.len() < wt::LEAST {
            return Err(format!("{} shallow wells were read on that round: {} are needed", r.used.len(), wt::LEAST));
        }
        let at = self.at;
        if (ground.w, ground.h) != (at.nx, at.ny) {
            return Err("the ground is not on the wells' lattice".into());
        }
        let mut held = self.points(&r);
        let n = held.len();
        let alone = wt::leave_one_out(&held, n).ok_or("the levels have no surface")?;
        let mut waters: Vec<(&Water, f64, String)> = Vec::new();
        for w in &self.waters {
            if let Some((z, by)) = self.level(w, k) {
                let at = self.shore(w, z, &held[..n]);
                if !at.is_empty() {
                    held.extend(at);
                    waters.push((w, z, by));
                }
            }
        }
        let t = wt::surface(&held, n, at, wt::MARGIN_FT).ok_or("the levels have no surface")?;
        let loo = wt::leave_one_out(&held, n).ok_or("the levels have no surface")?;
        // open water is not a table: nothing is drawn under it
        let boxes: Vec<[f64; 4]> = self.open.iter().map(|o| o.1.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect();
        let (mut z, mut fade) = (t.z.clone(), vec![0u8; t.z.len()]);
        // what the water goes over on its way: the table, open water, or what is not mapped (the strip of shore the lidar
        // has no ground for is the table still)
        let mut what: Vec<Option<Option<usize>>> = t.inside.iter().map(|i| i.then_some(None)).collect();
        let (mut lo, mut hi, mut shown, mut wet) = (f64::MAX, f64::MIN, 0usize, 0usize);
        for j in 0..at.ny {
            for i in 0..at.nx {
                let q = j * at.nx + i;
                let g = ground.z(i, j);
                // water does not stand over the ground: where the levels say it would, it is at the ground
                let over = !g.is_nan() && z[q] > g;
                if over {
                    z[q] = g;
                }
                let (x, y) = (at.x0 + i as f64 * at.cell, at.y0 + j as f64 * at.cell);
                if let Some(o) = self.open.iter().zip(&boxes).position(|(o, b)| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3] && sbmm_kernels::point_in_poly(x, y, &o.1)) {
                    what[q] = Some(Some(o));
                    continue;
                }
                if !t.inside[q] || g.is_nan() {
                    continue;
                }
                let s = ((t.near[q] as f64 - NEAR_FT) / (FAR_FT - NEAR_FT)).clamp(0.0, 1.0);
                fade[q] = ((1.0 - (1.0 - FAINT) * s * s * (3.0 - 2.0 * s)) * 255.0).round() as u8;
                lo = lo.min(z[q] as f64);
                hi = hi.max(z[q] as f64);
                shown += 1;
                wet += over as usize;
            }
        }
        if shown == 0 {
            return Err("nowhere inside the wells has ground".into());
        }
        let e = wt::error(&loo).expect("there are wells");
        let mut worst: Vec<(usize, f64)> = r.used.iter().copied().zip(loo.iter().copied()).collect();
        worst.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let acre = at.cell * at.cell / 43560.0;
        let b64 = &base64::engine::general_purpose::STANDARD;
        let bytes: Vec<u8> = z.iter().flat_map(|v| v.to_le_bytes()).collect();
        // what it is, how much, and a word more where that is needed
        let mut rows: Vec<[String; 3]> = vec![
            ["Wells".into(), format!("{} of {} read", r.used.len(), r.level.iter().flatten().count()), format!("{} more were dry", r.dry)],
            ["Water stands".into(), format!("{} – {} ft", feet(lo, 1), feet(hi, 1)), String::new()],
            ["Error".into(), format!("±{:.1} ft", e[0]), format!("each well read off the others: half within that, nine in ten within {:.1} ft", e[1])],
            ["Read worst".into(), String::new(), worst.iter().take(3).map(|(i, d)| format!("{} {}{:.0} ft", self.ids[*i], if *d < 0.0 { "−" } else { "+" }, d.abs())).collect::<Vec<_>>().join(" · ")],
        ];
        for (w, z, by) in &waters {
            rows.push([w.name.clone(), format!("{} ft", feet(*z, 2)), format!("held to it · {by}")]);
        }
        let flow = self.flow(&Slope { z: &t.z, what: &what, at }, &fade, acre);
        let held_at = |name: &str| waters.iter().find(|w| w.0.name == name).map(|w| w.1);
        if let Some(s) = flow["lake_share"].as_f64().filter(|_| held_at(LAKE).is_some()) {
            rows.push(["Goes to Clear Lake".into(), format!("{:.0} %", s * 100.0), "of the table mapped, down its own slope".into()]);
        }
        // how the wells by the lake stand against it, each on this round
        let beside = held_at(LAKE).map_or_else(Vec::new, |lake| self.beside(&r, lake));
        if !beside.is_empty() {
            let over = beside.iter().filter(|b| b.1 > WITHIN_FT).count();
            let under = beside.iter().filter(|b| b.1 < -WITHIN_FT).count();
            rows.push(["Beside the lake".into(), format!("{over} of {} wells over it", beside.len()), if under == 0 { format!("the rest level with it, within {WITHIN_FT} ft") } else { format!("{under} under it, the rest within {WITHIN_FT} ft of it") }]);
        }
        if let (Some(hi), Some(lake)) = (held_at(HIGH), held_at(LAKE)) {
            let far = self.apart();
            rows.push(["Impoundment over lake".into(), format!("{:.1} ft", hi - lake), format!("{far:.0} ft apart at the nearest: {:.1} ft in 100", (hi - lake) / far * 100.0)]);
        }
        if wet > 0 {
            rows.push(["At the ground".into(), format!("{:.1} ac", wet as f64 * acre), "the levels would stand over it".into()]);
        }
        Ok(json!({
            "round": k, "from": self.rounds[k].0, "to": self.rounds[k].1,
            "used": r.used, "level": r.used.iter().map(|&i| r.level[i]).collect::<Vec<_>>(),
            "read": r.level.iter().flatten().count(), "dry": r.dry,
            "out": r.said.iter().enumerate().filter_map(|(i, s)| Some(json!([i, self.why(s.as_ref()?.as_ref()?)]))).collect::<Vec<_>>(),
            "loo": loo.iter().map(|e| r2(*e)).collect::<Vec<_>>(), "error": e.map(r2),
            // what the open water's level does for the wells about it
            "error_without": (!waters.is_empty()).then(|| wt::error(&alone)).flatten().map(|e| e.map(r2)),
            "held": waters.iter().map(|(w, z, by)| json!({ "name": w.name, "z": z, "by": by, "note": if by.starts_with(&w.by) { w.note.as_str() } else { "" } })).collect::<Vec<_>>(),
            "lo": r2(lo), "hi": r2(hi), "acres": (shown as f64 * acre * 10.0).round() / 10.0, "at_ground_ac": (wet as f64 * acre * 10.0).round() / 10.0,
            "rows": rows, "marks": self.marks(&z, &fade), "flow": flow,
            "beside": beside.iter().map(|b| json!([b.0, r2(b.1)])).collect::<Vec<_>>(),
            "z": b64.encode(bytes), "fade": b64.encode(&fade),
        }))
    }

    /// The wells of a round that are by the lake, and how far the water in each stands over it at that level, feet.
    fn beside(&self, r: &Round, lake: f64) -> Vec<(usize, f64)> {
        let Some(w) = self.waters.iter().find(|w| w.name == LAKE) else { return Vec::new() };
        r.used.iter().copied().filter(|&i| off_ring(&w.ring, self.wells[i].x, self.wells[i].y) <= BESIDE_FT).map(|i| (i, r.level[i].expect("a used well was read") - lake)).collect()
    }

    /// How near the impoundment comes to the lake, feet.
    fn apart(&self) -> f64 {
        let ring = |n: &str| self.waters.iter().find(|w| w.name == n).map_or(&[][..], |w| &w.ring[..]);
        ring(HIGH).iter().map(|p| off_ring(ring(LAKE), p[0], p[1])).fold(f64::INFINITY, f64::min)
    }

    /// Which way the water goes: the share of the table that goes to each water, and ways down it to be drawn — first from
    /// round the impoundment, then from as high as there is, as far apart as can be read — each `[x, y, elevation]` a cell
    /// apart, with where it ends.
    fn flow(&self, s: &Slope, fade: &[u8], acre: f64) -> Value {
        let at = s.at;
        let name = |e: End| match e {
            End::Open(k) => self.open[k].0.as_str(),
            End::Edge => "past the wells",
            End::Low => "a low in the table",
        };
        let ends = s.ends();
        let mut by: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut all = 0usize;
        for (e, f) in ends.iter().zip(fade) {
            if let (Some(e), true) = (e, *f > 0) {
                *by.entry(name(*e)).or_insert(0) += 1;
                all += 1;
            }
        }
        // round the impoundment: a little off its edge, does the water there leave it, and for where
        let mut seeds: Vec<([f64; 2], bool)> = Vec::new();
        let (mut out_of, mut into, mut to_lake) = (0, 0, 0);
        if let Some(w) = self.waters.iter().find(|w| w.name == HIGH && !w.ring.is_empty()) {
            let hi = self.open.iter().position(|o| o.0 == HIGH);
            for p in along(&w.ring, RIM_FT) {
                // (the first place off it, straight out, that is the table's)
                let Some(q) = (0..16).map(|k| { let a = k as f64 * std::f64::consts::TAU / 16.0; [p[0] + a.cos() * at.cell * 1.6, p[1] + a.sin() * at.cell * 1.6] }).filter(|q| s.here(q[0], q[1]) == Some(None)).max_by(|a, b| off_ring(&w.ring, a[0], a[1]).total_cmp(&off_ring(&w.ring, b[0], b[1]))) else { continue };
                let (_, e) = s.down(q);
                if hi.is_some_and(|k| e == End::Open(k)) {
                    into += 1;
                } else {
                    out_of += 1;
                    to_lake += (name(e) == LAKE) as usize;
                    seeds.push((q, true));
                }
            }
        }
        let mut high: Vec<usize> = (0..fade.len()).filter(|&k| fade[k] > 0 && (k % at.nx) % 3 == 0 && (k / at.nx) % 3 == 0).collect();
        high.sort_by(|a, b| s.z[*b].total_cmp(&s.z[*a]));
        seeds.extend(high.iter().map(|&k| ([at.x0 + (k % at.nx) as f64 * at.cell, at.y0 + (k / at.nx) as f64 * at.cell], false)));
        // what is drawn already, by the cells of a grid as wide as ways are kept apart
        let mut kept: std::collections::HashMap<(i64, i64), Vec<[f64; 2]>> = Default::default();
        let cell = |p: [f64; 2]| ((p[0] / APART_FT).floor() as i64, (p[1] / APART_FT).floor() as i64);
        let near = |kept: &std::collections::HashMap<(i64, i64), Vec<[f64; 2]>>, p: [f64; 2], d: f64| {
            let (i, j) = cell(p);
            (-1..=1).any(|a| (-1..=1).any(|b| kept.get(&(i + a, j + b)).is_some_and(|v| v.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < d))))
        };
        let mut ways: Vec<Value> = Vec::new();
        for (from, rim) in seeds {
            if near(&kept, from, if rim { APART_FT * 0.6 } else { APART_FT }) {
                continue;
            }
            let (pts, e) = s.down(from);
            // one that comes to another goes on as that one
            let stop = pts.iter().position(|p| near(&kept, [p[0], p[1]], JOIN_FT)).map_or(pts.len(), |k| k + 1);
            let mut line: Vec<[f64; 3]> = pts[..stop].iter().step_by(2).copied().collect();
            if stop % 2 == 0 {
                line.push(pts[stop - 1]);
            }
            let long: f64 = line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
            if long < APART_FT * 0.7 {
                continue;
            }
            for p in &line {
                kept.entry(cell([p[0], p[1]])).or_default().push([p[0], p[1]]);
            }
            ways.push(json!({ "to": name(e), "rim": rim, "p": line.iter().map(|p| [r1(p[0]), r1(p[1]), r2(p[2])]).collect::<Vec<_>>() }));
        }
        json!({
            "to": by.iter().map(|(n, c)| json!([n, (*c as f64 * acre * 10.0).round() / 10.0])).collect::<Vec<_>>(),
            "lake_share": (all > 0).then(|| by.get(LAKE).copied().unwrap_or(0) as f64 / all as f64),
            "rim": { "out": out_of, "in": into, "to_lake": to_lake },
            "ways": ways,
        })
    }

    /// Where the contours are named: on each that is a round number of feet, along its longest runs, away from the
    /// edges. `[x, y, level]`.
    fn marks(&self, z: &[f32], fade: &[u8]) -> Vec<[f64; 3]> {
        let at = self.at;
        let seen: Vec<f32> = z.iter().zip(fade).map(|(z, f)| if *f > 90 { *z } else { f32::NAN }).collect();
        let (lo, hi) = seen.iter().filter(|z| !z.is_nan()).fold((f32::MAX, f32::MIN), |(a, b), z| (a.min(*z), b.max(*z)));
        let mut out: Vec<[f64; 3]> = Vec::new();
        // every ten feet, and every two where the table is flat enough to have few of those
        let mut levels: Vec<f64> = Vec::new();
        let mut v = (lo as f64 / 2.0).ceil() * 2.0;
        while v <= hi as f64 {
            if v % 10.0 == 0.0 || v <= lo as f64 + 16.0 {
                levels.push(v);
            }
            v += 2.0;
        }
        for v in levels {
            let mut lines = sbmm_kernels::geom::march_one(&seen, at.nx, at.ny, at.cell, 0.0, 0.0, v, 2.0);
            let len = |l: &[[f64; 2]]| l.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>();
            lines.sort_by(|a, b| len(b).total_cmp(&len(a)));
            for l in lines.iter().take(3) {
                let all = len(l);
                if all < 400.0 {
                    continue;
                }
                let every = if all > 3000.0 { 3 } else { 1 };
                for k in 0..every {
                    let mut left = all * (2 * k + 1) as f64 / (2 * every) as f64;
                    for s in l.windows(2) {
                        let d = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                        if left <= d {
                            let t = left / d.max(1e-9);
                            let p = [at.x0 + s[0][0] + (s[1][0] - s[0][0]) * t, at.y0 + s[0][1] + (s[1][1] - s[0][1]) * t];
                            if out.iter().all(|o| (o[0] - p[0]).hypot(o[1] - p[1]) > 180.0) {
                                out.push([r2(p[0]), r2(p[1]), v]);
                            }
                            break;
                        }
                        left -= d;
                    }
                }
            }
        }
        out
    }
}

/// How far a place is from a ring, feet: from its edge, inside it or out.
fn off_ring(ring: &[[f64; 2]], x: f64, y: f64) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (x - a[0] - t * dx).hypot(y - a[1] - t * dy)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Places along a ring, so many feet apart.
fn along(ring: &[[f64; 2]], every: f64) -> Vec<[f64; 2]> {
    let (mut out, mut owed) = (Vec::new(), 0.0);
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut at = owed;
        while at < len {
            let t = at / len;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            at += every;
        }
        owed = at - len;
    }
    out
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// A number of feet as it is written: its thousands marked.
fn feet(v: f64, dp: usize) -> String {
    let s = format!("{v:.dp$}");
    let whole = s.find('.').unwrap_or(s.len());
    if whole > 3 { format!("{},{}", &s[..whole - 3], &s[whole - 3..]) } else { s }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
