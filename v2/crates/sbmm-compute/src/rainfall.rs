//! The design storm, run (js/runoff.js `run`, `routeAll`, `routeOne`).
//!
//! Everything a storm is run over that does not change from storm to storm —
//! the drainage map's two label rasters, the land cover, the catchments with
//! their longest flow paths lifted onto the ground, the accumulation raster
//! TR-55's channel test reads, the routed ponds' stage tables — is a
//! [`Setup`]. The pack builder makes one from its own data, runs every storm
//! the current app's dialog offers through [`run`] and ships the answers
//! (`a/runoff`); it also ships the setup itself ([`SETUP`]), so the worker can
//! run a storm the pack did not bake ([`Ask`]) through exactly the same code.
//! The pack's `--verify` runs its five storms again from the shipped setup and
//! requires `a/runoff` back byte for byte: that is the proof the two are one.
//!
//! The kernels are the current app's; what is routed is not. The current app
//! hands a pond the ground that reaches it without pausing in ANY smaller
//! depression first, and passes a pond's outflow on only where its conduit ends
//! inside the next pond. On this site that lost Frog Pond's whole outflow (its
//! culvert ends some 190 ft short of Green Pond) and routed the impoundment on
//! 37.90 of the 84.14 acres that drain to it. Here a routed pond's own
//! catchment is all the ground whose water meets it before any other ROUTED
//! pond (`sbmm_kernels::drainage::Held`: the small depressions between are taken
//! as full), and what leaves a pond, by its conduit or over its rim, runs on down
//! the ground to the next routed pond it meets.

use sbmm_kernels::accum::LabelRaster;
use sbmm_kernels::hydraulics::manning_full;
use sbmm_kernels::runoff::{self, AccumRaster, CatchmentRunoff, CoverClass, CoverRaster, Distribution, RouteResult, RouteSpec, RunoffCatchment, RunoffJob, RunoffResult, StageRow, Storm};
use sbmm_kernels::{js_round, js_to_fixed};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The setup's chunk in the pack.
pub const SETUP: &str = "a/runoff_setup";
/// js/runoff.js `defaults`: the distribution the dialog opens on.
pub const DIST: &str = "IA";
/// The distribution made from the rainfall table itself: the storm of every duration nested inside the next, centred.
pub const NESTED: &str = "nested";
/// The distributions a storm's peak is compared under; the volume is the same under each.
const COMPARED: [&str; 3] = ["IA", "I", NESTED];
/// The nested storm's durations, hours: 5 minutes to 24 hours, as Atlas 14 gives them.
const NESTED_H: [f64; 10] = [5.0 / 60.0, 10.0 / 60.0, 0.25, 0.5, 1.0, 2.0, 3.0, 6.0, 12.0, 24.0];
/// What a conduit is sized with where nothing better is known of it: corrugated pipe (`hydraulics::pipe_n` of the
/// corrugated HDPE and the CMP the network names), and one foot in a hundred.
pub const ASSUMED_N: f64 = 0.024;
pub const ASSUMED_SLOPE: f64 = 0.01;
/// js/runoff.js `stormOf`: a custom storm reads the Rational intensity off the 25-year curve.
const CUSTOM_ARI: u32 = 25;
/// A series is shipped as at most this many points, each the greatest of the steps it stands for (so a peak is kept).
pub const SERIES_POINTS: usize = 360;

// ------------------------------------------------------------ what a storm is run over

/// One kind of cover, as `data/cover.json` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverKind {
    pub id: usize,
    pub key: String,
    pub cn_c: Option<f64>,
    pub cn_d: Option<f64>,
    pub hsg: Option<String>,
    pub c: Option<f64>,
    pub n_sheet: Option<f64>,
    pub paved: bool,
}

/// The land cover the curve numbers are read off: a class id a 2-ft cell, row-major, the SOUTH row first.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverGrid {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
    pub kinds: Vec<CoverKind>,
}

/// The drainage map's decimated label rasters: by outlet (`labels`) and by the routed pond the water meets first (`held`).
#[derive(Clone, Debug, PartialEq)]
pub struct Labels {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub labels: Vec<i32>,
    pub held: Vec<i32>,
}

/// The accumulation raster as the storm reads it (square feet a cell), on the cover's origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Accum {
    pub data: Vec<f32>,
    pub w: usize,
    pub h: usize,
    pub cell: f64,
}

/// `data/rainfall.json`, as far as a storm needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rainfall {
    /// `(hours, depths by return period)`, in the table's own order of durations.
    pub table: Vec<(f64, Vec<(u32, f64)>)>,
    /// The distributions by key (`IA`, `I`, `uniform`); one the table writes badly is left out.
    pub dists: Vec<(String, Distribution)>,
}

impl Rainfall {
    /// js/runoff.js `idfFor`: the return period's own depth-duration curve.
    pub fn idf(&self, ari: u32) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = self.table.iter().filter_map(|(h, d)| Some([*h, d.iter().find(|x| x.0 == ari)?.1])).collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]));
        out
    }

    /// js/runoff.js `depthFor`, where the table has the duration itself (every storm offered does: a depth is never made up between two rows here).
    pub fn depth(&self, ari: u32, hours: f64) -> Option<f64> {
        self.idf(ari).iter().find(|p| (p[0] - hours).abs() < 1e-9).map(|p| p[1])
    }

    pub fn dist(&self, key: &str) -> Option<&Distribution> {
        self.dists.iter().find(|d| d.0 == key).map(|d| &d.1)
    }

    /// The depth in any duration, off the return period's own curve: a straight
    /// line between its points in the logarithms (the kernel's own reading of the
    /// curve), carried on at either end. None with fewer than two points.
    pub fn depth_in(&self, ari: u32, hours: f64) -> Option<f64> {
        let c = self.idf(ari);
        if c.len() < 2 || !(hours > 0.0) {
            return None;
        }
        let k = c.iter().position(|p| hours <= p[0]).unwrap_or(c.len() - 1).max(1);
        let (a, b) = (c[k - 1], c[k]);
        let t = (hours / a[0]).ln() / (b[0] / a[0]).ln();
        Some(a[1] * (b[1] / a[1]).powf(t))
    }

    /// The nested storm: over any span centred on its middle falls exactly the
    /// depth the curve gives that duration, scaled so the whole storm is the depth
    /// asked for. The volume is any other distribution's; the peak is the
    /// curve's own five minutes.
    pub fn nested(&self, ari: u32, hours: f64) -> Option<Distribution> {
        let whole = self.depth_in(ari, hours)?;
        let mut half: Vec<(f64, f64)> = NESTED_H.iter().filter(|d| **d < hours - 1e-9).map(|&d| Some((d / 2.0, self.depth_in(ari, d)? / whole / 2.0))).collect::<Option<_>>()?;
        half.push((hours / 2.0, 0.5));
        let m = hours / 2.0;
        let (mut t_h, mut f) = (Vec::new(), Vec::new());
        for (h, x) in half.iter().rev() {
            t_h.push(m - h);
            f.push(0.5 - x);
        }
        for (h, x) in &half {
            t_h.push(m + h);
            f.push(0.5 + x);
        }
        Some(Distribution { t_h, f })
    }

    /// The shortest and the longest duration the table itself gives a return period.
    pub fn durations(&self, ari: u32) -> Option<[f64; 2]> {
        let c = self.idf(ari);
        Some([c.first()?[0], c.last()?[0]])
    }

    /// The return periods the table has a depth for.
    fn aris(&self) -> Vec<u32> {
        let mut out: Vec<u32> = self.table.iter().flat_map(|(_, d)| d.iter().map(|x| x.0)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// What is known of a pond's conduit, as far as a size needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe {
    /// Its size where it is recorded, and how many run side by side.
    pub size_in: Option<f64>,
    pub barrels: usize,
    /// Its material where it is recorded, and Manning's n for it (`ASSUMED_N` where it is not).
    pub material: Option<String>,
    pub n: f64,
    /// Its slope where the two ends have elevations of one kind, ft/ft, and whether both are surveyed.
    pub slope: Option<f64>,
    pub surveyed: bool,
}

/// A pond routed through its own stage table; its own catchment is `Setup::own` at the same place.
#[derive(Clone, Debug, PartialEq)]
pub struct Routed {
    /// EA's name for its water.
    pub name: String,
    pub stage: Vec<StageRow>,
    pub rim: f64,
    pub weir_len: f64,
    /// The level the water first leaves through a conduit, and the conduit's id.
    pub conduit: Option<(f64, String)>,
    /// That conduit as the network labels it (its id where the network has no such link).
    pub conduit_label: Option<String>,
    /// The routed pond the water its conduit lets out meets next, as a place in `routed`; and the one water over its rim meets.
    pub down: Option<usize>,
    pub rim_down: Option<usize>,
    /// Which class of "where the water goes" its water ends in, as a place in `Setup::goes_classes`.
    pub class: Option<usize>,
    pub pipe: Option<Pipe>,
}

/// Everything that does not change from storm to storm.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub labels: Labels,
    pub cover: CoverGrid,
    pub acc: Accum,
    pub rain: Rainfall,
    pub outlets: Vec<RunoffCatchment>,
    /// Each routed pond's own catchment, in the order of `routed`; and the ground whose water meets none of them, square feet.
    pub own: Vec<RunoffCatchment>,
    pub free_ft2: f64,
    pub routed: Vec<Routed>,
    /// Which class of "where the water goes" each outlet of the merged map is split over: `(label, [(class, share)])`.
    pub goes: Vec<(i64, Vec<(usize, f64)>)>,
    pub goes_ac: Vec<f64>,
    /// The classes of "where the water goes": `(class, name)`.
    pub goes_classes: Vec<(String, String)>,
    /// Each sink of the merged map by label, and its id as the app writes it (the first sink of a label wins, as a search would find it).
    pub ids: Vec<(i64, String)>,
}

// ------------------------------------------------------------ what is asked

/// The hydrologic soil group the curve numbers are read with (the dialog's "Soil group").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Soil {
    /// D for mine waste, C elsewhere: each class's own letter.
    Ruling,
    C,
    D,
}

/// A storm, and the dialog's assumptions it is run under.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: String,
    pub name: String,
    /// The return period whose depth-duration curve the Rational intensity is read off.
    pub ari: Option<u32>,
    pub hours: f64,
    pub p_in: f64,
    pub dist: String,
    pub soil: Soil,
    pub sheet_max_ft: f64,
    pub channel_start_ac: f64,
}

impl Ask {
    /// A storm the dialog offers, under the dialog's defaults.
    pub fn offered(id: String, name: String, ari: u32, hours: f64, p_in: f64) -> Ask {
        Ask { id, name, ari: Some(ari), hours, p_in, dist: DIST.into(), soil: Soil::Ruling, sheet_max_ft: 100.0, channel_start_ac: 5.0 }
    }

    /// The worker's job: `{"depth_in", "duration_h", "dist", "soil", "sheet_max_ft",
    /// "channel_start_ac", "ari", "id", "label"}`, every one but the depth with
    /// the dialog's default. What makes no storm is refused in words.
    pub fn from_json(j: &Value, rain: &Rainfall) -> Result<Ask, String> {
        let p_in = match j.get("depth_in") {
            None | Some(Value::Null) => return Err("a storm needs a depth of rain, in inches".into()),
            Some(v) => v.as_f64().ok_or("the depth of rain is not a number")?,
        };
        if !(p_in > 0.0 && p_in <= 40.0) {
            return Err(format!("a storm rains more than nothing and no more than 40 in: not {p_in} in"));
        }
        let hours = match j.get("duration_h") {
            None | Some(Value::Null) => 24.0,
            Some(v) => v.as_f64().ok_or("the storm's duration is not a number")?,
        };
        if !(hours >= 0.1 && hours <= 72.0) {
            return Err(format!("a storm lasts from a tenth of an hour to three days: not {hours} h"));
        }
        let dist = j.get("dist").and_then(|v| v.as_str()).unwrap_or(DIST).to_string();
        if dist != NESTED && rain.dist(&dist).is_none() {
            let keys: Vec<&str> = rain.dists.iter().map(|d| d.0.as_str()).collect();
            return Err(format!("no rainfall distribution {dist:?}: the table has {}", keys.join(", ")));
        }
        let soil = match j.get("soil").and_then(|v| v.as_str()) {
            None | Some("ruling") => Soil::Ruling,
            Some("C") => Soil::C,
            Some("D") => Soil::D,
            Some(other) => return Err(format!("the soil group is the ruling (D for mine waste, C elsewhere), C everywhere or D everywhere: not {other:?}")),
        };
        let num = |k: &str, def: f64, lo: f64, hi: f64, what: &str| -> Result<f64, String> {
            let v = match j.get(k) {
                None | Some(Value::Null) => def,
                Some(v) => v.as_f64().ok_or(format!("the {what} is not a number"))?,
            };
            if v > lo && v <= hi {
                Ok(v)
            } else {
                Err(format!("the {what} is more than {lo} and no more than {hi}: not {v}"))
            }
        };
        let sheet_max_ft = num("sheet_max_ft", 100.0, 0.0, 1000.0, "longest sheet flow, in feet,")?;
        let channel_start_ac = num("channel_start_ac", 5.0, 0.0, 1000.0, "area at which channel flow starts, in acres,")?;
        let ari = match j.get("ari") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_u64().and_then(|a| u32::try_from(a).ok()).ok_or("the return period is not a whole number of years")?),
        };
        let aris = rain.aris();
        if let Some(a) = ari.filter(|a| !aris.contains(a)) {
            let have: Vec<String> = aris.iter().map(|a| a.to_string()).collect();
            return Err(format!("the rainfall table has no {a}-year storm: it has {} years", have.join(", ")));
        }
        let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("custom").to_string();
        let name = j.get("label").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| format!("custom {p_in:.2} in in {hours:.2} h"));
        Ok(Ask { id, name, ari, hours, p_in, dist, soil, sheet_max_ft, channel_start_ac })
    }
}

// ------------------------------------------------------------ the runs

fn job<'a>(labels: LabelRaster<'a>, cats: Vec<RunoffCatchment>, set: &'a Setup, st: &Ask) -> RunoffJob<'a> {
    let c = &set.cover;
    let mut j = RunoffJob::new(labels);
    j.cover = Some(CoverRaster { data: &c.data, w: c.w, h: c.h, cell: c.cell, x0: c.x0, y0: c.y0 });
    j.accum = Some(AccumRaster { data: &set.acc.data, w: set.acc.w, h: set.acc.h, cell: set.acc.cell, x0: c.x0, y0: c.y0 });
    j.classes = c
        .kinds
        .iter()
        .map(|k| CoverClass { id: k.id, key: k.key.clone(), cn: Some(BTreeMap::from([("C".to_string(), k.cn_c), ("D".to_string(), k.cn_d)])), hsg: k.hsg.clone(), c: k.c, n_sheet: k.n_sheet, paved: k.paved })
        .collect();
    // js/runoff.js dialog: "C everywhere" / "D everywhere" gives every class that letter; the ruling leaves each its own
    if let Some(letter) = match st.soil { Soil::Ruling => None, Soil::C => Some("C"), Soil::D => Some("D") } {
        j.hsg_of = c.kinds.iter().map(|k| (k.id, letter.to_string())).collect();
    }
    j.catchments = cats;
    let dist = if st.dist == NESTED { set.rain.nested(st.ari.unwrap_or(CUSTOM_ARI), st.hours) } else { set.rain.dist(&st.dist).cloned() };
    j.storm = Storm { name: Some(st.name.clone()), p_in: st.p_in, duration_h: st.hours, dt_min: 6.0, dist, dist_name: Some(st.dist.clone()) };
    j.idf = set.rain.idf(st.ari.unwrap_or(CUSTOM_ARI));
    j.p2_24_in = set.rain.depth(2, 24.0).unwrap_or(f64::NAN);
    j.default_class = c.kinds.iter().find(|k| k.key == "grass").map_or(-1, |k| k.id as i64);
    j.sheet_max_ft = st.sheet_max_ft;
    j.channel_start_ac = st.channel_start_ac;
    j
}

/// A pond in a storm.
pub struct PondRan {
    /// Which, as a place in `Setup::routed`.
    pub k: usize,
    pub r: RouteResult,
    /// Its own catchment and what runs off it.
    pub own_ac: f64,
    pub own_acft: f64,
    /// What arrives from the routed ponds above it, and which those are.
    pub above_acft: f64,
    pub above: Vec<usize>,
    /// The most its conduit is asked to carry, and what leaves by it and over the rim.
    pub conduit_peak_cfs: f64,
}

/// One storm, run: the outlets, the ponds.
pub struct Ran {
    pub st: Ask,
    pub a: RunoffResult,
    pub ponds: Vec<PondRan>,
    /// The site's peak under each distribution of `COMPARED` there is: `(key, cfs, hour)`.
    pub peaks: Vec<(&'static str, f64, f64)>,
}

/// Head ponds first, every pond after all that send it water. Two ponds side
/// by side can each lie under the other's rim (Green Pond and Terminal Pond
/// do): then only the first way out of each counts, which is the conduit where
/// there is one — a conduit passes all that comes, so such a pond does not reach
/// its rim. A ring that is still left is broken where it is first met.
fn order(routed: &[Routed]) -> Vec<usize> {
    let first = |a: usize| if routed[a].conduit.is_some() { routed[a].down } else { routed[a].rim_down };
    let sends = |a: usize, b: usize| routed[a].down == Some(b) || routed[a].rim_down == Some(b);
    let mut out: Vec<usize> = Vec::new();
    while out.len() < routed.len() {
        let left: Vec<usize> = (0..routed.len()).filter(|k| !out.contains(k)).collect();
        let head = left.iter().find(|&&k| !left.iter().any(|&q| q != k && sends(q, k))).or_else(|| left.iter().find(|&&k| !left.iter().any(|&q| q != k && first(q) == Some(k))));
        out.push(*head.unwrap_or(&left[0]));
    }
    out
}

pub fn run(set: &Setup, st: &Ask) -> Ran {
    let r = &set.labels;
    let at = |data| LabelRaster { data, w: r.w, h: r.h, cell: r.cell, x0: r.x0, y0: r.y0 };
    let a = runoff::runoff(&job(at(&r.labels), set.outlets.clone(), set, st));
    let b = runoff::runoff(&job(at(&r.held), set.own.clone(), set, st));
    let of = |k: usize| -> Option<&CatchmentRunoff> { b.catchments.iter().find(|c| c.label == set.own[k].label) };
    let mut arrives: Vec<Vec<f64>> = vec![Vec::new(); set.routed.len()];
    let mut above: Vec<Vec<usize>> = vec![Vec::new(); set.routed.len()];
    let mut ponds = Vec::new();
    for k in order(&set.routed) {
        let p = &set.routed[k];
        let Some(c) = of(k) else { continue };
        let mut inflow = c.hydro.q.clone();
        if inflow.is_empty() {
            continue;
        }
        // every catchment of a run has one time step, so a series from above is added step for step
        let add = std::mem::take(&mut arrives[k]);
        inflow.resize(inflow.len().max(add.len()), 0.0);
        for (v, more) in inflow.iter_mut().zip(&add) {
            *v += more;
        }
        let spec = RouteSpec { name: p.name.clone(), stage: &p.stage, rim_level: Some(p.rim), weir_len: p.weir_len, conduit_level: p.conduit.as_ref().map(|c| c.0), conduit_id: p.conduit.as_ref().map(|c| c.1.clone()), inflow: &inflow, dt_min: c.hydro.dt_min };
        let Some(rr) = runoff::route_one(&spec) else { continue };
        // what leaves, at the end of each step, as the routing itself let it out: over the rim by the weir, and
        // through the conduit whatever arrives once the water stands at it
        let weir = |lv: f64| if lv > p.rim { runoff::WEIR_C * p.weir_len.max(1.0) * sbmm_kernels::geom::js_pow(lv - p.rim, 1.5) } else { 0.0 };
        let (mut over, mut through) = (vec![0.0; inflow.len()], vec![0.0; inflow.len()]);
        for (i, lv) in rr.series.iter().enumerate() {
            over[i + 1] = weir(*lv);
            through[i + 1] = if p.conduit.as_ref().is_some_and(|c| *lv >= c.0) { inflow[i + 1] } else { 0.0 };
        }
        for (to, q) in [(p.down, &through), (p.rim_down, &over)] {
            let Some(d) = to.filter(|_| q.iter().any(|v| *v > 0.0)) else { continue };
            if arrives[d].len() < q.len() {
                arrives[d].resize(q.len(), 0.0);
            }
            arrives[d].iter_mut().zip(q).for_each(|(v, more)| *v += more);
            if !above[d].contains(&k) {
                above[d].push(k);
            }
        }
        let dt = c.hydro.dt_min * 60.0;
        let above_acft = add.windows(2).map(|w| dt * (w[0] + w[1]) / 2.0).sum::<f64>() / 43560.0;
        let conduit_peak_cfs = through.iter().cloned().fold(0.0, f64::max);
        ponds.push(PondRan { k, r: rr, own_ac: c.area_ac, own_acft: c.volume_acft, above_acft, above: above[k].clone(), conduit_peak_cfs });
    }
    // the same rain falling otherwise in time: the volume is the same, the peak is not
    let peaks = COMPARED
        .iter()
        .filter(|d| **d != NESTED || set.rain.nested(st.ari.unwrap_or(CUSTOM_ARI), st.hours).is_some())
        .filter(|d| **d == NESTED || set.rain.dist(d).is_some())
        .map(|&d| {
            if d == st.dist {
                return (d, a.totals.q_peak_cfs, a.totals.t_peak_h);
            }
            let t = runoff::runoff(&job(at(&r.labels), set.outlets.clone(), set, &Ask { dist: d.into(), ..st.clone() })).totals;
            (d, t.q_peak_cfs, t.t_peak_h)
        })
        .collect();
    Ran { st: st.clone(), a, ponds, peaks }
}

/// The diameter that carries a flow running full, inches: `hydraulics::manning_full` the other way round.
pub fn full_diameter_in(q_cfs: f64, n: f64, slope: f64) -> f64 {
    // (a pipe's flow goes as its diameter to the eight thirds)
    manning_full(1.0, n, slope).map_or(f64::NAN, |(_, _, one)| 12.0 * (q_cfs / one).powf(3.0 / 8.0))
}

/// What a pond's conduit would have to be to carry what the routing passes
/// through it — "stays under its rim" rests on it — or none where it carries nothing.
fn needs(p: &Routed, peak_cfs: f64) -> Option<Value> {
    let pipe = p.pipe.as_ref().filter(|_| peak_cfs > 0.0)?;
    let known = pipe.slope.filter(|s| *s > 0.0);
    let slope = known.unwrap_or(ASSUMED_SLOPE);
    let each = peak_cfs / pipe.barrels.max(1) as f64;
    let d = full_diameter_in(each, pipe.n, slope);
    let of = match pipe.barrels {
        0 | 1 => String::new(),
        2 => "two of ".into(),
        b => format!("{b} of "),
    };
    let slope_said = match known {
        Some(s) if pipe.surveyed => format!("at {:.1} %", s * 100.0),
        Some(s) => format!("at {:.1} % off the lidar", s * 100.0),
        None => format!("at {:.0} % assumed (slope not known)", ASSUMED_SLOPE * 100.0),
    };
    let size = pipe.size_in.map_or("size not surveyed".to_string(), |s| format!("{}{s:.0} in there", of));
    Some(json!({
        "cfs": n(peak_cfs, 1), "in": n(d, 0), "slope_pct": n(slope * 100.0, 2), "slope_known": known.is_some(), "n": pipe.n, "size_in": pipe.size_in, "barrels": pipe.barrels,
        "said": format!("needs about {of}{d:.0} in {} (n {}) {slope_said}, {size}", pipe.material.as_deref().unwrap_or("corrugated"), pipe.n),
    }))
}

// ------------------------------------------------------------ what is shipped

pub fn n(v: f64, d: usize) -> Value {
    if v.is_finite() { json!(js_to_fixed(v, d)) } else { Value::Null }
}

/// A series at no more than `SERIES_POINTS` points: `(hours a point, the greatest of each point's steps)`.
pub fn thin(q: &[f64], dt_min: f64, places: usize) -> (f64, Vec<Value>) {
    let k = q.len().div_ceil(SERIES_POINTS).max(1);
    (dt_min * k as f64 / 60.0, q.chunks(k).map(|c| n(c.iter().cloned().fold(f64::NEG_INFINITY, f64::max), places)).collect())
}

fn catchment(c: &CatchmentRunoff, id: &str) -> Value {
    let (step_h, q) = thin(&c.hydro.q, c.hydro.dt_min, 1);
    json!({
        "id": id, "name": c.name, "kind": c.kind,
        "area_ac": n(c.area_ac, 2), "cn": n(c.cn, 1), "c": n(c.rational_c, 2), "q_in": n(c.q_in, 2), "volume_acft": n(c.volume_acft, 2),
        "tc_min": n(c.tc_min, 1), "path_ft": n(c.path_len_ft, 0),
        "tc": c.tc_segments.iter().map(|s| json!({ "kind": s.kind.as_str(), "length_ft": n(s.length_ft, 0), "slope_pct": n(s.slope_pct, 2), "t_min": n(s.t_min, 1), "cover": s.cover })).collect::<Vec<_>>(),
        "rational_cfs": c.q_rational_cfs.map(|v| n(v, 1)), "i_inhr": c.i_inhr.map(|v| n(v, 2)),
        "peak_cfs": n(c.q_peak_cfs, 1), "t_peak_h": n(c.t_peak_h, 2),
        "step_h": step_h, "q": q,
    })
}

/// How the storm's rain falls, as the runs took it: the share fallen at each of `RAIN_POINTS` even steps of its length.
const RAIN_POINTS: usize = 145;
fn rain_curve(set: &Setup, st: &Ask) -> Vec<Value> {
    let d = if st.dist == NESTED { set.rain.nested(st.ari.unwrap_or(CUSTOM_ARI), st.hours) } else { set.rain.dist(&st.dist).cloned() };
    let at = |u: f64| -> f64 {
        let Some(d) = d.as_ref().filter(|d| d.t_h.len() >= 2) else { return u };
        let (a, b) = (d.t_h[0], d.t_h[d.t_h.len() - 1]);
        let h = a + u * (b - a);
        let k = d.t_h.iter().position(|t| h <= *t).unwrap_or(d.t_h.len() - 1).max(1);
        d.f[k - 1] + (d.f[k] - d.f[k - 1]) * ((h - d.t_h[k - 1]) / (d.t_h[k] - d.t_h[k - 1]).max(1e-9)).clamp(0.0, 1.0)
    };
    (0..RAIN_POINTS).map(|i| n(at(i as f64 / (RAIN_POINTS - 1) as f64), 4)).collect()
}

/// One storm as `a/runoff` ships it (an entry of its `storms`), and as the worker's `storm` job answers.
pub fn storm_json(set: &Setup, ran: &Ran) -> Value {
    let a = &ran.a;
    let id_of = |label: i64| set.ids.iter().find(|s| s.0 == label).map(|s| s.1.clone()).unwrap_or_default();
    let site_q = a.totals.hydro.as_ref().map(|h| thin(&h.q, h.dt_min, 1));
    // the volume by where the water goes: each outlet's own runoff; where an outlet is two classes, split by what
    // runs off the ground of the ponds that end in each (the same runs the ponds are routed on, so the two tables
    // say one number for one water), and by area where a class has no pond of its own
    let mut vol = vec![0.0f64; set.goes_classes.len()];
    for c in &a.catchments {
        if let Some((_, parts)) = set.goes.iter().find(|g| g.0 == c.label) {
            let own = |k: usize| ran.ponds.iter().filter(|p| set.routed[p.k].class == Some(k)).map(|p| p.own_acft).sum::<f64>();
            let by_pond: Vec<f64> = parts.iter().map(|(k, _)| own(*k)).collect();
            let all: f64 = by_pond.iter().sum();
            for ((k, share), v) in parts.iter().zip(&by_pond) {
                vol[*k] += c.volume_acft * if parts.len() > 1 && by_pond.iter().all(|v| *v > 0.0) { v / all } else { *share };
            }
        }
    }
    json!({
        "id": ran.st.id, "name": ran.st.name, "ari": ran.st.ari, "hours": ran.st.hours, "p_in": ran.st.p_in, "rain": rain_curve(set, &ran.st),
        "site": {
            "area_ac": n(a.totals.area_ac, 2), "cn": n(a.totals.cn, 1), "volume_acft": n(a.totals.volume_acft, 2), "peak_cfs": n(a.totals.q_peak_cfs, 1), "t_peak_h": n(a.totals.t_peak_h, 2),
            "step_h": site_q.as_ref().map(|s| s.0), "q": site_q.map(|s| s.1),
        },
        "catchments": a.catchments.iter().map(|c| catchment(c, &id_of(c.label))).collect::<Vec<_>>(),
        "ponds": ran.ponds.iter().map(|q| {
            let (p, r) = (&set.routed[q.k], &q.r);
            let (step_h, level) = thin(&r.series, r.dt_min, 2);
            let name = |d: Option<usize>| d.map(|d| set.routed[d].name.clone());
            json!({
                "name": p.name, "catchment_ac": n(q.own_ac, 2), "own_acft": n(q.own_acft, 2), "above_acft": n(q.above_acft, 2), "above": q.above.iter().map(|a| set.routed[*a].name.clone()).collect::<Vec<_>>(),
                "inflow_acft": n(r.vol_in_acft, 2), "held_acft": n(r.d_storage_acft, 2), "out_acft": n(r.vol_out_acft, 2), "inflow_peak_cfs": n(r.inflow_peak_cfs, 1),
                "start_ft": n(r.stage0, 2), "peak_ft": n(r.peak_level, 2), "peak_t_h": n(r.peak_t_h, 2), "rise_ft": n(r.peak_level - r.stage0, 2),
                "rim_ft": n(p.rim, 2), "conduit_ft": p.conduit.as_ref().map(|c| n(c.0, 2)),
                "conduit": p.conduit_label, "conduit_id": p.conduit.as_ref().map(|c| c.1.clone()),
                "overtops": r.overtops, "through_conduit": r.through_conduit, "peak_out_cfs": n(r.peak_out_cfs, 1), "balance_pct": n(r.balance_pct, 3),
                "into": name(p.down), "rim_into": name(p.rim_down), "conduit_peak_cfs": n(q.conduit_peak_cfs, 1), "needs": needs(p, q.conduit_peak_cfs),
                "step_h": step_h, "level": level,
            })
        }).collect::<Vec<_>>(),
        "ponds_own_ac": n(set.own.iter().filter_map(|c| c.area_ft2).sum::<f64>() / 43560.0, 2), "ponds_free_ac": n(set.free_ft2 / 43560.0, 2),
        "peaks": ran.peaks.iter().map(|(d, q, t)| {
            let mut o = json!({ "dist": d, "peak_cfs": n(*q, 1), "t_peak_h": n(*t, 2) });
            // what of the table the nested storm stands on: its shortest and longest durations (the rest are read between and beyond them)
            if let Some(h) = set.rain.durations(ran.st.ari.unwrap_or(CUSTOM_ARI)).filter(|_| *d == NESTED) {
                o["table_h"] = json!(h);
            }
            o
        }).collect::<Vec<_>>(),
        "goes": set.goes_classes.iter().enumerate().map(|(k, c)| json!({ "class": c.0, "name": c.1, "acres": n(set.goes_ac[k], 2), "volume_acft": n(vol[k], 2) })).collect::<Vec<_>>(),
    })
}

// ------------------------------------------------------------ the setup as a chunk

/// `SBRS`, a version, the length of what follows once inflated, then one
/// deflated body of little-endian fields in the order `Setup::encode` writes
/// them. Numbers travel as their own bits (a JSON round trip of a float is
/// not promised to be exact without a feature the pack must not take on).
const MAGIC: &[u8; 4] = b"SBRS";
const VERSION: u32 = 2;

struct W(Vec<u8>);

impl W {
    fn u32(&mut self, v: usize) {
        self.0.extend_from_slice(&u32::try_from(v).expect("a count fits in 32 bits").to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn flag(&mut self, v: bool) {
        self.0.push(v as u8);
    }
    fn of64(&mut self, v: Option<f64>) {
        self.flag(v.is_some());
        if let Some(v) = v {
            self.f64(v);
        }
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn ostr(&mut self, s: Option<&str>) {
        self.flag(s.is_some());
        if let Some(s) = s {
            self.str(s);
        }
    }
    fn catchments(&mut self, cats: &[RunoffCatchment]) {
        self.u32(cats.len());
        for c in cats {
            self.i64(c.label);
            self.ostr(c.name.as_deref());
            self.ostr(c.kind.as_deref());
            self.of64(c.area_ft2);
            self.u32(c.path.len());
            for p in &c.path {
                p.iter().for_each(|v| self.f64(*v));
            }
        }
    }
}

struct Rd<'a>(&'a [u8]);

const SHORT: &str = "the design storm's setup ends early";

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err(SHORT.into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn flag(&mut self) -> Result<bool, String> {
        Ok(self.take(1)?[0] != 0)
    }
    fn of64(&mut self) -> Result<Option<f64>, String> {
        Ok(if self.flag()? { Some(self.f64()?) } else { None })
    }
    fn str(&mut self) -> Result<String, String> {
        let n = self.u32()?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "the design storm's setup holds a name that is not text".to_string())
    }
    fn ostr(&mut self) -> Result<Option<String>, String> {
        Ok(if self.flag()? { Some(self.str()?) } else { None })
    }
    /// A count of things each at least `each` bytes long: one that could not fit in what is left is a broken chunk, not an allocation.
    fn count(&mut self, each: usize) -> Result<usize, String> {
        let n = self.u32()?;
        if n.saturating_mul(each.max(1)) > self.0.len() {
            return Err(SHORT.into());
        }
        Ok(n)
    }
    fn catchments(&mut self) -> Result<Vec<RunoffCatchment>, String> {
        let n = self.count(8)?;
        (0..n)
            .map(|_| {
                let (label, name, kind, area_ft2) = (self.i64()?, self.ostr()?, self.ostr()?, self.of64()?);
                let np = self.count(24)?;
                let path = (0..np).map(|_| Ok([self.f64()?, self.f64()?, self.f64()?])).collect::<Result<_, String>>()?;
                Ok(RunoffCatchment { label, name, kind, area_ft2, path })
            })
            .collect()
    }
}

impl Setup {
    /// The accumulation cells a storm reads: the one under each vertex of
    /// each flow path (the kernel's `acc_at`, worked out the same way). Only
    /// those are shipped — the rest of the raster is never read, and a
    /// raster of floats is what would make the chunk heavy.
    fn acc_read(&self) -> Vec<usize> {
        let (a, c) = (&self.acc, &self.cover);
        let mut out: Vec<usize> = self
            .outlets
            .iter()
            .chain(&self.own)
            .flat_map(|k| k.path.iter())
            .filter_map(|p| {
                let ai = js_round((p[0] - c.x0) / a.cell);
                let aj = js_round((p[1] - c.y0) / a.cell);
                (ai >= 0.0 && aj >= 0.0 && ai < a.w as f64 && aj < a.h as f64).then(|| aj as usize * a.w + ai as usize)
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = W(Vec::new());
        let l = &self.labels;
        for v in [l.x0, l.y0, l.cell] {
            w.f64(v);
        }
        w.u32(l.w);
        w.u32(l.h);
        assert!(l.labels.len() == l.w * l.h && l.held.len() == l.w * l.h, "a label raster is its own size");
        for v in l.labels.iter().chain(&l.held) {
            w.0.extend_from_slice(&v.to_le_bytes());
        }
        let c = &self.cover;
        for v in [c.x0, c.y0, c.cell] {
            w.f64(v);
        }
        w.u32(c.w);
        w.u32(c.h);
        assert_eq!(c.data.len(), c.w * c.h, "the cover is its own size");
        w.0.extend_from_slice(&c.data);
        w.u32(c.kinds.len());
        for k in &c.kinds {
            w.u32(k.id);
            w.str(&k.key);
            w.of64(k.cn_c);
            w.of64(k.cn_d);
            w.ostr(k.hsg.as_deref());
            w.of64(k.c);
            w.of64(k.n_sheet);
            w.flag(k.paved);
        }
        let a = &self.acc;
        w.f64(a.cell);
        w.u32(a.w);
        w.u32(a.h);
        let read = self.acc_read();
        w.u32(read.len());
        for k in read {
            w.u32(k);
            w.0.extend_from_slice(&a.data[k].to_le_bytes());
        }
        w.u32(self.rain.table.len());
        for (h, d) in &self.rain.table {
            w.f64(*h);
            w.u32(d.len());
            for (ari, v) in d {
                w.u32(*ari as usize);
                w.f64(*v);
            }
        }
        w.u32(self.rain.dists.len());
        for (key, d) in &self.rain.dists {
            w.str(key);
            w.u32(d.t_h.len());
            d.t_h.iter().chain(&d.f).for_each(|v| w.f64(*v));
        }
        w.catchments(&self.outlets);
        w.catchments(&self.own);
        w.f64(self.free_ft2);
        w.u32(self.routed.len());
        for p in &self.routed {
            w.str(&p.name);
            w.u32(p.stage.len());
            for s in &p.stage {
                w.f64(s.level);
                w.f64(s.area_ft2);
                w.f64(s.storage_ft3);
            }
            w.f64(p.rim);
            w.f64(p.weir_len);
            w.of64(p.conduit.as_ref().map(|c| c.0));
            w.ostr(p.conduit.as_ref().map(|c| c.1.as_str()));
            w.ostr(p.conduit_label.as_deref());
            for d in [p.down, p.rim_down] {
                w.flag(d.is_some());
                w.u32(d.unwrap_or(0));
            }
            w.flag(p.class.is_some());
            w.u32(p.class.unwrap_or(0));
            w.flag(p.pipe.is_some());
            if let Some(q) = &p.pipe {
                w.of64(q.size_in);
                w.u32(q.barrels);
                w.ostr(q.material.as_deref());
                w.f64(q.n);
                w.of64(q.slope);
                w.flag(q.surveyed);
            }
        }
        w.u32(self.goes.len());
        for (label, parts) in &self.goes {
            w.i64(*label);
            w.u32(parts.len());
            for (k, share) in parts {
                w.u32(*k);
                w.f64(*share);
            }
        }
        w.u32(self.goes_classes.len());
        for ((class, name), ac) in self.goes_classes.iter().zip(&self.goes_ac) {
            w.str(class);
            w.str(name);
            w.f64(*ac);
        }
        w.u32(self.ids.len());
        for (label, id) in &self.ids {
            w.i64(*label);
            w.str(id);
        }
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(w.0.len() as u64).to_le_bytes());
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&w.0, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Setup, String> {
        if bytes.len() < 16 || &bytes[..4] != MAGIC {
            return Err("that is not the design storm's setup".into());
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != VERSION {
            return Err(format!("the design storm's setup is written in version {version}; this reads version {VERSION}"));
        }
        let raw_len = u64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize;
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[16..], raw_len).map_err(|_| "the design storm's setup does not inflate".to_string())?;
        let mut r = Rd(&raw);
        let (x0, y0, cell) = (r.f64()?, r.f64()?, r.f64()?);
        let (lw, lh) = (r.u32()?, r.u32()?);
        let cells = lw.checked_mul(lh).ok_or(SHORT)?;
        let ints = r.take(cells.checked_mul(8).ok_or(SHORT)?)?;
        let ints: Vec<i32> = ints.chunks_exact(4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).collect();
        let labels = Labels { x0, y0, cell, w: lw, h: lh, labels: ints[..cells].to_vec(), held: ints[cells..].to_vec() };
        let (x0, y0, cell) = (r.f64()?, r.f64()?, r.f64()?);
        let (w, h) = (r.u32()?, r.u32()?);
        let data = r.take(w.checked_mul(h).ok_or(SHORT)?)?.to_vec();
        let nk = r.count(20)?;
        let kinds = (0..nk)
            .map(|_| Ok(CoverKind { id: r.u32()?, key: r.str()?, cn_c: r.of64()?, cn_d: r.of64()?, hsg: r.ostr()?, c: r.of64()?, n_sheet: r.of64()?, paved: r.flag()? }))
            .collect::<Result<_, String>>()?;
        let cover = CoverGrid { x0, y0, cell, w, h, data, kinds };
        let (acell, aw, ah) = (r.f64()?, r.u32()?, r.u32()?);
        let mut acc = Accum { data: vec![0.0; aw.checked_mul(ah).ok_or(SHORT)?], w: aw, h: ah, cell: acell };
        for _ in 0..r.count(8)? {
            let k = r.u32()?;
            let v = f32::from_le_bytes(r.take(4)?.try_into().unwrap());
            *acc.data.get_mut(k).ok_or("the design storm's setup reads accumulation off its raster")? = v;
        }
        let nt = r.count(12)?;
        let table = (0..nt)
            .map(|_| {
                let hours = r.f64()?;
                let nd = r.count(12)?;
                Ok((hours, (0..nd).map(|_| Ok((r.u32()? as u32, r.f64()?))).collect::<Result<_, String>>()?))
            })
            .collect::<Result<_, String>>()?;
        let nd = r.count(8)?;
        let dists = (0..nd)
            .map(|_| {
                let key = r.str()?;
                let np = r.count(16)?;
                let t_h = (0..np).map(|_| r.f64()).collect::<Result<_, String>>()?;
                let f = (0..np).map(|_| r.f64()).collect::<Result<_, String>>()?;
                Ok((key, Distribution { t_h, f }))
            })
            .collect::<Result<_, String>>()?;
        let outlets = r.catchments()?;
        let own = r.catchments()?;
        let free_ft2 = r.f64()?;
        let nr = r.count(16)?;
        let routed = (0..nr)
            .map(|_| {
                let name = r.str()?;
                let ns = r.count(24)?;
                let stage = (0..ns).map(|_| Ok(StageRow { level: r.f64()?, area_ft2: r.f64()?, storage_ft3: r.f64()? })).collect::<Result<_, String>>()?;
                let (rim, weir_len) = (r.f64()?, r.f64()?);
                let (lv, id) = (r.of64()?, r.ostr()?);
                let conduit_label = r.ostr()?;
                let mut next = || -> Result<Option<usize>, String> {
                    let (has, d) = (r.flag()?, r.u32()?);
                    Ok(has.then_some(d))
                };
                let (down, rim_down, class) = (next()?, next()?, next()?);
                let pipe = if r.flag()? { Some(Pipe { size_in: r.of64()?, barrels: r.u32()?, material: r.ostr()?, n: r.f64()?, slope: r.of64()?, surveyed: r.flag()? }) } else { None };
                Ok(Routed { name, stage, rim, weir_len, conduit: lv.zip(id), conduit_label, down, rim_down, class, pipe })
            })
            .collect::<Result<Vec<Routed>, String>>()?;
        let ng = r.count(12)?;
        let goes = (0..ng)
            .map(|_| {
                let label = r.i64()?;
                let np = r.count(12)?;
                Ok((label, (0..np).map(|_| Ok((r.u32()?, r.f64()?))).collect::<Result<_, String>>()?))
            })
            .collect::<Result<_, String>>()?;
        let nc = r.count(16)?;
        let mut goes_classes = Vec::with_capacity(nc);
        let mut goes_ac = Vec::with_capacity(nc);
        for _ in 0..nc {
            goes_classes.push((r.str()?, r.str()?));
            goes_ac.push(r.f64()?);
        }
        let ni = r.count(12)?;
        let ids = (0..ni).map(|_| Ok((r.i64()?, r.str()?))).collect::<Result<_, String>>()?;
        if !r.0.is_empty() {
            return Err("the design storm's setup runs on past its end".into());
        }
        let set = Setup { labels, cover, acc, rain: Rainfall { table, dists }, outlets, own, free_ft2, routed, goes, goes_ac, goes_classes, ids };
        // what the runs index by must be there to index
        let fine = set.own.len() == set.routed.len()
            && set.routed.iter().all(|p| [p.down, p.rim_down].into_iter().flatten().all(|d| d < set.routed.len()))
            && set.routed.iter().all(|p| p.class.is_none_or(|c| c < set.goes_classes.len()))
            && set.goes.iter().flat_map(|g| &g.1).all(|(k, _)| *k < set.goes_classes.len());
        if !fine {
            return Err("the design storm's setup points past its own lists".into());
        }
        Ok(set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_is_thinned_by_its_greatest_so_a_peak_is_kept() {
        let q: Vec<f64> = (0..1000).map(|k| if k == 437 { 99.94 } else { (k % 7) as f64 }).collect();
        let (step_h, out) = thin(&q, 0.6, 1);
        // 1000 steps into 360 at most: 3 steps a point
        assert_eq!(out.len(), 334);
        assert!((step_h - 0.03).abs() < 1e-12);
        assert_eq!(out[437 / 3], json!(99.9));
        // a short series is itself
        let (h, same) = thin(&[1.0, 2.26, 3.0], 6.0, 1);
        assert_eq!((h, same), (0.1, vec![json!(1.0), json!(2.3), json!(3.0)]));
        // something that is not a number is nothing, not a number that is wrong
        assert_eq!(n(f64::NAN, 2), Value::Null);
    }

    #[test]
    fn a_nested_storm_drops_each_duration_s_own_depth_about_its_middle() {
        let r = Rainfall { table: vec![(1.0, vec![(25, 1.05)]), (24.0, vec![(25, 6.4), (50, 7.3)])], dists: Vec::new() };
        // on the table's own points, on the line between them in the logarithms, and carried on under the shortest
        assert_eq!((r.depth_in(25, 1.0), r.depth_in(25, 24.0).map(|v| js_to_fixed(v, 9))), (Some(1.05), Some(6.4)));
        let mid = r.depth_in(25, 24f64.sqrt()).unwrap();
        assert!((mid - (1.05f64 * 6.4).sqrt()).abs() < 1e-12, "half way in the logarithms: {mid}");
        let five = r.depth_in(25, 5.0 / 60.0).unwrap();
        assert!(five < 1.05 * 0.3 && five > 1.05 / 12.0, "{five}");
        // one point is no curve: no nested storm
        assert!(r.depth_in(50, 6.0).is_none() && r.nested(50, 24.0).is_none());
        let d = r.nested(25, 24.0).unwrap();
        assert!(d.f[0] == 0.0 && *d.f.last().unwrap() == 1.0 && d.t_h[0] == 0.0 && *d.t_h.last().unwrap() == 24.0 && d.t_h.windows(2).all(|w| w[1] > w[0]) && d.f.windows(2).all(|w| w[1] > w[0]));
        let at = |t: f64| { let k = d.t_h.iter().position(|x| *x >= t - 1e-12).unwrap().max(1); let u = (t - d.t_h[k - 1]) / (d.t_h[k] - d.t_h[k - 1]); d.f[k - 1] + u * (d.f[k] - d.f[k - 1]) };
        for h in NESTED_H {
            let fell = (at(12.0 + h / 2.0) - at(12.0 - h / 2.0)) * 6.4;
            assert!((fell - r.depth_in(25, h).unwrap()).abs() < 1e-9, "{h} h: {fell} in");
        }
    }

    #[test]
    fn a_pipe_sized_to_carry_a_flow_full_carries_it_full() {
        // 24 in at n 0.012 and half a foot in a hundred is 17.38 cfs (the current app's recorded capacity)
        assert!((full_diameter_in(17.38, 0.012, 0.005) - 24.0).abs() < 0.01, "{}", full_diameter_in(17.38, 0.012, 0.005));
        for (q, n, s) in [(5.0, 0.024, 0.01), (235.0, 0.024, 0.149), (90.0, 0.013, 0.002)] {
            let d = full_diameter_in(q, n, s);
            assert!((manning_full(d / 12.0, n, s).unwrap().2 / q - 1.0).abs() < 1e-9, "{q} cfs: {d} in");
        }
    }

    #[test]
    fn ponds_are_routed_head_first_and_two_under_each_other_s_rims_by_their_first_way_out() {
        let p = |conduit: bool, down: Option<usize>, rim_down: Option<usize>| Routed { name: String::new(), stage: Vec::new(), rim: 0.0, weir_len: 1.0, conduit: conduit.then(|| (0.0, "c".to_string())), conduit_label: None, down, rim_down, class: None, pipe: None };
        // 0 is under 2's culvert, 2 under 1's rim
        assert_eq!(order(&[p(false, None, None), p(false, None, Some(2)), p(true, Some(0), None)]), [1, 2, 0]);
        // Green Pond (0) drains by its outlet and would spill into Terminal Pond (1), whose only way out is its rim, into Green Pond
        assert_eq!(order(&[p(true, None, Some(1)), p(false, None, Some(0))]), [1, 0]);
        // a ring is broken, not gone round
        assert_eq!(order(&[p(false, None, Some(1)), p(false, None, Some(0))]).len(), 2);
    }

    #[test]
    fn a_broken_setup_is_refused_in_words_not_a_panic() {
        assert!(Setup::decode(b"nothing at all").is_err());
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&VERSION.to_le_bytes());
        b.extend_from_slice(&100u64.to_le_bytes());
        b.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&[1, 2, 3], 9));
        assert!(Setup::decode(&b).unwrap_err().contains("ends early"));
    }
}
