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
use sbmm_kernels::watertable::{self as wt, Held, Lattice, Out, Well};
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
    gauge: Vec<(i64, f64)>,
    by: String,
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
                let gauge = w["levels"].as_array()?.iter().filter_map(|l| Some((l[0].as_i64()?, l[1].as_f64()?))).collect();
                let measured = if v["known"]["name"] == name.as_str() { measured.clone() } else { Vec::new() };
                (at.is_some() || !ring.is_empty()).then(|| Water { name, ring, at, gauge, by: w["by"].as_str().unwrap_or("").into(), note: w["note"].as_str().unwrap_or("").into(), measured })
            })
            .collect();
        Ok(Wells { ids, wells, levels, unit, rounds, at, open, waters })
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
        let near: Vec<f64> = w.gauge.iter().filter(|g| g.0 >= a - GAUGE_DAYS && g.0 <= b + GAUGE_DAYS).map(|g| g.1).collect();
        if let Some(z) = wt::median(&near) {
            return Some((hundredth(z), w.by.clone()));
        }
        let mid = (a + b) as f64 * 0.5;
        let between = |p: (i64, f64), q: (i64, f64)| p.1 + (q.1 - p.1) * (mid - p.0 as f64) / (q.0 - p.0) as f64;
        if let (Some(p), Some(q)) = (w.gauge.iter().rfind(|g| g.0 <= a), w.gauge.iter().find(|g| g.0 >= b)) {
            if q.0 > p.0 && q.0 - p.0 <= GAUGE_APART {
                return Some((hundredth(between(*p, *q)), format!("{}, between two readings", w.by)));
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
        let mut out = Vec::new();
        let mut owed = 0.0;
        for (i, a) in w.ring.iter().enumerate() {
            let b = w.ring[(i + 1) % w.ring.len()];
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let mut at = owed;
            while at < len {
                let t = at / len;
                let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                if wells.iter().any(|h| (h.x - x).hypot(h.y - y) <= SHORE_NEAR_FT) {
                    out.push(Held { x, y, z });
                }
                at += SHORE_FT;
            }
            owed = at - len;
        }
        out
    }

    /// The rounds that have the wells for a surface: which, when, how many wells were read and used, and the error. And
    /// the ground at the lattice's nodes, which is every round's: 32-bit floats, the south row first, in base64.
    pub fn rounds_json(&self, ground: &Surface) -> Value {
        let rounds: Vec<Value> = (0..self.rounds.len())
            .filter_map(|k| {
                let r = self.round(k);
                let e = (r.used.len() >= wt::LEAST).then(|| wt::leave_one_out(&self.points(&r), r.used.len()).and_then(|l| wt::error(&l)))??;
                Some(json!({ "round": k, "from": self.rounds[k].0, "to": self.rounds[k].1, "read": r.level.iter().flatten().count(), "used": r.used.len(), "dry": r.dry, "error": e.map(r2) }))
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
                if !t.inside[q] || g.is_nan() {
                    continue;
                }
                let (x, y) = (at.x0 + i as f64 * at.cell, at.y0 + j as f64 * at.cell);
                if self.open.iter().zip(&boxes).any(|(o, b)| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3] && sbmm_kernels::point_in_poly(x, y, &o.1)) {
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
            "rows": rows, "marks": self.marks(&z, &fade),
            "z": b64.encode(bytes), "fade": b64.encode(&fade),
        }))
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

/// A number of feet as it is written: its thousands marked.
fn feet(v: f64, dp: usize) -> String {
    let s = format!("{v:.dp$}");
    let whole = s.find('.').unwrap_or(s.len());
    if whole > 3 { format!("{},{}", &s[..whole - 3], &s[whole - 3..]) } else { s }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
