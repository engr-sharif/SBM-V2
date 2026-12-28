//! The analyses, hosted.
//!
//! An analysis is a JOB: something asked of the survey's own nodes that may
//! take a second and must not hold a frame up. Jobs run here, in a worker.
//! The worker has no terrain of its own to begin with and nothing to fetch
//! with over `file://`, so a job is run in STEPS: each step goes as far as the
//! tiles in hand allow, and says either what files it still needs — the page
//! fetches them and hands them over — or that it is done. A step never waits;
//! everything that waits is the page's.
//!
//! [`Host`] is plain Rust and is tested natively against the real pack. The
//! wasm face at the bottom is a few lines over it.

pub mod against;
mod area;
pub mod capfill;
pub mod contour;
pub mod discharge;
pub mod drainmap;
pub mod earth;
pub mod gwater;
pub mod shape;
pub mod stands;
pub mod storm;
pub mod tem;

// ---- the design storm, any storm (rainfall.rs): its module, its job and its step
pub mod rainfall;

use sbmm_core::pack::Manifest;
use sbmm_core::surface::{Listed, Surface, INDEX};
use sbmm_core::survey::{Survey, Window};
use sbmm_core::work::coord_text;
use sbmm_kernels::job::{build_volume_job_whole, BaseMode};
use sbmm_kernels::network::Network;
use sbmm_kernels::overtop::{self, AnalyseOptions, Analysis, OvertopReason, Seed, SurveyFacts};
use sbmm_kernels::trace::{Trace, TraceOptions, Tracer, HALF_COARSE, HALF_FINE};
use sbmm_kernels::Grid;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// The manifest's height layer that holds the survey.
const SURVEY: &str = "h";

/// What a step answers.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// These files of the pack are needed before the job can go on.
    Need(Vec<String>),
    /// There is more to do: step again (a long job gives way between its parts).
    More,
    Done(Value),
    Fail(String),
}

impl Step {
    pub fn to_json(&self) -> String {
        match self {
            Step::Need(files) => json!({ "state": "need", "files": files }),
            Step::More => json!({ "state": "more" }),
            Step::Done(result) => json!({ "state": "done", "result": result }),
            Step::Fail(why) => json!({ "state": "fail", "why": why }),
        }
        .to_string()
    }
}

/// A job in hand.
enum Job {
    /// The survey's elevation at a point.
    Elev { x: f64, y: f64 },
    /// Where a raindrop set down at a point goes: the kernel chained window by
    /// window, through the storm drains if they are taken to work. `broken`
    /// names conduits taken not to. The trace is begun once the network is here.
    /// `block` is a body of water the run is not to fall back into (a what-if
    /// from its rim).
    Drop { x: f64, y: f64, storm: bool, broken: Vec<String>, block: Option<Vec<[f64; 2]>>, tracer: Option<Box<Tracer>> },
    /// The ground standing above (fill) and lying below (cut) the surface
    /// stretched across an area's own edge: the memo method of the current app
    /// — or against one of its other three bases (`base`), or against a surface
    /// or a pad asked for by name (`against`, with the base `design`). `range`
    /// adds the volume by each of the five bases the current app's range runs;
    /// `map` the ground less the base, cell by cell, as a grid the engine can draw.
    Volume { ring: Vec<[f64; 2]>, base: VolBase, against: Option<Box<against::Against>>, range: bool, map: bool },
    /// What it takes for a body of water to overtop: from its flat return on the
    /// lidar up, the first way out the rising water finds (a conduit, then the
    /// rim), with the area and the storage at each level. `ring` is the water's
    /// outline. One window of ground an attempt; an answer that the water ran
    /// to the window's edge asks for a wider one.
    Overtop { ring: Vec<[f64; 2]>, storm: bool, broken: Vec<String>, pad: f64, attempt: usize },
    /// A slice through the TEM model: the soundings gridded (`how`), read at a
    /// depth below ground or at an elevation. The grid is kept, so a slice
    /// elsewhere through the same grid costs only the reading.
    Tem { how: tem::How, at: tem::At, blend: bool },
    /// A map derived from the same gridded model: an interval of it reduced to
    /// one value a node, or the top of its conductor.
    TemMap { how: tem::How, map: tem::Map, blend: bool },
    /// The same gridded model as a block, slice under slice, for the engine to
    /// show where the ground is cut open.
    TemVolume { how: tem::How, blend: bool, layers: usize },
    /// The base of waste: the borings' logged contacts kriged over the survey,
    /// the TEM as a drift where it earns its place.
    TemWaste { how: tem::How, method: sbmm_kernels::temwaste::WasteMethod, targets: usize, show: tem::WasteShow },
    /// The conductive zones of a band of elevations under the impoundment's
    /// water, and the least-resistive way from it to the lake.
    TemSeep { how: tem::How, top: f64, bot: f64, thr: f64 },
    /// The model against the 2025 borings: read down each hole inside the
    /// survey through its logged classes, and the resistivity that best tells
    /// waste from native.
    TemCal { how: tem::How, blend: bool },
    /// What the model says down one point of the ground, beside what was measured nearest it.
    TemProbe { how: tem::How, x: f64, y: f64, at: tem::At, blend: bool },
    /// A shape read off the ground at a click: a pile's edge, a contour, a toe.
    Boundary { how: shape::How, x: f64, y: f64 },
    /// The ground that drains through a point.
    Catchment { x: f64, y: f64 },
    /// A graded pad on an area: its cut and fill, and where its slopes meet the ground.
    Pad { ask: earth::PadAsk, solved: Option<(f64, u32)>, out: Option<f64> },
    /// Cross-sections along a line, and what is drawn under the ground in them.
    Sections { align: Vec<[f64; 2]>, interval: f64, width: f64, under: earth::Under },
    /// What each storm conduit can carry flowing full, or what is not yet
    /// surveyed that would say; `broken` names conduits taken not to work.
    Pipes { broken: Vec<String> },
    /// The whole gridded TEM model, for a file that carries all of it.
    TemGrid { how: tem::How },
    /// The drainage map again, for the storm network in another state than the
    /// pack's (every drain working): the drains switched off (`storm` false),
    /// or the conduits `broken` names taken not to work. The whole site grid,
    /// at `cell` feet (2, or 4: every other node, as a phone asks for it); the
    /// kernel run twice, as the pack runs it (outfalls merged, then not), and
    /// the step gives way after the grid and after the first run.
    Drainage { storm: bool, broken: Vec<String>, cell: u32, grid: Option<Box<Grid>>, merged: Option<Box<drainmap::Run>> },
    /// The design storm: any depth and duration, under the dialog's assumptions,
    /// over the setup the pack ships. The request is kept as asked and read
    /// once the rainfall table is here, so what makes no storm is a `Fail`.
    Storm { ask: Value },
    /// The canopy stands inside an area: every patch of canopy at or above a
    /// height, larger than an area, traced. `ring` is the area's outline as
    /// given; a ring that is not one is refused when the job is stepped.
    Stands { ring: Vec<[f64; 2]> },
    /// Where a body of water's first discharge goes: down the conduit chain from
    /// the conduit named, every parallel barrel beside it, and on from where
    /// the pipes let it out (discharge.rs).
    Discharge(Box<discharge::Ask>),
    /// The water table (gwater.rs): the rounds that have the wells for one, or the surface of one of them.
    /// `read`: levels of the impoundment read since, `[day, elevation]`, that the pack has not.
    Water { round: Option<usize>, read: Vec<(i64, f64)> },
    /// Contours at an interval over a box or an area of one's own (contour.rs).
    Contours(contour::Ask),
    /// The fill between a cap's surface and the ground (capfill.rs).
    CapFill(Box<capfill::Ask>),
}

/// Feet of ground kept round a footprint, for the kernels' own reach.
const AROUND: f64 = 24.0;
/// A footprint of more nodes than this is not worked out here.
const MOST_NODES: f64 = 40.0e6;

/// Two significant figures, as a volume is reported: a planning-level number.
pub fn two_figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let mag = 10f64.powf(v.abs().log10().floor() - 1.0);
    let r = (v / mag).round() * mag;
    let s = coord_text(r.abs());
    if r < 0.0 {
        format!("-{s}")
    } else {
        s
    }
}

/// A number with its thousands marked and `places` decimals: `1,341.55`.
fn fixed(v: f64, places: usize) -> String {
    let s = format!("{:.*}", places, v.abs());
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let whole = coord_text(whole.parse::<f64>().unwrap_or(0.0));
    format!("{}{whole}{}{frac}", if v < 0.0 { "-" } else { "" }, if places > 0 { "." } else { "" })
}

/// An overtopping analysis as the page takes it: the levels in the order the
/// rising water meets them, each a row of the card; the stage table with the
/// water's outline at every level, for the view to draw; and where each way
/// out is. Outlines are kept to a hundredth of a foot.
fn overtop_json(a: &Analysis, net: Option<&Network>, facts: Option<&SurveyFacts>, grid: &str, broken: &[usize]) -> Value {
    let r = &a.result;
    let acft = |ft3: f64| ft3 / 43560.0;
    // the storage and the area at a level, from the stage table's own row for it
    let at = |level: f64| r.stage.iter().find(|s| (s.level - level).abs() < 1e-6);
    let said = |level: f64| match at(level) {
        Some(s) => format!("{} ft · +{} ft · {} ac-ft", fixed(level, 2), fixed(level - r.z0, 2), fixed(acft(s.storage_ft3), 1)),
        None => format!("{} ft · +{} ft", fixed(level, 2), fixed(level - r.z0, 2)),
    };
    let label = |id: &str| net.and_then(|n| n.links.iter().find(|l| l.id == id)).map(|l| l.label.clone()).unwrap_or_else(|| storm::said(id));
    let mut rows: Vec<[String; 2]> = Vec::new();
    rows.push(["Water level".into(), match (facts.and_then(|f| f.water_level), r.z0_lidar) {
        (Some(_), Some(l)) => format!("{} ft · surveyed Aug 2026 (lidar {})", fixed(r.z0, 2), fixed(l, 2)),
        _ => format!("{} ft · the lidar's flat return", fixed(r.z0, 2)),
    }]);
    // what the rising water meets, lowest first: the conduit (the surveyed pipes, where the survey
    // has them), the sandbag crest, the rim
    let rim = r.primary.as_ref().map(|p| p.level);
    let mut marks: Vec<Value> = Vec::new();
    // where the water leaves through parallel barrels, all of them are the one first discharge, and the card says how many
    let side: Vec<String> = r
        .conduit_spill
        .as_ref()
        .and_then(|c| net.and_then(|n| Some((n, n.links.iter().position(|l| l.id == c.id)?))))
        .map(|(n, k)| discharge::barrels(n, k, &|q| n.links[q].broken || broken.contains(&q)).into_iter().map(|q| n.links[q].id.clone()).collect())
        .unwrap_or_default();
    let through = |id: &str| match net.and_then(|n| n.links.iter().position(|l| l.id == id).map(|k| (n, k))) {
        Some((n, k)) if !side.is_empty() && r.conduit_spill.as_ref().is_some_and(|c| c.id == id) => format!("the {}", discharge::barrel_words(n, k, side.len() + 1)),
        _ => label(id),
    };
    if let Some(c) = &r.conduit_spill {
        let through = through(&c.id);
        rows.push(["First discharge".into(), format!("{} · through {through}", said(c.stage_level))]);
        marks.push(json!({ "kind": "conduit", "level": c.stage_level, "x": r2(c.x), "y": r2(c.y), "name": label(&c.id), "id": c.id, "outlet": [r2(c.outlet[0]), r2(c.outlet[1])], "barrels": side.len() + 1, "parallel": side, "through": through }));
    } else if let Some(p) = facts.and_then(|f| f.pipe_invert) {
        rows.push(["Surveyed pipe inverts".into(), said(p)]);
    }
    if let Some(w) = facts.and_then(|f| f.wall_crest) {
        rows.push(["Sandbag crest".into(), said(w)]);
    }
    if let Some(p) = &r.primary {
        let below = r.conduit_spill.as_ref().filter(|c| c.stage_level < p.level);
        // the rim's level is between two rows of the table: its storage is the analysis's own
        let rim = format!("{} ft · +{} ft · {} ac-ft", fixed(p.level, 2), fixed(p.level - r.z0, 2), fixed(acft(r.storage_ft3), 1));
        rows.push(["Rim spill".into(), match below {
            Some(c) => format!("{rim} · {} ft above {}", fixed(p.level - c.stage_level, 2), through(&c.id)),
            None => rim,
        }]);
        marks.push(json!({ "kind": "rim", "level": p.level, "x": r2(p.x), "y": r2(p.y), "name": "rim spill" }));
    }
    for c in r.clusters.iter().filter(|c| c.rank > 1) {
        marks.push(json!({ "kind": "low", "level": c.level, "x": r2(c.x), "y": r2(c.y), "name": format!("rim low {}", c.rank), "above_ft": c.above_ft }));
    }
    rows.push(["Water surface at the rim".into(), format!("{} ac", fixed(r.area_ft2 / 43560.0, 1))]);
    let stage: Vec<Value> = r
        .stage
        .iter()
        .map(|s| {
            let rings: Vec<Vec<[f64; 2]>> = s.rings.iter().map(|ring| ring.iter().map(|p| [r2(p[0]), r2(p[1])]).collect()).collect();
            json!({ "level": s.level, "area_ft2": s.area_ft2, "storage_ft3": s.storage_ft3, "extra": s.extra, "via": s.via.as_deref().map(through), "rings": rings })
        })
        .collect();
    // the levels the survey measured, for the chart to mark: the pipe inverts and the sandbag crest
    let levels: Vec<Value> = [(facts.and_then(|f| f.pipe_invert), "pipe inverts"), (facts.and_then(|f| f.wall_crest), "sandbag crest")]
        .into_iter()
        .filter_map(|(v, name)| v.map(|v| json!({ "level": v, "name": name })))
        .collect();
    let lidar = format!("{} lidar (Jan 2024)", if r.cell <= 1.0 { "1-ft" } else { "2-ft" });
    let note = match facts {
        Some(_) => format!("{lidar} · water level, pipe inverts and sandbag crest from the Aug 2026 survey · static, no inflow · planning-level"),
        None => format!("{lidar} · static, no inflow · planning-level"),
    };
    json!({
        "rows": rows, "note": note, "marks": marks, "stage": stage, "band": rim_band(r), "levels": levels,
        "z0": r.z0, "z0_lidar": r.z0_lidar, "surveyed": facts.is_some(),
        "rim": rim, "conduit": r.conduit_spill.as_ref().map(|c| json!({ "id": c.id, "level": c.level, "stage_level": c.stage_level })),
        "freeboard_ft": r.freeboard_ft, "freeboard_conduit_ft": r.freeboard_conduit_ft,
        "area_ft2": r.area_ft2, "storage_ft3": r.storage_ft3,
        "cell": r.cell, "grid": grid, "pad": a.pad, "attempts": a.attempts,
    })
}

/// The rim band as a grid the engine can be handed (`put_grid`): how far above
/// the rim's low point each flooded cell near it is — where the water gets
/// out first is the red end — as steps of a scale from 0 to the band's own
/// range, cut down to the cells that hold a value. The exact spill cells are
/// 0: the low point itself. `{"values": catalog::Values, "grid": base64 of
/// Values::encode}`, or null when the analysis found no band.
fn rim_band(r: &overtop::OvertopResult) -> Value {
    use base64::Engine as _;
    use sbmm_core::catalog::{Stop, Values};
    let Some(b) = r.band.as_ref() else { return Value::Null };
    let mut v = b.v.clone();
    if let Some(s) = r.spill_mask.as_ref().filter(|s| (s.nx, s.ny) == (b.nx, b.ny)) {
        for (k, on) in s.v.iter().enumerate() {
            if *on != 0 {
                v[k] = 0.0;
            }
        }
    }
    // the cells that hold a value: the band is a ribbon round the shore, and most of its window is empty
    let (mut i0, mut j0, mut i1, mut j1) = (b.nx, b.ny, 0usize, 0usize);
    for j in 0..b.ny {
        for i in 0..b.nx {
            if !v[j * b.nx + i].is_nan() {
                (i0, j0, i1, j1) = (i0.min(i), j0.min(j), i1.max(i), j1.max(j));
            }
        }
    }
    if i1 < i0 {
        return Value::Null;
    }
    let (w, h) = (i1 - i0 + 1, j1 - j0 + 1);
    let top = v.iter().cloned().filter(|x| !x.is_nan()).fold(0.0f32, f32::max).max(BAND_STOPS[BAND_STOPS.len() - 1].0 as f32) as f64;
    // js/water.js `BAND_STOPS` and `paintBand`: red at the low point and laid on strongly, fading to almost nothing at the top of the band
    let stops = BAND_STOPS.iter().map(|(at, c)| Stop { at: *at, color: format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], (255.0 * (0.92 + (0.10 - 0.92) * (at / top).clamp(0.0, 1.0))).round() as u8) }).collect();
    let values = Values {
        chunk: String::new(),
        rect: [b.bx0 + i0 as f64 * b.cell, b.by0 + j0 as f64 * b.cell, b.bx0 + (i1 + 1) as f64 * b.cell, b.by0 + (j1 + 1) as f64 * b.cell],
        size: [w as u32, h as u32],
        lo: 0.0,
        hi: top,
        log: false,
        unit: "ft above the rim's low point".into(),
        stops,
        names: Vec::new(),
        least: true,
    };
    // the band's rows run south to north; a grid's first row is its north one
    let mut steps = Vec::with_capacity(w * h);
    for j in (j0..=j1).rev() {
        for i in i0..=i1 {
            steps.push(values.step_of(v[j * b.nx + i] as f64));
        }
    }
    json!({ "values": values, "grid": base64::engine::general_purpose::STANDARD.encode(values.encode(&steps)) })
}

/// The base an area's volume is taken against: js/tools.js's four terrain
/// bases, and its fifth, a design (against.rs). A fixed base without its
/// elevation is refused when the job is stepped.
#[derive(Clone, Copy, Debug)]
enum VolBase {
    Tin,
    Plane,
    Lowest,
    Fixed(Option<f64>),
    Design,
}

impl VolBase {
    fn name(&self) -> &'static str {
        match self {
            VolBase::Tin => "tin",
            VolBase::Plane => "plane",
            VolBase::Lowest => "lowest",
            VolBase::Fixed(_) => "fixed",
            VolBase::Design => "design",
        }
    }
    /// js/tools.js `baseLabel`, word for word: what the card names the base.
    fn label(&self, z: Option<f64>) -> String {
        let z = z.map(ft1).unwrap_or_default();
        match self {
            VolBase::Tin => "perimeter TIN (memo method)".into(),
            VolBase::Plane => "best-fit plane".into(),
            VolBase::Lowest => format!("lowest rim ({z} ft)"),
            VolBase::Fixed(_) => format!("fixed {z} ft"),
            // (a design is named by what it is: `against::What`)
            VolBase::Design => "design surface".into(),
        }
    }
}

/// An elevation as the card says it: to a tenth of a foot, with separators.
fn ft1(v: f64) -> String {
    let s = format!("{:.1}", v.abs());
    let (whole, tenth) = s.split_once('.').unwrap_or((&s, "0"));
    let sep = coord_text(whole.parse::<f64>().unwrap_or(0.0));
    format!("{}{sep}.{tenth}", if v < 0.0 && s != "0.0" { "-" } else { "" })
}

/// js/tools.js `RANGE_METHODS`: the five bases its "range" runs the same
/// footprint against, the memo's perimeter TIN first and taken as best.
/// `perimMul` is how far apart the perimeter is sampled, in steps: ½ is twice as dense.
const RANGE_METHODS: [(&str, BaseMode, f64, bool); 5] = [
    ("perimeter TIN (memo method)", BaseMode::Tin, 1.0, true),
    ("perimeter TIN, 2× perimeter density", BaseMode::Tin, 0.5, false),
    ("perimeter TIN, ½× perimeter density", BaseMode::Tin, 2.0, false),
    ("best-fit plane", BaseMode::Plane, 1.0, false),
    ("lowest rim point", BaseMode::Lowest, 1.0, false),
];

/// js/tools.js `volumeRange`: the volume ABOVE each base (the low and high
/// bracket the modelling choice, not survey error); a base that cannot be
/// built, or integrates nothing, is left out, as there.
fn volume_bases(stack: &[Grid], ring: &[[f64; 2]]) -> Value {
    let mut methods = Vec::new();
    for (label, mode, mul, best) in RANGE_METHODS {
        let Some(b) = build_volume_job_whole(stack, ring, mode, mul) else { continue };
        let r = sbmm_kernels::volume::volume(&b.job);
        let (fill, cut) = (r.fill / 27.0, r.cut / 27.0);
        if fill.is_finite() {
            methods.push(json!({ "label": label, "best": best, "fill_yd3": fill, "cut_yd3": cut, "net_yd3": fill - cut }));
        }
    }
    let fills: Vec<f64> = methods.iter().filter_map(|m| m["fill_yd3"].as_f64()).collect();
    if fills.is_empty() {
        return Value::Null;
    }
    let (lo, hi) = fills.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    let best = methods.iter().find(|m| m["best"] == true).unwrap_or(&methods[0])["fill_yd3"].as_f64().unwrap_or(lo);
    json!({
        "said": format!("{} base surfaces", methods.len()),
        "row": ["Across them", format!("{} – {} cu yd · best {}", two_figures(lo), two_figures(hi), two_figures(best))],
        "rows": methods.iter().map(|m| json!([m["label"], format!("{} cu yd", two_figures(m["fill_yd3"].as_f64().unwrap_or(0.0)))])).collect::<Vec<_>>(),
        "low_yd3": lo, "best_yd3": best, "high_yd3": hi, "methods": methods,
        "note": "cu yd above the base · low and high bracket the modelling choice, not survey error",
    })
}

/// How far the edge is moved, feet: a toe picked off a photograph or a slope is good to a foot or a few.
const EDGE_MOVES: [f64; 4] = [-3.0, -1.0, 1.0, 3.0];
/// The lidar's own height over an area, feet, either way.
const LIDAR_FT: f64 = 0.1;

/// A ring with its edge moved out `d` feet (in, for less than nothing): the
/// line that far from its edge, traced off the distance itself, so a corner is
/// rounded and a narrow place closes up rather than crossing over. More than
/// one ring where it comes apart; none where nothing is left.
fn moved_edge(ring: &[[f64; 2]], d: f64) -> Vec<Vec<[f64; 2]>> {
    let b = earth::bbox_of(ring);
    let out = d.max(0.0) + 4.0;
    let (w, h) = (b[2] - b[0] + 2.0 * out, b[3] - b[1] + 2.0 * out);
    // (a whole number of tenths: the tracer joins a line's pieces by their ends to the nearest tenth of a foot, and at
    // half a tenth — every second node of a 0.525-ft cell — the two ends of one crossing can round apart: the edge of a
    // 200-ft square moved a foot out came back in pieces, and its volume a third short)
    let cell = ((w * h / 160_000.0).sqrt().max(0.5) * 10.0).ceil() / 10.0;
    let (nx, ny) = ((w / cell).ceil() as usize + 1, (h / cell).ceil() as usize + 1);
    // about the box's corner: a 32-bit float holds a State Plane foot only to a half
    let at: Vec<[f64; 2]> = ring.iter().map(|p| [p[0] - b[0] + out, p[1] - b[1] + out]).collect();
    let mut z = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let (x, y) = (i as f64 * cell, j as f64 * cell);
            let far = (0..at.len())
                .map(|k| {
                    let (p, q) = (at[k], at[(k + 1) % at.len()]);
                    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                    let l2 = dx * dx + dy * dy;
                    let t = if l2 > 0.0 { (((x - p[0]) * dx + (y - p[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    (x - p[0] - t * dx).powi(2) + (y - p[1] - t * dy).powi(2)
                })
                .fold(f64::INFINITY, f64::min)
                .sqrt();
            z.push(if sbmm_kernels::point_in_poly(x, y, &at) { -far } else { far } as f32);
        }
    }
    sbmm_kernels::geom::march_one(&z, nx, ny, cell, 0.0, 0.0, d, cell * 0.1)
        .into_iter()
        .filter_map(|mut l| {
            if l.first() == l.last() {
                l.pop();
            }
            (l.len() >= 3 && sbmm_kernels::geom::ring_area(&l) > 4.0 * cell * cell).then(|| l.iter().map(|p| [p[0] + b[0] - out, p[1] + b[1] - out]).collect())
        })
        .collect()
}

/// What a volume may be out by, from what moves it most: where its edge was
/// traced (the same volume with the edge moved in and out by a foot and by
/// three) and the lidar's own height over it. Not the choice of base, which is
/// what the current app's range runs (`bases` beside this): on a pile that is a
/// question about method, where the toe is a question about the ground.
///
/// `vol` is the volume inside a ring, above the base and below it, cu yd (none
/// where there is nothing to count); `names` what the two are called; `best`
/// the answer for the edge as it was traced.
fn volume_range(ring: &[[f64; 2]], vol: &dyn Fn(&[[f64; 2]]) -> Option<[f64; 2]>, names: [&str; 2], best: [f64; 2], area_ft2: f64, bases: Value) -> Value {
    // the two, each with its edge moved: None where moving it in leaves nothing
    let sides: Vec<(f64, Option<[f64; 2]>)> = EDGE_MOVES
        .iter()
        .map(|&d| {
            let v: Vec<[f64; 2]> = moved_edge(ring, d).iter().filter_map(|r| vol(r)).collect();
            (d, (!v.is_empty()).then(|| v.iter().fold([0.0, 0.0], |a, b| [a[0] + b[0], a[1] + b[1]])))
        })
        .collect();
    let lidar = area_ft2 * LIDAR_FT / 27.0;
    let of = |k: usize| -> (f64, f64) {
        let (lo, hi) = sides.iter().filter_map(|s| s.1).fold((best[k], best[k]), |(a, b), v| (a.min(v[k]), b.max(v[k])));
        ((lo - lidar).max(0.0), hi + lidar)
    };
    // both are said where there are both: a pile has ground above its edge, a pit below it, and broken ground each
    let there = |k: usize| best[k] > 0.01 * (best[0] + best[1]) && best[k] >= 0.05;
    let said = |k: usize| { let (lo, hi) = of(k); format!("{} – {} cu yd · as traced {}", two_figures(lo), two_figures(hi), two_figures(best[k])) };
    let pair = |v: [f64; 2]| (0..2).filter(|k| there(*k)).map(|k| format!("{} {}", two_figures(v[k]), names[k])).collect::<Vec<_>>().join(" · ");
    let mut rows: Vec<[String; 2]> = Vec::new();
    if there(0) && there(1) {
        rows.push([format!("Range, {}", names[1]), said(1)]);
    }
    for (d, v) in &sides {
        if *d > 0.0 && rows.last().is_none_or(|r| r[0].ends_with("in")) {
            rows.push(["Edge as traced".into(), pair(best)]);
        }
        rows.push([format!("Edge {} ft {}", d.abs(), if *d < 0.0 { "in" } else { "out" }), v.map_or("nothing left".into(), pair)]);
    }
    rows.push([format!("Lidar ±{LIDAR_FT} ft over it"), format!("±{} cu yd", two_figures(lidar))]);
    let k = if there(0) || !there(1) { 0 } else { 1 };
    let (lo, hi) = of(k);
    json!({
        "said": "What the volume may be out by",
        "row": [format!("Range, {}", names[k]), said(k)],
        "rows": rows, "low_yd3": lo, "best_yd3": best[k], "high_yd3": hi, "lidar_yd3": lidar,
        "edge": sides.iter().map(|(d, v)| json!({ "ft": d, "fill_yd3": v.map(|v| v[0]), "cut_yd3": v.map(|v| v[1]) })).collect::<Vec<_>>(),
        "note": "cu yd · the edge moved in and out 1 and 3 ft, and the lidar's ±0.1 ft on top",
        "bases": bases,
    })
}

/// js/util.js `RAMPS.cutfill`, cut red to fill blue: the ground below the base
/// is the red end, above it the blue (js/tools.js `renderCutFill`, h = ground
/// minus base). The middle is laid on clear here, where the current app paints
/// it a pale grey: level with the base is nothing to show.
const CUTFILL_STOPS: [[u8; 3]; 5] = [[178, 60, 50], [226, 133, 62], [240, 236, 228], [92, 156, 196], [40, 84, 140]];

/// The cut/fill map: the ground less the base at each integration cell, NaN
/// outside the area, on a scale symmetric about zero to the larger of the
/// deepest cut and the highest fill (js/tools.js `renderCutFill`'s `M`, at
/// least 0.1 ft). `{"values", "grid": base64 of Values::encode, "cells": base64
/// of the numbers as little-endian f32, the north row first}`: the engine reads
/// the numbers themselves at the pointer.
fn cut_fill_map(r: &sbmm_kernels::volume::VolumeResult, job: &sbmm_kernels::volume::VolumeJob) -> Value {
    cut_fill_grid(&r.h_grid, [job.nx, job.ny], [job.bx0, job.by0], job.step, r.hmax, r.hmin, "ft above the base")
}

/// The same of any heights on a grid of square cells, the south row first:
/// `corner` is the south-west corner of the first cell, `top` and `foot` the
/// highest and the lowest of them.
fn cut_fill_grid(h: &[f32], [nx, ny]: [usize; 2], corner: [f64; 2], cell: f64, top: f64, foot: f64, unit: &str) -> Value {
    use base64::Engine as _;
    use sbmm_core::catalog::{Stop, Values};
    let m = top.max(-foot).max(0.1);
    let stops = CUTFILL_STOPS
        .iter()
        .enumerate()
        .map(|(k, c)| Stop { at: -m + m * k as f64 / 2.0, color: format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], if k == 2 { 0 } else { 185 }) })
        .collect();
    let values = Values {
        chunk: String::new(),
        rect: [corner[0], corner[1], corner[0] + nx as f64 * cell, corner[1] + ny as f64 * cell],
        size: [nx as u32, ny as u32],
        lo: -m,
        hi: m,
        log: false,
        unit: unit.into(),
        stops,
        names: Vec::new(),
        least: false,
    };
    // the kernel's rows run south to north; a grid's first row is its north one
    let (mut steps, mut cells) = (Vec::with_capacity(nx * ny), Vec::with_capacity(nx * ny * 4));
    for j in (0..ny).rev() {
        for i in 0..nx {
            let v = h[j * nx + i];
            steps.push(values.step_of(v as f64));
            cells.extend_from_slice(&v.to_le_bytes());
        }
    }
    let b64 = &base64::engine::general_purpose::STANDARD;
    json!({ "values": values, "grid": b64.encode(values.encode(&steps)), "cells": b64.encode(cells), "hmax": top, "hmin": foot })
}

/// js/water.js `BAND_STOPS`: feet above the rim's low point, and the colour there.
const BAND_STOPS: [(f64, [u8; 3]); 4] = [(0.0, [255, 77, 61]), (0.5, [255, 138, 61]), (1.5, [255, 209, 102]), (3.0, [255, 243, 176])];

/// Feet a pipe's drawn line may end from where the water goes in or comes out
/// before the two are drawn as separate points (js/water.js `LEG_SNAP_FT`).
const LEG_SNAP_FT: f64 = 0.5;

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A pipe as it is drawn, in the direction this run went through it, from
/// where the water left the ground to where it came out (js/water.js
/// `legPolyline`): a sunken pipe mouth is some feet from its structure, and a
/// drawn line may end short of the node it discharges at.
fn pipe_line(drawn: &[[f64; 2]], from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut mid = if drawn.len() > 1 { drawn.to_vec() } else { Vec::new() };
    if mid.last().is_some_and(|l| far(*l, from) < far(mid[0], from)) {
        mid.reverse();
    }
    let mut out = vec![from];
    for q in mid.into_iter().chain([to]) {
        if far(q, *out.last().unwrap()) > LEG_SNAP_FT {
            out.push(q);
        }
    }
    if out.len() < 2 {
        out = vec![from, to];
    }
    out
}

/// A run as the page keeps it: `{"pts": […], "flow": {…}}`, the second being
/// `sbmm_core::work::Flow` field for field.
fn run_json(t: &Trace, net: Option<&Network>) -> Value {
    let xy = |p: &[f64; 2]| json!([r2(p[0]), r2(p[1])]);
    let link = |i: usize| net.and_then(|n| n.links.get(i));
    let legs: Vec<Value> = t
        .legs
        .iter()
        .map(|g| {
            let l = link(g.link);
            let line = pipe_line(l.map_or(&[][..], |l| &l.pts[..]), g.from, g.to);
            json!({ "at": g.at, "id": l.map_or("", |l| l.id.as_str()), "name": l.map_or("pipe", |l| l.label.as_str()), "length_ft": r2(g.length_ft), "pts": line.iter().map(xy).collect::<Vec<_>>() })
        })
        .collect();
    let ponds: Vec<Value> = t
        .ponds
        .iter()
        .map(|p| {
            let mut v = json!({ "level": r2(p.level), "depth_ft": r2(p.depth_ft), "area_ft2": p.area_ft2.round(), "volume_ft3": (p.volume_ft3 * 10.0).round() / 10.0, "rings": p.rings.iter().map(|r| r.iter().map(xy).collect::<Vec<_>>()).collect::<Vec<_>>() });
            if let Some(l) = p.via.and_then(link) {
                v["via"] = json!(l.id);
            }
            v
        })
        .collect();
    json!({
        "pts": t.pts.iter().map(xy).collect::<Vec<_>>(),
        "flow": {
            "legs": legs, "ponds": ponds,
            "length_ft": (t.length_ft * 10.0).round() / 10.0, "pipe_ft": (t.pipe_ft * 10.0).round() / 10.0,
            "fall_ft": t.fall_ft.map(r2), "end": t.reason.as_str(), "outfall": t.outfall, "storm": t.storm, "cells": t.cells,
        },
    })
}

pub struct Host {
    survey: Survey,
    /// The pack's keyed chunks: key -> file.
    chunks: BTreeMap<String, String>,
    /// Keyed chunks asked for: file -> key; and those that have arrived, by key.
    asked: HashMap<String, String>,
    got: HashMap<String, Vec<u8>>,
    /// The storm network, once a job has needed it; `Some(None)`: the pack has none.
    network: Option<Option<Network>>,
    /// What each conduit of the network is made of, by link.
    materials: Vec<Option<String>>,
    /// What the August-2026 survey measured at the impoundment, which travels with the network.
    facts: Option<SurveyFacts>,
    /// The TEM soundings, once a job has needed them (`Some(None)`: the pack has none),
    /// and the model gridded from them last, with how it was gridded.
    soundings: Option<Option<tem::Soundings>>,
    model: Option<(tem::How, sbmm_kernels::TemResult)>,
    /// What the TEM interpretations read beside the model (`Some(None)`: the pack has none).
    reference: Option<Option<tem::Reference>>,
    /// The borings' logs as the calibration reads them (`Some(None)`: the pack has none).
    logs: Option<Option<Vec<tem::CalHole>>>,
    /// How many times the soundings have been gridded.
    gridded: u32,
    /// The design surfaces the pack lists, once a job has needed them (none: an
    /// empty list), and the heights of those a job has compared.
    surfaces: Option<Vec<Listed>>,
    heights: HashMap<String, Surface>,
    /// What the drainage map reads beyond the grid and the network (EA's water
    /// layer), once a job has needed it; `Some(None)`: the pack has none.
    drain_setup: Option<Option<sbmm_core::layer::J>>,
    /// The pack's origin: what a layer's geometry is written relative to.
    origin: [f64; 2],
    /// The design storm's setup, once a storm has needed it.
    rain: Option<Box<rainfall::Setup>>,
    /// The canopy height model, once a job has needed it.
    canopy: Option<Box<sbmm_core::surface::Surface>>,
    /// The wells and their levels, once a round has been asked for, and the ground at the lattice's nodes.
    wells: Option<Box<(gwater::Wells, Surface)>>,
    jobs: HashMap<u32, Job>,
    next: u32,
}

/// A window of the survey as the kernels take a grid.
pub fn grid_of(w: Window) -> Grid {
    Grid { x0: w.x0, y0: w.y0, cell: w.cell, w: w.w, h: w.h, i0: w.i0, j0: w.j0, sw: w.sw, sh: w.sh, z: w.z }
}

impl Host {
    pub fn new(manifest: &str) -> Result<Host, String> {
        let m = Manifest::from_json(manifest).map_err(|e| e.to_string())?;
        let survey = Survey::from_manifest(&m, SURVEY).ok_or("the pack has no survey heights")?;
        if survey.grids.is_empty() {
            return Err("the pack names no survey grid".into());
        }
        Ok(Host { survey, chunks: m.chunks.iter().map(|(k, v)| (k.clone(), v.1.clone())).collect(), asked: HashMap::new(), got: HashMap::new(), network: None, materials: Vec::new(), facts: None, soundings: None, model: None, reference: None, gridded: 0, surfaces: None, heights: HashMap::new(), drain_setup: None, origin: m.origin, rain: None, canopy: None, logs: None, wells: None, jobs: HashMap::new(), next: 1 })
    }

    /// Take a job on: `{"kind": "...", ...}`. Answers its handle.
    pub fn start(&mut self, job: &str) -> Result<u32, String> {
        let j: Value = serde_json::from_str(job).map_err(|e| e.to_string())?;
        let num = |k: &str| j[k].as_f64().filter(|v| v.is_finite()).ok_or(format!("the job has no {k}"));
        let job = match j["kind"].as_str() {
            Some("elev") => Job::Elev { x: num("x")?, y: num("y")? },
            Some("drop") => Job::Drop {
                x: num("x")?,
                y: num("y")?,
                storm: j["storm"].as_bool().unwrap_or(true),
                broken: j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
                block: j["block"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect::<Vec<[f64; 2]>>()).filter(|r| r.len() >= 3 && r.iter().flatten().all(|v| v.is_finite())),
                tracer: None,
            },
            Some("volume") => {
                let ring: Vec<[f64; 2]> = j["ring"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("the job has no ring of three points or more".into());
                }
                let base = match j["base"].as_str() {
                    None | Some("tin") => VolBase::Tin,
                    Some("plane") => VolBase::Plane,
                    Some("lowest") => VolBase::Lowest,
                    // an elevation that is not there is refused when the job is stepped, in words the card can say
                    Some("fixed") => VolBase::Fixed(j["z"].as_f64().filter(|z| z.is_finite())),
                    Some("design") => VolBase::Design,
                    Some(other) => return Err(format!("a volume is taken against the perimeter TIN, a best-fit plane, the lowest rim point, a fixed elevation or a design: not {other}")),
                };
                let against = if matches!(base, VolBase::Design) { Some(Box::new(against::Against::from_json(&j["against"])?)) } else { None };
                Job::Volume { ring, base, against, range: j["range"].as_bool().unwrap_or(false), map: j["map"].as_bool().unwrap_or(false) }
            }
            Some("gwater") => Job::Water {
                round: j["round"].as_u64().map(|r| r as usize),
                read: j["read"].as_array().map(|a| a.iter().filter_map(|l| Some((l[0].as_i64()?, l[1].as_f64().filter(|z| z.is_finite())?))).collect()).unwrap_or_default(),
            },
            Some("overtop") => {
                let ring: Vec<[f64; 2]> = j["ring"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("the job has no ring of three points or more".into());
                }
                Job::Overtop {
                    ring,
                    storm: j["storm"].as_bool().unwrap_or(true),
                    broken: j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
                    pad: overtop::PAD_FT,
                    attempt: 1,
                }
            }
            Some("discharge") => {
                let Some(id) = j["id"].as_str().filter(|s| !s.is_empty()) else { return Err("the job names no conduit".into()) };
                let broken = j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                Job::Discharge(Box::new(discharge::Ask::new(id.to_string(), broken)))
            }
            Some("tem") => {
                let at = match (j["at"]["depth"].as_f64(), j["at"]["elev"].as_f64()) {
                    (Some(d), None) if d.is_finite() && d >= 0.0 => tem::At::Depth(d),
                    (None, Some(e)) if e.is_finite() => tem::At::Elev(e),
                    _ => return Err("the job says no depth below ground, nor an elevation, to slice at".into()),
                };
                Job::Tem { how: tem::How::from_json(&j)?, at, blend: j["blend"].as_bool().unwrap_or(true) }
            }
            Some("temmap") => Job::TemMap { how: tem::How::from_json(&j)?, map: tem::Map::from_json(&j)?, blend: j["blend"].as_bool().unwrap_or(true) },
            Some("temvolume") => {
                let layers = j["layers"].as_u64().unwrap_or(tem::BLOCK_LAYERS as u64) as usize;
                if !(2..=256).contains(&layers) {
                    return Err("a block of the model is 2 to 256 slices deep".into());
                }
                Job::TemVolume { how: tem::How::from_json(&j)?, blend: j["blend"].as_bool().unwrap_or(true), layers }
            }
            Some("temprobe") => {
                let at = match (j["at"]["depth"].as_f64(), j["at"]["elev"].as_f64()) {
                    (Some(d), None) if d.is_finite() && d >= 0.0 => tem::At::Depth(d),
                    (None, Some(e)) if e.is_finite() => tem::At::Elev(e),
                    _ => return Err("the job says no depth below ground, nor an elevation, to read at".into()),
                };
                Job::TemProbe { how: tem::How::from_json(&j)?, x: num("x")?, y: num("y")?, at, blend: j["blend"].as_bool().unwrap_or(true) }
            }
            Some("temcal") => Job::TemCal { how: tem::How::from_json(&j)?, blend: j["blend"].as_bool().unwrap_or(true) },
            Some("temwaste") => {
                use sbmm_kernels::temwaste::WasteMethod;
                let method = match j["map"].as_str() {
                    None | Some("auto") => WasteMethod::Auto,
                    Some("borings") => WasteMethod::Borings,
                    Some("tem") => WasteMethod::Tem,
                    Some(other) => return Err(format!("the base of waste is mapped from the borings, with the TEM, or by whichever holds better: not {other}")),
                };
                let show = match j["show"].as_str() {
                    None | Some("thick") => tem::WasteShow::Thick,
                    Some("se") => tem::WasteShow::Se,
                    Some(other) => return Err(format!("the base of waste is not shown as {other}")),
                };
                Job::TemWaste { how: tem::How::from_json(&j)?, method, targets: j["targets"].as_u64().unwrap_or(5).min(20) as usize, show }
            }
            Some("temseep") => {
                let (top, bot) = (j["top"].as_f64().unwrap_or(0.0), j["bot"].as_f64().unwrap_or(100.0));
                if !(top >= 0.0 && bot > top && bot <= 1000.0) {
                    return Err("a band runs down from a depth under the water to a greater one".into());
                }
                Job::TemSeep { how: tem::How::from_json(&j)?, top, bot, thr: j["thr"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0) }
            }
            Some("boundary") => Job::Boundary { how: j["how"].as_str().and_then(shape::How::of).ok_or("a boundary is a pile's, a contour or a toe")?, x: num("x")?, y: num("y")? },
            Some("catchment") => Job::Catchment { x: num("x")?, y: num("y")? },
            Some("pipes") => Job::Pipes { broken: j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default() },
            Some("temgrid") => Job::TemGrid { how: tem::How::from_json(&j)? },
            Some("drainage") => {
                let cell = j["cell"].as_u64().unwrap_or(2);
                if cell != 2 && cell != 4 {
                    return Err("the drainage map is worked out on the 2-ft site grid, or on every other node of it (4)".into());
                }
                Job::Drainage {
                    storm: j["storm"].as_bool().unwrap_or(true),
                    broken: j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
                    cell: cell as u32,
                    grid: None,
                    merged: None,
                }
            }
            Some("storm") => Job::Storm { ask: j.clone() },
            Some("capfill") => Job::CapFill(Box::new(capfill::Ask::from_json(&j)?)),
            Some("contours") => Job::Contours(contour::Ask::from_json(&j)?),
            Some("stands") => Job::Stands { ring: j["ring"].as_array().map(|a| a.iter().map(|p| [p[0].as_f64().unwrap_or(f64::NAN), p[1].as_f64().unwrap_or(f64::NAN)]).collect()).unwrap_or_default() },
            Some("pad") => Job::Pad { ask: earth::PadAsk::from_json(&j)?, solved: None, out: None },
            Some("sections") => {
                let align: Vec<[f64; 2]> = j["align"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                if align.len() < 2 || align.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("the job has no line of two points or more".into());
                }
                let (interval, width) = (j["interval"].as_f64().unwrap_or(50.0), j["width"].as_f64().unwrap_or(200.0));
                if !(5.0..=1000.0).contains(&interval) || !(10.0..=2000.0).contains(&width) {
                    return Err("sections stand 5 to 1,000 ft apart and are 10 to 2,000 ft wide".into());
                }
                let length: f64 = align.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
                if length / interval > 400.0 {
                    return Err("too many sections: stand them further apart".into());
                }
                Job::Sections { align, interval, width, under: earth::Under::from_json(&j["against"])? }
            }
            other => return Err(format!("no such job: {other:?}")),
        };
        let h = self.next;
        self.next += 1;
        self.jobs.insert(h, job);
        Ok(h)
    }

    /// A file asked for has arrived.
    pub fn put(&mut self, file: &str, bytes: &[u8]) -> Result<(), String> {
        match self.asked.remove(file) {
            Some(key) => {
                self.got.insert(key, bytes.to_vec());
                Ok(())
            }
            None => self.survey.put(file, bytes).map(|_| ()).map_err(|e| format!("{file}: {e}")),
        }
    }

    /// How many times the TEM soundings have been gridded: once for each way of gridding asked for in turn.
    pub fn gridded(&self) -> u32 {
        self.gridded
    }

    /// Forget a job (done with, or given up).
    pub fn end(&mut self, h: u32) {
        self.jobs.remove(&h);
    }

    /// The file of a keyed chunk, noted as asked for.
    fn ask(&mut self, key: &str) -> Option<String> {
        let f = self.chunks.get(key)?.clone();
        self.asked.insert(f.clone(), key.to_string());
        Some(f)
    }

    /// The survey's grids over a box, finest first, each only as far as the box
    /// (and `pad` nodes) reaches; a grid the box misses is left out.
    fn stack(&mut self, b: [f64; 4], pad: i64) -> Result<Vec<Grid>, Vec<String>> {
        Ok(self.survey.windows(b, pad)?.into_iter().flatten().map(grid_of).collect())
    }

    /// The list of the pack's design surfaces, from its chunk: `Err` with the file to fetch first.
    fn surfaces(&mut self) -> Result<(), Step> {
        if self.surfaces.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(INDEX) {
            self.surfaces = Some(Vec::new());
            return Ok(());
        }
        match self.got.remove(INDEX) {
            Some(bytes) => {
                self.surfaces = Some(serde_json::from_slice(&bytes).map_err(|e| Step::Fail(format!("the design surfaces: {e}")))?);
                Ok(())
            }
            None => Err(Step::Need(self.ask(INDEX).into_iter().collect())),
        }
    }

    /// One surface's heights, from their chunk: `Err` with the file to fetch first.
    fn heights(&mut self, key: &str) -> Result<(), Step> {
        if self.heights.contains_key(key) {
            return Ok(());
        }
        match self.got.remove(key) {
            Some(bytes) => {
                self.heights.insert(key.to_string(), Surface::decode(&bytes).map_err(|e| Step::Fail(format!("{key}: {e}")))?);
                Ok(())
            }
            None => match self.ask(key) {
                Some(f) => Err(Step::Need(vec![f])),
                None => Err(Step::Fail(format!("the pack lists a surface and has no {key}"))),
            },
        }
    }

    /// The storm network, from its chunk: `Err` with the file to fetch first.
    fn network(&mut self) -> Result<(), Step> {
        if self.network.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(storm::CHUNK) {
            self.network = Some(None);
            return Ok(());
        }
        match self.got.remove(storm::CHUNK) {
            Some(bytes) => {
                let text = std::str::from_utf8(&bytes).map_err(|e| Step::Fail(format!("the storm network: {e}")))?;
                let net = storm::from_json(text).map_err(|e| Step::Fail(format!("the storm network: {e}")))?;
                self.facts = storm::facts_in(text);
                self.materials = storm::materials_in(text);
                self.network = Some(Some(net));
                Ok(())
            }
            None => Err(Step::Need(self.ask(storm::CHUNK).into_iter().collect())),
        }
    }

    /// What the drainage map reads beyond the grid and the network, from its
    /// chunk: `Err` with the file to fetch first.
    fn drain_setup(&mut self) -> Result<(), Step> {
        if self.drain_setup.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(drainmap::SETUP) {
            self.drain_setup = Some(None);
            return Ok(());
        }
        match self.got.remove(drainmap::SETUP) {
            Some(bytes) => {
                self.drain_setup = Some(Some(serde_json::from_slice(&bytes).map_err(|e| Step::Fail(format!("the drainage map's water bodies: {e}")))?));
                Ok(())
            }
            None => Err(Step::Need(self.ask(drainmap::SETUP).into_iter().collect())),
        }
    }

    /// The drainage map for the storm network in the state a job asks.
    fn drainage(&mut self, storm: bool, broken: &[String], cell: u32, grid: &mut Option<Box<Grid>>, merged: &mut Option<Box<drainmap::Run>>) -> Step {
        if storm {
            if let Err(step) = self.network() {
                return step;
            }
        }
        if let Err(step) = self.drain_setup() {
            return step;
        }
        // the whole site grid, as the pack's builder reads it from the raster (its verify
        // says the tiles give it node for node); then, for a phone, every other node of it
        if grid.is_none() {
            let Some(k) = self.survey.grids.iter().position(|g| g.name == "dem_site") else { return Step::Fail("this pack has no site grid (dem_site)".into()) };
            let g = &self.survey.grids[k];
            let all = [g.x0, g.y0, g.x0 + (g.w as f64 - 1.0) * g.cell, g.y0 + (g.h as f64 - 1.0) * g.cell];
            let whole = match self.survey.window(k, all, 0) {
                Ok(Some(w)) => grid_of(w),
                Ok(None) => return Step::Fail("this pack has no site grid (dem_site)".into()),
                Err(files) => return Step::Need(files),
            };
            *grid = Some(Box::new(if cell == 4 { drainmap::sub_grid(&whole, 2) } else { whole }));
            return Step::More;
        }
        let site = grid.as_deref().expect("read above");
        let (net, marked) = match self.network.as_ref().and_then(|n| n.as_ref()).filter(|_| storm) {
            Some(n) => {
                let (n, m) = drainmap::with_broken(n, broken);
                (Some(n), m)
            }
            None => (None, Vec::new()),
        };
        let setup = self.drain_setup.as_ref().and_then(|s| s.as_ref());
        let lake = drainmap::lake_ring(setup);
        let Some(m) = merged.as_deref() else {
            *merged = Some(Box::new(drainmap::Run::new(site, net.as_ref(), lake.as_ref(), true, true)));
            return Step::More;
        };
        let s = drainmap::Run::new(site, net.as_ref(), lake.as_ref(), false, false);
        let names = drainmap::Names::new(net.as_ref(), setup);
        let layers = drainmap::build_layers(m, &s, &names);
        Step::Done(json!({ "cell_ft": site.cell, "storm": net.is_some(), "broken": marked, "layers": drainmap::layers_json(&layers, self.origin) }))
    }

    /// The wells, their levels and the ground at the water table's lattice: `Err` with the files to fetch first.
    fn wells(&mut self) -> Result<(), Step> {
        if self.wells.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(gwater::CHUNK) || !self.chunks.contains_key(gwater::GROUND) {
            return Err(Step::Fail("this pack has no water levels".into()));
        }
        let missing: Vec<String> = [gwater::CHUNK, gwater::GROUND].iter().filter(|k| !self.got.contains_key(**k)).map(|k| k.to_string()).collect();
        if !missing.is_empty() {
            return Err(Step::Need(missing.iter().filter_map(|k| self.ask(k)).collect()));
        }
        let (w, g) = (self.got.remove(gwater::CHUNK).expect("here"), self.got.remove(gwater::GROUND).expect("here"));
        let bad = |e: String| Step::Fail(format!("the water levels: {e}"));
        let wells = gwater::Wells::from_json(std::str::from_utf8(&w).map_err(|e| bad(e.to_string()))?).map_err(bad)?;
        self.wells = Some(Box::new((wells, Surface::decode(&g).map_err(bad)?)));
        Ok(())
    }

    /// The TEM soundings, from their chunk: `Err` with the file to fetch first.
    fn soundings(&mut self) -> Result<(), Step> {
        if self.soundings.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(tem::CHUNK) {
            self.soundings = Some(None);
            return Ok(());
        }
        match self.got.remove(tem::CHUNK) {
            Some(bytes) => {
                let text = std::str::from_utf8(&bytes).map_err(|e| Step::Fail(format!("the TEM soundings: {e}")))?;
                self.soundings = Some(Some(tem::Soundings::from_json(text).map_err(|e| Step::Fail(format!("the TEM soundings: {e}")))?));
                Ok(())
            }
            None => Err(Step::Need(self.ask(tem::CHUNK).into_iter().collect())),
        }
    }

    /// What the interpretations read beside the model, from its chunk: `Err` with the file to fetch first.
    fn reference(&mut self) -> Result<(), Step> {
        if self.reference.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(tem::REF) {
            self.reference = Some(None);
            return Ok(());
        }
        match self.got.remove(tem::REF) {
            Some(bytes) => {
                let text = std::str::from_utf8(&bytes).map_err(|e| Step::Fail(format!("the TEM's reference: {e}")))?;
                self.reference = Some(Some(tem::Reference::from_json(text).map_err(|e| Step::Fail(format!("the TEM's reference: {e}")))?));
                Ok(())
            }
            None => Err(Step::Need(self.ask(tem::REF).into_iter().collect())),
        }
    }

    /// The borings' logs, every one the pack has (`l/…`, one chunk a hole):
    /// `Err` with the files to fetch first. In the order the source lists them.
    fn logs(&mut self) -> Result<(), Step> {
        if self.logs.is_some() {
            return Ok(());
        }
        let keys: Vec<String> = self.chunks.keys().filter(|k| k.starts_with(tem::LOGS)).cloned().collect();
        if keys.is_empty() {
            self.logs = Some(None);
            return Ok(());
        }
        let missing: Vec<String> = keys.iter().filter(|k| !self.got.contains_key(*k)).cloned().collect();
        if !missing.is_empty() {
            return Err(Step::Need(missing.iter().filter_map(|k| self.ask(k)).collect()));
        }
        let mut holes = Vec::with_capacity(keys.len());
        for k in &keys {
            let bytes = self.got.remove(k).expect("every log is here");
            let text = std::str::from_utf8(&bytes).map_err(|e| Step::Fail(format!("{k}: {e}")))?;
            holes.push(tem::CalHole::from_log(text).map_err(|e| Step::Fail(format!("{k}: {e}")))?);
        }
        holes.sort_by(|a, b| tem::hole_order(&a.id, &b.id));
        self.logs = Some(Some(holes));
        Ok(())
    }

    /// The TEM model gridded the way a job asks: `Err` with what to do first —
    /// fetch the soundings, or step again (the gridding is the long part: it is
    /// done once for a way of gridding, and the job gives way after it).
    fn gridded_as(&mut self, how: &tem::How) -> Result<(), Step> {
        self.soundings()?;
        let Some(s) = self.soundings.as_ref().and_then(|s| s.as_ref()) else { return Err(Step::Fail("this pack has no TEM soundings".into())) };
        if self.model.as_ref().is_some_and(|(h, _)| h == how) {
            return Ok(());
        }
        let r = sbmm_kernels::tem(&how.job(s)).map_err(|e| Step::Fail(e.0))?;
        self.model = Some((how.clone(), r));
        self.gridded += 1;
        Err(Step::More)
    }

    /// Go as far as the tiles in hand allow.
    pub fn step(&mut self, h: u32) -> Step {
        let Some(mut job) = self.jobs.remove(&h) else { return Step::Fail("no such job".into()) };
        let step = self.go(&mut job);
        self.jobs.insert(h, job);
        step
    }

    fn go(&mut self, job: &mut Job) -> Step {
        match job {
            Job::Elev { x, y } => {
                let (x, y) = (*x, *y);
                // the four nodes round the point, in every grid
                let c = self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
                let stack = match self.stack([x - c, y - c, x + c, y + c], 1) {
                    Ok(s) => s,
                    Err(files) => return Step::Need(files),
                };
                let found = stack.iter().find_map(|g| Some((g, g.at(x, y))).filter(|(g, z)| g.inside(x, y) && !z.is_nan()));
                Step::Done(match found {
                    Some((g, z)) => json!({ "z": z, "cell": g.cell }),
                    None => json!({ "z": null }),
                })
            }
            Job::Boundary { how, x, y } => self.boundary(*how, *x, *y),
            Job::Water { round, read } => {
                if let Err(step) = self.wells() {
                    return step;
                }
                let (w, ground) = &mut **self.wells.as_mut().expect("read above");
                w.add(read);
                match round {
                    None => Step::Done(w.rounds_json(ground)),
                    Some(k) => w.table_json(*k, ground).map_or_else(Step::Fail, Step::Done),
                }
            }
            Job::Discharge(ask) => self.discharge(ask),
            Job::Catchment { x, y } => self.catchment_of(*x, *y),
            Job::Pad { ask, solved, out } => self.pad(ask, solved, out),
            Job::Pipes { broken } => {
                if let Err(step) = self.network() {
                    return step;
                }
                match self.network.as_ref().and_then(|n| n.as_ref()) {
                    Some(net) => Step::Done(shape::pipes_json(net, &self.materials, broken)),
                    None => Step::Fail("This pack has no storm network.".into()),
                }
            }
            Job::TemGrid { how } => {
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                Step::Done(tem::grid_json(s, r))
            }
            Job::Sections { align, interval, width, under } => self.sections(align, *interval, *width, under),
            Job::Drainage { storm, broken, cell, grid, merged } => {
                let (storm, broken, cell) = (*storm, broken.clone(), *cell);
                self.drainage(storm, &broken, cell, grid, merged)
            }
            Job::Storm { ask } => self.storm(ask),
            Job::Contours(ask) => self.contours(ask),
            Job::CapFill(ask) => self.capfill(ask),
            Job::Stands { ring } => {
                if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
                    return Step::Fail("An area needs at least three points.".into());
                }
                let ring = ring.clone();
                self.stands(&ring)
            }
            Job::Volume { ring, base, against, range, map } => {
                if let VolBase::Fixed(None) = base {
                    return Step::Fail("a fixed base needs its elevation".into());
                }
                let (mut b0, mut b1) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for p in ring.iter() {
                    b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
                    b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
                }
                let foot = [b0[0], b0[1], b1[0], b1[1]];
                if let Some(step) = area::refuse(ring) {
                    return step;
                }
                let water = match self.water_row(ring) {
                    Ok(w) => w,
                    Err(step) => return step,
                };
                // ONE grid: the finest that covers the whole footprint; and the coarser ones under
                // it, for a place on the edge where the finer has no ground
                let Some(first) = self.survey.grids.iter().position(|g| g.covers(foot)) else { return Step::Fail("outside the surveyed ground".into()) };
                let g = self.survey.grids[first].clone();
                if (foot[2] - foot[0]) * (foot[3] - foot[1]) / (g.cell * g.cell) > MOST_NODES {
                    return Step::Fail("too large an area to work out here".into());
                }
                let around = [foot[0] - AROUND, foot[1] - AROUND, foot[2] + AROUND, foot[3] + AROUND];
                let (mut stack, mut lacking) = (Vec::new(), Vec::new());
                for k in first..self.survey.grids.len() {
                    match self.survey.window(k, around, 2) {
                        Ok(w) => stack.extend(w.map(grid_of)),
                        Err(mut files) => lacking.append(&mut files),
                    }
                }
                if !lacking.is_empty() {
                    return Step::Need(lacking);
                }
                let mode = match *base {
                    // (the edge is stretched across for a design too: how finely an area this size is counted is read off it)
                    VolBase::Tin | VolBase::Design => BaseMode::Tin,
                    VolBase::Plane => BaseMode::Plane,
                    VolBase::Lowest => BaseMode::Lowest,
                    VolBase::Fixed(z) => BaseMode::Fixed(z.unwrap_or(f64::NAN)),
                };
                let Some(built) = build_volume_job_whole(&stack, ring, mode, 1.0) else { return Step::Fail("too little surveyed ground on its edge".into()) };
                let lidar = g.name.replace("dem_", "").replace('_', " ");
                if let Some(with) = against {
                    return self.volume_against(ring, with, built.step, *range, *map, &lidar, water, area::ground_row(ring, &stack));
                }
                let r = sbmm_kernels::volume::volume(&built.job);
                let (fill, cut) = (r.fill / 27.0, r.cut / 27.0);
                // the base the job built: the lowest rim point is read off the perimeter it sampled
                let base_z = match built.job.base {
                    sbmm_kernels::volume::Base::Fixed(z) => Some(z),
                    _ => None,
                };
                // the memo method keeps its own words; another base is named on the card (js/tools.js `baseLabel`)
                let (mut rows, mut note) = match *base {
                    VolBase::Tin => (
                        vec![
                            ["Standing above its edge".to_string(), format!("{} cu yd", two_figures(fill))],
                            ["Lying below its edge".to_string(), format!("{} cu yd", two_figures(cut))],
                            ["Net".to_string(), format!("{} cu yd", two_figures(fill - cut))],
                        ],
                        format!("against the surface across its own edge · {lidar} lidar, {}-ft step · planning-level, 2 significant figures", built.step),
                    ),
                    _ => {
                        let z = base_z.map(ft1).unwrap_or_default();
                        let (label, words) = match base {
                            VolBase::Plane => ("best-fit plane".to_string(), "the best-fit plane through its edge".to_string()),
                            VolBase::Lowest => (format!("lowest rim ({z} ft)"), format!("the lowest point on its edge, {z} ft")),
                            _ => (format!("fixed {z} ft"), format!("a level base at {z} ft NAVD88")),
                        };
                        (
                            vec![
                                ["Standing above the base".to_string(), format!("{} cu yd", two_figures(fill))],
                                ["Lying below the base".to_string(), format!("{} cu yd", two_figures(cut))],
                                ["Net".to_string(), format!("{} cu yd", two_figures(fill - cut))],
                                ["Base".to_string(), label],
                            ],
                            format!("against {words} · {lidar} lidar, {}-ft step · planning-level, 2 significant figures", built.step),
                        )
                    }
                };
                let base_json = json!({ "mode": base.name(), "label": base.label(base_z), "z": base_z });
                let range_json = if *range {
                    let vol = |q: &[[f64; 2]]| build_volume_job_whole(&stack, q, mode, 1.0).map(|b| sbmm_kernels::volume::volume(&b.job)).map(|r| [r.fill / 27.0, r.cut / 27.0]);
                    volume_range(ring, &vol, ["above", "below"], [fill, cut], r.n as f64 * built.step * built.step, volume_bases(&stack, ring))
                } else {
                    Value::Null
                };
                let map_json = if *map { cut_fill_map(&r, &built.job) } else { Value::Null };
                let (step_ft, n_perim, n_in) = (built.step, built.n_perim, r.n);
                // how much of it that was read over, and whether any of it is water
                rows.extend(area::ground_row(ring, &stack));
                rows.extend(water);
                // and against each design of the pack it lies on: what is dug, and filled, to reach it
                let design = match self.designs_under(ring, foot) {
                    Ok(d) => d,
                    Err(step) => return step,
                };
                against::say_designs(&design, &mut rows, &mut note);
                Step::Done(json!({
                    "rows": rows, "note": note, "design": design,
                    "fill_yd3": fill, "cut_yd3": cut, "net_yd3": fill - cut,
                    "area_ft2": n_in as f64 * step_ft * step_ft, "step": step_ft, "grid": g.name, "perimeter_samples": n_perim,
                    "base": base_json, "range": range_json, "map": map_json,
                }))
            }
            Job::Overtop { ring, storm, broken, pad, attempt } => {
                // the network's chunk carries the survey's facts too: wanted whether or not the drains are taken to work
                if let Err(step) = self.network() {
                    return step;
                }
                let seed = Seed::Ring(ring.clone());
                let bbox = overtop::window_of(&seed, *pad);
                // ONE grid: the finest that holds the whole window, else the coarsest
                let k = self.survey.grids.iter().position(|g| g.covers(bbox)).unwrap_or(self.survey.grids.len() - 1);
                let grid = match self.survey.window(k, bbox, 2) {
                    Ok(Some(w)) => grid_of(w),
                    Ok(None) => return Step::Fail("outside the surveyed ground".into()),
                    Err(files) => return Step::Need(files),
                };
                let net = self.network.as_ref().and_then(|n| n.as_ref());
                let opts = AnalyseOptions {
                    network: net,
                    storm: *storm,
                    broken: net.map(|n| n.links.iter().enumerate().filter(|(_, l)| broken.contains(&l.id)).map(|(i, _)| i).collect()).unwrap_or_default(),
                    survey: self.facts.clone(),
                };
                let name = self.survey.grids[k].name.clone();
                let Some(a) = overtop::attempt_at(std::slice::from_ref(&grid), &seed, &opts, *pad, *attempt) else { return Step::Fail("outside the surveyed ground".into()) };
                match a.result.reason {
                    OvertopReason::Window if *attempt < overtop::ATTEMPTS => {
                        *pad += overtop::PAD_FT;
                        *attempt += 1;
                        Step::More
                    }
                    OvertopReason::Window => Step::Fail("the water finds no way out within half a mile of its shore".into()),
                    OvertopReason::NoSeed => Step::Fail("no flat water there on the lidar to rise from".into()),
                    OvertopReason::NoSpill => Step::Fail("the water finds no way out on the surveyed ground".into()),
                    OvertopReason::Ok => Step::Done(overtop_json(&a, net, self.facts.as_ref().filter(|_| a.survey_applied), &name, &opts.broken)),
                }
            }
            Job::Tem { how, at, blend } => {
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                Step::Done(tem::slice_json(s, how, r, *at, *blend))
            }
            Job::TemVolume { how, blend, layers } => {
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                Step::Done(tem::volume_json(s, r, *blend, *layers))
            }
            Job::TemProbe { how, x, y, at, blend } => {
                // the borings are read beside it where the pack has them; without them it is still a probe
                if let Err(step) = self.reference() {
                    return step;
                }
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                match tem::probe_json(s, r, self.reference.as_ref().and_then(|f| f.as_ref()), *x, *y, *at, *blend) {
                    Ok(v) => Step::Done(v),
                    Err(why) => Step::Fail(why),
                }
            }
            Job::TemCal { how, blend } => {
                if let Err(step) = self.logs() {
                    return step;
                }
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                let Some(Some(logs)) = &self.logs else { return Step::Fail("this pack has no boring logs to read the model against".into()) };
                match tem::calibration_json(s, how, r, logs, *blend) {
                    Ok(v) => Step::Done(v),
                    Err(why) => Step::Fail(why),
                }
            }
            Job::TemWaste { how, .. } | Job::TemSeep { how, .. } => {
                if let Err(step) = self.reference() {
                    return step;
                }
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                let Some(Some(refd)) = &self.reference else { return Step::Fail("this pack has no borings or water bodies for the TEM to be read against".into()) };
                let answer = match job {
                    Job::TemWaste { method, targets, show, .. } => tem::waste_json(s, r, refd, *method, *targets, *show),
                    Job::TemSeep { top, bot, thr, .. } => tem::seep_json(s, r, refd, *top, *bot, *thr),
                    _ => unreachable!("matched above"),
                };
                match answer {
                    Ok(v) => Step::Done(v),
                    Err(why) => Step::Fail(why),
                }
            }
            Job::TemMap { how, map, blend } => {
                if let Err(step) = self.gridded_as(how) {
                    return step;
                }
                let (Some(Some(s)), Some((_, r))) = (&self.soundings, &self.model) else { unreachable!("gridded above") };
                match tem::map_json(s, how, r, map, *blend) {
                    Ok(v) => Step::Done(v),
                    Err(why) => Step::Fail(why),
                }
            }
            Job::Drop { x, y, storm, broken, block, tracer } => {
                if *storm {
                    if let Err(step) = self.network() {
                        return step;
                    }
                }
                let net = self.network.as_ref().and_then(|n| n.as_ref()).filter(|_| *storm);
                let t = tracer.get_or_insert_with(|| {
                    let broken = net.map(|n| n.links.iter().enumerate().filter(|(_, l)| broken.contains(&l.id)).map(|(i, _)| i).collect()).unwrap_or_default();
                    Box::new(Tracer::new(*x, *y, TraceOptions { storm: *storm, broken, block_ring: block.clone(), ..Default::default() }))
                });
                // One window a step, and of the ground only what that window reads. The tracer
                // says a box big enough for any grid (`needs`); what it reads in it is the
                // nodes round the point it is at, in every grid, to see which grid has ground
                // there — and then a square of THAT grid. So: the nodes round the point first,
                // and the square of the one grid they pick. (A run across the site would
                // otherwise fetch every grid's tiles over half a mile each window.)
                let [cx, cy] = t.at();
                let c = self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
                let near = match self.survey.windows([cx - c, cy - c, cx + c, cy + c], 2) {
                    Ok(w) => w,
                    Err(files) => return Step::Need(files),
                };
                // which grid: the kernels' own question (`job::dem_at`), asked grid by grid, so the
                // answer here is the answer the tracer will give itself
                let near: Vec<Option<Grid>> = near.into_iter().map(|w| w.map(grid_of)).collect();
                let pick = near.iter().position(|g| g.as_ref().is_some_and(|g| sbmm_kernels::job::dem_at(std::slice::from_ref(g), cx, cy).is_some()));
                let mut stack: Vec<Grid> = Vec::new();
                for (k, g) in near.into_iter().enumerate() {
                    if pick != Some(k) {
                        stack.extend(g);
                        continue;
                    }
                    let half = if self.survey.grids[k].cell <= 1.0 { HALF_FINE } else { HALF_COARSE };
                    match self.survey.window(k, [cx - half, cy - half, cx + half, cy + half], 2) {
                        Ok(w) => stack.extend(w.map(grid_of)),
                        Err(files) => return Step::Need(files),
                    }
                }
                if !t.advance(&stack, net) {
                    return Step::More;
                }
                match tracer.take().and_then(|t| t.finish()) {
                    Some(run) => Step::Done(run_json(&run, net)),
                    None => Step::Fail("nowhere to run from there: no surveyed ground under the point, or it is already at the low point of a flat".into()),
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the design storm

impl Host {
    /// A storm run over the pack's setup (`rainfall::SETUP`): fetched once, kept.
    fn storm(&mut self, ask: &Value) -> Step {
        if self.rain.is_none() {
            if !self.chunks.contains_key(rainfall::SETUP) {
                return Step::Fail("This pack has no design storm.".into());
            }
            match self.got.remove(rainfall::SETUP) {
                Some(bytes) => match rainfall::Setup::decode(&bytes) {
                    Ok(set) => self.rain = Some(Box::new(set)),
                    Err(why) => return Step::Fail(why),
                },
                None => return Step::Need(self.ask(rainfall::SETUP).into_iter().collect()),
            }
        }
        let set = self.rain.as_ref().expect("read above");
        let st = match rainfall::Ask::from_json(ask, &set.rain) {
            Ok(st) => st,
            Err(why) => return Step::Fail(why),
        };
        Step::Done(rainfall::storm_json(set, &rainfall::run(set, &st)))
    }
}

// ---------------------------------------------------------------- the wasm face

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_moved_out_and_in_is_that_far_from_the_edge_it_was() {
        let area = |r: &[Vec<[f64; 2]>]| r.iter().map(|p| sbmm_core::draft::signed_area(&p.iter().map(|q| [q[0] - 6_371_000.0, q[1] - 2_128_000.0]).collect::<Vec<_>>()).abs()).sum::<f64>();
        let sq = |w: f64, h: f64| vec![[6_371_000.0, 2_128_000.0], [6_371_000.0 + w, 2_128_000.0], [6_371_000.0 + w, 2_128_000.0 + h], [6_371_000.0, 2_128_000.0 + h]];
        // a square moved in is a smaller square; moved out it has rounded corners: its sides' strips and a circle's worth of corner
        let inn = moved_edge(&sq(100.0, 60.0), -3.0);
        assert!(inn.len() == 1 && (area(&inn) - 94.0 * 54.0).abs() < 5.0, "{}", area(&inn));
        let out = moved_edge(&sq(100.0, 60.0), 3.0);
        assert!(out.len() == 1 && (area(&out) - (6000.0 + 2.0 * 3.0 * 160.0 + std::f64::consts::PI * 9.0)).abs() < 5.0, "{}", area(&out));
        // a strip five feet wide has nothing left three feet in; a dumb-bell comes apart there into its two ends
        assert!(moved_edge(&sq(100.0, 5.0), -3.0).is_empty());
        // and whole at every size: one line round it, the area a square's grown by its sides and four quarter circles (or shrunk by its sides)
        for side in (20..=600).step_by(7).map(f64::from) {
            for d in EDGE_MOVES {
                let r = moved_edge(&sq(side, side), d);
                let want = if d < 0.0 { (side + 2.0 * d).powi(2) } else { side * side + 4.0 * side * d + std::f64::consts::PI * d * d };
                let got = area(&r);
                assert!(r.len() == 1 && (got - want).abs() < 0.004 * want, "{side} ft moved {d}: {} pieces, {got:.0} sq ft for {want:.0}", r.len());
            }
        }
        let o = |x: f64, y: f64| [6_371_000.0 + x, 2_128_000.0 + y];
        let bell = [o(0.0, 0.0), o(40.0, 0.0), o(40.0, 18.0), o(80.0, 18.0), o(80.0, 0.0), o(120.0, 0.0), o(120.0, 40.0), o(80.0, 40.0), o(80.0, 22.0), o(40.0, 22.0), o(40.0, 40.0), o(0.0, 40.0)];
        assert_eq!(moved_edge(&bell, -3.0).len(), 2);
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::Host;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct Compute(Host);

    #[wasm_bindgen]
    impl Compute {
        #[wasm_bindgen(constructor)]
        pub fn new(manifest: &str) -> Result<Compute, JsValue> {
            console_error_panic_hook::set_once();
            Host::new(manifest).map(Compute).map_err(|e| JsValue::from_str(&e))
        }
        pub fn start(&mut self, job: &str) -> Result<u32, JsValue> {
            self.0.start(job).map_err(|e| JsValue::from_str(&e))
        }
        /// JSON: `{"state":"need","files":[…]}`, `{"state":"more"}`,
        /// `{"state":"done","result":…}` or `{"state":"fail","why":"…"}`.
        pub fn step(&mut self, h: u32) -> String {
            self.0.step(h).to_json()
        }
        pub fn put(&mut self, file: &str, bytes: &[u8]) -> Result<(), JsValue> {
            self.0.put(file, bytes).map_err(|e| JsValue::from_str(&e))
        }
        pub fn end(&mut self, h: u32) {
            self.0.end(h);
        }
        /// A picture of what ground of a kind is made of, for the view to wear close to (`sbmm_core::fabric`): made here
        /// because it takes a tenth of a second and a frame cannot.
        pub fn fabric(&self, which: u32) -> Vec<u8> {
            sbmm_core::fabric::bytes(which as usize)
        }
    }
}
