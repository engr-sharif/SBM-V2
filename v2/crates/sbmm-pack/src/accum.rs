//! Flow accumulation, worked out once when the pack is built (js/accum.js).
//!
//! The drainage map gives every square foot the outlet it drains to; this
//! gives every square foot the AREA that drains through it. It is the same
//! analysis asked a second question — the same filled ground, the same conduit
//! list (the drainage run's own, trunk rule and all), the same ponds — and the
//! pack ships the answer as two layers under the drainage map's sub-heading:
//!
//! * `framework/accum_streams` — the flow lines with five acres or more above
//!   them, a class per Strahler order, each drawn the way its water runs;
//! * `framework/accum_raster` — the area through every cell as a grid of
//!   values on a log scale of acres (`catalog::Values`), which the engine
//!   colours and reads back at the pointer. It has no geometry of its own.
//!
//! D8, because D8's values ARE the contributing area (and the method the
//! identity with the drainage map is exact for). Area, never discharge.

use crate::drainage::{Run, BARREL_IDS, SUB};
use crate::layers::{class, col, num, obj, st, stroke, Layer, RefF, J};
use crate::R;
use sbmm_core::catalog::{Catalog, Stop, Values};
use sbmm_core::vector::VectorLayer;
use sbmm_kernels::accum::{accum, AccumConduit, AccumJob, AccumMethod, AccumResult, LabelRaster, StreamEnd};
use sbmm_kernels::drainage::{drainage, DrainageJob, DrainageResult};
use sbmm_kernels::network::Network;
use sbmm_kernels::{js_round, js_to_fixed, point_in_poly};
use std::collections::HashMap;
use std::time::Instant;

pub const RASTER: &str = "framework/accum_raster";
pub const STREAMS: &str = "framework/accum_streams";
/// The raster's grid in the pack.
pub const GRID: &str = "r/accum";

const SQFT_PER_AC: f64 = 43560.0;
/// js/accum.js `THRESH_AC`: a flow line is a stream with this much above it.
const THRESH_AC: f64 = 5.0;
const STREAM_COL: &str = "#3FB9B0";
/// How fast a stream's beads run, px/s.
const STREAM_FLOW_PX: f32 = 36.0;
/// Orders past this share the last class.
const MAX_ORDER_CLASS: i32 = 6;
/// The raster's cell, in cells of the analysis: the LARGEST value in each
/// block, so a channel one cell wide is still in it.
const PIC_STRIDE: usize = 2;
/// js/accum.js `RAMP`: acres, and the colour there; decades between.
const RAMP: [(f64, [u8; 3]); 5] = [(0.02, [30, 52, 74]), (0.2, [46, 111, 214]), (2.0, [79, 206, 155]), (20.0, [242, 193, 78]), (200.0, [232, 115, 74])];
const PIC_OPACITY: f32 = 0.75;
/// The scale's top, acres: past the last colour, so the most ground that drains
/// through any one cell of the site (198 ac) is a value ON the scale, not its end.
const SCALE_TOP_AC: f64 = 1000.0;
/// A pond that floods this much is one a stream line is not drawn across.
const OPEN_WATER_AC: f64 = 0.1;
/// How finely a stream line is walked to find a pond's shore, feet.
const CUT_STEP_FT: f64 = 2.0;

/// One run of the kernel.
pub struct Flow {
    pub r: AccumResult,
    pub secs: f64,
    /// Did it have the storm network?
    pub storm: bool,
}

/// The drainage run's conduit list as this kernel takes it: the same entries
/// in the same order, named.
fn conduits(m: &Run, net: Option<&Network>) -> Vec<AccumConduit> {
    let Some(net) = net else { return Vec::new() };
    let id = |q: usize| net.links[m.links[q]].id.clone();
    m.cds.iter().enumerate().map(|(q, c)| AccumConduit { id: id(q), ix: c.ix, iy: c.iy, rim: c.rim, ox: c.ox, oy: c.oy, next: c.next.map(id), outfall: c.outfall }).collect()
}

/// js/accum.js `jobFor`, with D8 and the picture's own decimation.
pub fn run(grid: &sbmm_kernels::Grid, net: Option<&Network>, m: &Run, labels: Option<LabelRaster>, probes: Vec<[f64; 2]>) -> R<Flow> {
    let mut job = AccumJob::new(grid);
    job.method = AccumMethod::D8;
    job.stride = PIC_STRIDE;
    job.stream_threshold_ft2 = THRESH_AC * SQFT_PER_AC;
    job.conduits = conduits(m, net);
    job.capture_ft = net.map_or(sbmm_kernels::network::CAPTURE_FT, |n| n.capture_ft);
    job.labels = labels;
    job.probes = probes;
    let t = Instant::now();
    let r = accum(&job).map_err(|e| format!("flow accumulation: {e:?}"))?;
    Ok(Flow { r, secs: t.elapsed().as_secs_f64(), storm: net.is_some() })
}

// ------------------------------------------------------------ the grid

/// js/accum.js `rasterURL`: how strongly a colour is laid on — the channels
/// nearly opaque, the hillslopes translucent, so the photograph under them
/// still reads where nothing is happening. `t` is log10 of the acres.
fn strength(t: f64) -> f64 {
    90.0 + 150.0 * (t / 2.3 + 0.3).clamp(0.0, 1.0)
}

/// Where the grid lies: a block is `PIC_STRIDE` nodes, each node the middle of its cell.
pub fn rect(r: &AccumResult) -> [f64; 4] {
    let (x, y) = (r.x0 - r.cell * 0.5, r.y0 - r.cell * 0.5);
    [x, y, x + r.dw as f64 * r.d_cell, y + r.dh as f64 * r.d_cell]
}

/// The raster's declaration: js/accum.js `RAMP` as the colours along a log
/// scale of acres, each with the strength the current app lays it on at (and
/// one more stop where that strength stops rising).
pub fn scale(r: &AccumResult) -> Values {
    let hex = |c: [f64; 3], t: f64| format!("#{:02X}{:02X}{:02X}{:02X}", js_round(c[0]) as u8, js_round(c[1]) as u8, js_round(c[2]) as u8, js_round(strength(t)) as u8);
    let rgb = |k: usize| RAMP[k].1.map(|c| c as f64);
    let mut stops: Vec<Stop> = (0..RAMP.len()).map(|k| Stop { at: RAMP[k].0, color: hex(rgb(k), RAMP[k].0.log10()) }).collect();
    // the strength is full from here up: 10^(0.7 x 2.3) acres, between the last two stops
    let knee = 0.7 * 2.3;
    let (k, u) = (RAMP.len() - 2, (knee - RAMP[RAMP.len() - 2].0.log10()) / (RAMP[RAMP.len() - 1].0 / RAMP[RAMP.len() - 2].0).log10());
    let (a, b) = (rgb(k), rgb(k + 1));
    stops.insert(k + 1, Stop { at: 10f64.powf(knee), color: hex([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u], knee) });
    Values { chunk: GRID.into(), rect: rect(r), size: [r.dw as u32, r.dh as u32], lo: RAMP[0].0, hi: SCALE_TOP_AC, log: true, unit: "ac upstream".into(), stops, names: Vec::new(), least: false }
}

/// The raster as steps of that scale, the north row first.
///
/// ON A POND THE VALUE IS THE POND'S. Across a pond the kernel carries the
/// water along the flood's own forest, so its raster there is a fan of
/// stripes — a hundred acres on one cell and next to nothing beside it — that
/// says nothing about the water: everything that drains into a pond passes
/// through the pond. So every cell of a pond is given the most that passes
/// through any cell of it (which is what leaves at its pour point), and a
/// pond reads as one value. Returns the steps and how many cells were so
/// levelled.
pub fn steps(r: &AccumResult, v: &Values, m: &Run) -> (Vec<u8>, usize) {
    let mut px = vec![0u8; r.dw * r.dh];
    for j in 0..r.dh {
        let row = (r.dh - 1 - j) * r.dw;
        for i in 0..r.dw {
            px[row + i] = v.step_of(r.acc[j * r.dw + i] as f64 / SQFT_PER_AC);
        }
    }
    let mut levelled = 0;
    for w in Water::of(m) {
        let cells = pond_cells(r, v, &w);
        let top = cells.iter().map(|k| px[*k]).max().unwrap_or(0);
        for k in &cells {
            px[*k] = top;
        }
        levelled += cells.len();
    }
    (px, levelled)
}

/// The cells of the grid whose middles are on a pond and have a value (their places in the north-first grid).
fn pond_cells(r: &AccumResult, v: &Values, w: &Water) -> Vec<usize> {
    let col = |x: f64| ((x - v.rect[0]) / r.d_cell).floor().clamp(0.0, r.dw as f64 - 1.0) as usize;
    let row = |y: f64| ((y - v.rect[1]) / r.d_cell).floor().clamp(0.0, r.dh as f64 - 1.0) as usize;
    let mut out = Vec::new();
    for j in row(w.bbox[1])..=row(w.bbox[3]) {
        for i in col(w.bbox[0])..=col(w.bbox[2]) {
            if r.acc[j * r.dw + i] > 0.0 && w.holds([v.rect[0] + (i as f64 + 0.5) * r.d_cell, v.rect[1] + (j as f64 + 0.5) * r.d_cell]) {
                out.push((r.dh - 1 - j) * r.dw + i);
            }
        }
    }
    out
}

// ------------------------------------------------------------ the layers

fn fixed(v: f64, d: usize) -> J {
    num(js_to_fixed(v, d))
}

fn end_word(e: StreamEnd) -> &'static str {
    match e {
        StreamEnd::Sink => "leaves the surveyed ground",
        StreamEnd::Conduit => "a storm inlet",
        StreamEnd::Junction => "joins the next stream",
        StreamEnd::BelowThreshold => "below the threshold",
        StreamEnd::Guard => "not followed further",
    }
}

fn order_class(order: i32) -> u16 {
    (order.clamp(1, MAX_ORDER_CLASS) - 1) as u16
}

fn method(f: &Flow, m: &Run) -> String {
    format!(
        "The drainage map's own ground and {}: D8 over the {}-ft site grid, {} x {} nodes. Area, never discharge.",
        if f.storm { "storm conduits, taken as shortcuts and assumed working" } else { "no storm network (it is not in this build)" },
        crate::layers::js_num(m.cell),
        m.w,
        m.h,
    )
}

/// A pond as the drainage map outlines it: a depression flooded to its pour point, standing water or not.
struct Water {
    bbox: [f64; 4],
    rings: Vec<Vec<[f64; 2]>>,
}

impl Water {
    /// The ponds of the run that flood at least `OPEN_WATER_AC`.
    fn of(m: &Run) -> Vec<Water> {
        let a2 = m.cell * m.cell;
        m.r.ponds
            .iter()
            .filter(|p| p.cells as f64 * a2 >= OPEN_WATER_AC * SQFT_PER_AC && !p.rings.is_empty())
            .map(|p| {
                let bbox = p.rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, c| [e[0].min(c[0]), e[1].min(c[1]), e[2].max(c[0]), e[3].max(c[1])]);
                Water { bbox, rings: p.rings.clone() }
            })
            .collect()
    }
    /// Inside the outline and in none of its islands: inside an odd number of its rings.
    fn holds(&self, p: [f64; 2]) -> bool {
        p[0] >= self.bbox[0] && p[0] <= self.bbox[2] && p[1] >= self.bbox[1] && p[1] <= self.bbox[3] && self.rings.iter().filter(|r| point_in_poly(p[0], p[1], r)).count() % 2 == 1
    }
}

fn wet(ponds: &[Water], p: [f64; 2]) -> bool {
    ponds.iter().any(|w| w.holds(p))
}

/// A STREAM IS A CHANNEL ON THE GROUND. Across a pond — a depression that
/// fills before it spills — the kernel carries the water by the flood's own
/// forest: straight lines to the pour point, which are no channel anyone could
/// walk. So the stretches of a link that lie on a pond are not drawn: the pond
/// is what is there. Returns the
/// stretches on the ground and the feet left out. (The link's row still
/// gives its whole length, and the network's 12.10 mi counts all of it.)
fn on_ground(pts: &[[f64; 2]], ponds: &[Water]) -> (Vec<Vec<[f64; 2]>>, f64) {
    let lerp = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let dist = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let (mut runs, mut run, mut left_out) = (Vec::new(), Vec::new(), 0.0);
    let Some(&first) = pts.first() else { return (runs, 0.0) };
    let mut was = wet(ponds, first);
    if !was {
        run.push(first);
    }
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let n = (dist(a, b) / CUT_STEP_FT).ceil().max(1.0) as usize;
        // where the stretch in hand began, along this segment
        let mut from = a;
        for k in 1..=n {
            let (q0, q1) = (lerp(a, b, (k - 1) as f64 / n as f64), lerp(a, b, k as f64 / n as f64));
            let now = wet(ponds, q1);
            if now != was {
                // the shore, between the two samples
                let (mut lo, mut hi) = (q0, q1);
                for _ in 0..12 {
                    let mid = lerp(lo, hi, 0.5);
                    if wet(ponds, mid) == was { lo = mid } else { hi = mid }
                }
                let shore = lerp(lo, hi, 0.5);
                if was {
                    left_out += dist(from, shore);
                    run.push(shore);
                } else {
                    run.push(shore);
                    runs.push(std::mem::take(&mut run));
                }
                from = shore;
                was = now;
            }
        }
        if was {
            left_out += dist(from, b);
        } else {
            run.push(b);
        }
    }
    runs.push(run);
    runs.retain(|r| r.len() >= 2);
    (runs, left_out)
}

/// Each stream link that has any of itself on the ground: which link, its stretches there, the feet across water.
fn drawn(f: &Flow, m: &Run) -> Vec<(usize, Vec<Vec<[f64; 2]>>, f64)> {
    let ponds = Water::of(m);
    f.r.streams.iter().enumerate().filter(|(_, s)| s.pts.len() >= 2).map(|(k, s)| { let (runs, out) = on_ground(&s.pts, &ponds); (k, runs, out) }).filter(|d| !d.1.is_empty()).collect()
}

/// The two layers out of one run.
pub fn build_layers(f: &Flow, m: &Run) -> R<Vec<Layer>> {
    let r = &f.r;
    // ---- the streams, biggest first as the kernel lists them
    let top = r.streams.iter().map(|s| s.order).max().unwrap_or(1).clamp(1, MAX_ORDER_CLASS);
    let classes = (1..=top)
        .map(|o| {
            let mut c = class(&format!("order {o}{}", if o == MAX_ORDER_CLASS { " and over" } else { "" }), stroke(STREAM_COL, 0.92, 1.0 + o.min(4) as f32 * 0.9, 0.8, None), None, None);
            if let Some(s) = c.stroke.as_mut() {
                s.flow = STREAM_FLOW_PX;
            }
            c
        })
        .collect();
    let mut streams = Layer::new(
        STREAMS,
        Some(SUB),
        &format!("Streams (≥ {} ac)", crate::layers::js_num(THRESH_AC)),
        false,
        classes,
        Some(format!("Flow lines with {} acres or more above them, by Strahler order, each drawn the way its water runs. Where one crosses a pond of the drainage map (a depression that fills before it spills) the water is the pond's, not a channel's, and the line is not drawn. {}", crate::layers::js_num(THRESH_AC), method(f, m))),
    );
    for (k, runs, across) in drawn(f, m) {
        let s = &r.streams[k];
        let row = obj(vec![
            ("order", num(s.order as f64)),
            ("upstream_ac", fixed(s.acc_max_ft2 / SQFT_PER_AC, 3)),
            ("upstream_ac_at_head", fixed(s.acc_min_ft2 / SQFT_PER_AC, 3)),
            ("length_ft", fixed(s.length_ft, 1)),
            ("across_ponds_ft", fixed(across, 1)),
            ("ends", st(end_word(s.ends))),
            ("method", st("D8")),
            ("threshold_ac", num(THRESH_AC)),
            ("grid_ft", num(r.cell)),
        ]);
        streams.line(order_class(s.order), &format!("Stream · order {}", s.order), &runs, row);
    }

    // ---- the raster: a grid of values on its scale
    let v = scale(r);
    let mut raster = Layer::new(
        RASTER,
        Some(SUB),
        "Flow accumulation",
        false,
        vec![class("", None, Some(col(&v.stops[2].color[..7], 1.0)), None)],
        Some(format!("The area that drains through each cell, acres on a log scale; kept at {} ft, the largest value in each block, and to a 254th of the scale (about 2 %). A pond of the drainage map reads as one value: what passes through it. {}", crate::layers::js_num(r.d_cell), method(f, m))),
    );
    raster.picture = Some(v.encode(&steps(r, &v, m).0));
    raster.decl.values = Some(v);
    raster.decl.opacity = Some(PIC_OPACITY);
    Ok(vec![streams, raster])
}

/// Build the two layers (called from `drainage::layers`, which has the site
/// grid and the merged drainage run in hand).
pub fn layers(site: &sbmm_kernels::Grid, net: Option<&Network>, m: &Run) -> R<(Vec<Layer>, Flow)> {
    let f = run(site, net, m, None, Vec::new())?;
    let out = build_layers(&f, m)?;
    let r = &f.r;
    let orders: Vec<String> = (1..=r.max_order).map(|o| format!("{} of order {o}", r.streams.iter().filter(|s| s.order == o).count())).collect();
    let across: f64 = drawn(&f, m).iter().map(|d| d.2).sum::<f64>() + r.streams.iter().enumerate().filter(|(k, s)| s.pts.len() >= 2 && !drawn(&f, m).iter().any(|d| d.0 == *k)).map(|(_, s)| s.length_ft).sum::<f64>();
    println!(
        "layers: accum_streams: {} stream links drawn ({} traced: {}), {} mi, {across:.0} ft of it across ponds and not drawn, {} vertices; accum_raster: {} x {} values at {} ft, {} bytes, largest {} ac; kernel {:.1} s (D8), {} loops, {} flats",
        out[0].geom.features.len(),
        r.streams.len(),
        orders.join(", "),
        crate::drainage::fmt(r.stream_length_ft / 5280.0, 2),
        out[0].geom.coords.len(),
        r.dw,
        r.dh,
        r.d_cell,
        out[1].picture.as_ref().map_or(0, |p| p.len()),
        crate::drainage::fmt(r.max_acc_ac, 2),
        f.secs,
        r.loops,
        r.flats
    );
    Ok((out, f))
}

// ------------------------------------------------------------ verify

/// The numbers the current app's harness records (test/kernels.mjs, the
/// drainage section's §11.8 and `DRAIN_REC`), with its tolerances.
const BARRELS_REC: f64 = 84.09;
const MAX_REC: f64 = 197.82;
const MILES_REC: f64 = 12.10;
const ORDER_REC: i32 = 4;

/// What the verify holds the two layers against: the job run again over the
/// drainage check's own second run — this time with that map's labels at full
/// resolution and a probe at each barrel — and the layers built again from it.
pub struct Check {
    f: Flow,
    /// The drainage map over the same ground with nothing decimated: its labels are what the exits are summed by.
    full: DrainageResult,
    barrels: usize,
    built: Vec<Layer>,
}

impl Check {
    pub fn new(site: &sbmm_kernels::Grid, net: Option<&Network>, lake: Option<&Vec<[f64; 2]>>, m: &Run, cat: &Catalog) -> R<Option<Check>> {
        if !cat.layers.iter().any(|l| l.id == STREAMS || l.id == RASTER) {
            return Ok(None);
        }
        // the merged run again, label for cell: no outlines, no flow paths
        let mut dj = DrainageJob::new(site);
        dj.conduits = m.cds.clone();
        dj.capture_ft = net.map_or(sbmm_kernels::network::CAPTURE_FT, |n| n.capture_ft);
        dj.lake_ring = lake.cloned();
        dj.min_pond_depth = crate::drainage::MIN_POND_FT;
        dj.stride = 1;
        dj.longest = false;
        dj.max_polys = 0;
        let full = drainage(&dj);
        let probes: Vec<[f64; 2]> = match net {
            Some(n) => m.cds.iter().zip(&m.links).filter(|(_, &l)| BARREL_IDS.contains(&n.links[l].id.as_str())).map(|(c, _)| [c.ix, c.iy]).collect(),
            None => Vec::new(),
        };
        let barrels = probes.len();
        let labels = LabelRaster { data: &full.labels, w: full.dw, h: full.dh, cell: full.cell * full.stride as f64, x0: full.x0, y0: full.y0 };
        let f = run(site, net, m, Some(labels), probes)?;
        let built = build_layers(&f, m)?;
        Ok(Some(Check { f, full, barrels, built }))
    }

    /// The run itself (the design storm reads its raster).
    pub fn flow(&self) -> &Flow {
        &self.f
    }

    /// The layer table's reference for the two layers: the second run's.
    pub fn refs(&self) -> HashMap<String, Vec<RefF>> {
        let mut out = HashMap::new();
        for l in &self.built {
            let v = &l.geom;
            let rf = v.features.iter().filter_map(|f| RefF::new(f.kind, f.class, f.label.clone(), v.parts_of(f).iter().map(|p| (v.part(p).to_vec(), p.hole)).collect())).collect();
            out.insert(l.decl.id.clone(), rf);
        }
        out
    }

    /// Is this grid the accumulation's, byte for byte as made again, with the scale and the rectangle it is declared on?
    pub fn valued(&self, v: &Values, bytes: &[u8]) -> bool {
        let again = &self.built[1];
        again.decl.values.as_ref() == Some(v) && again.picture.as_deref() == Some(bytes)
    }

    pub fn check(&self, file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog, origin: [f64; 2], m: &Run) -> R<bool> {
        let mut ok = true;
        let r = &self.f.r;
        println!("\nflow accumulation: the two layers read back from the pack, against the job run again ({:.1} s, D8) and the recorded numbers", self.f.secs);
        let (Some(ds), Some(dr)) = (cat.layers.iter().find(|l| l.id == STREAMS), cat.layers.iter().find(|l| l.id == RASTER)) else {
            println!("  one of the two layers is not in the catalog");
            return Ok(false);
        };
        let mut line = |what: String, pass: bool| {
            println!("  {:<92} {}", what, if pass { "ok" } else { "FAIL" });
            ok &= pass;
        };
        for d in [ds, dr] {
            line(format!("{}: off at first open, under the drainage map's heading", d.id), !d.on && d.sub.as_deref() == Some(SUB));
        }
        let geom = VectorLayer::from_bytes(&file(&ds.chunk)?, origin).map_err(|e| format!("{STREAMS}: {e}"))?;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&file(ds.props.as_deref().unwrap_or(""))?).map_err(|e| format!("{STREAMS}: {e}"))?;
        let f = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap_or(f64::NAN);

        // ---- the recorded numbers
        let barrel: f64 = r.probes.iter().take(self.barrels).map(|p| p.as_ref().map_or(0.0, |p| p.acc_ft2)).sum::<f64>() / SQFT_PER_AC;
        if self.barrels > 0 {
            line(format!("through the impoundment's {} barrels: {barrel:.2} ac (recorded {BARRELS_REC} +/- 0.3)", self.barrels), self.barrels == 2 && (barrel - BARRELS_REC).abs() <= 0.3);
            line(format!("the largest accumulation on the site: {:.2} ac (recorded {MAX_REC} +/- 1)", r.max_acc_ac), (r.max_acc_ac - MAX_REC).abs() <= 1.0);
            let miles = r.stream_length_ft / 5280.0;
            line(format!("the stream network: {miles:.2} mi to order {} (recorded {MILES_REC} +/- 0.05, order {ORDER_REC})", r.max_order), (miles - MILES_REC).abs() <= 0.05 && r.max_order == ORDER_REC);
        }
        line(format!("{} loops, {} flats", r.loops, r.flats), r.loops == 0 && r.flats == 0);

        // ---- the identity with the drainage map (test/kernels.mjs §11.8)
        let a2 = r.cell * r.cell;
        line(format!("what leaves the model is the surveyed ground: {:.0} ft2 of {:.0}", r.exit_total_ft2, r.surveyed_area_ft2), r.exit_total_ft2 == r.surveyed_area_ft2 && r.surveyed_cells == m.r.surveyed);
        let mut worst = 0.0f64;
        let mut outlets = 0;
        for s in self.full.sinks.iter().filter(|s| s.cells > 0) {
            let got = r.by_label.iter().find(|b| b.label == s.label).map_or(0.0, |b| b.area_ft2);
            worst = worst.max((got - s.cells as f64 * a2).abs());
            outlets += 1;
        }
        let same = self.full.sinks.len() == m.r.sinks.len() && self.full.sinks.iter().zip(&m.r.sinks).all(|(a, b)| a.cells == b.cells && a.kind == b.kind);
        line(format!("summed by the drainage map's own label, every outlet's exits are that outlet's catchment: {outlets} outlets, worst difference {worst} ft2"), worst == 0.0 && outlets > 0 && same);

        // ---- every stream row against the second run
        let cut = drawn(&self.f, m);
        let drawn: Vec<_> = cut.iter().map(|d| &r.streams[d.0]).collect();
        let mut bad = 0;
        for ((row, s), d) in rows.iter().zip(&drawn).zip(&cut) {
            if f(row, "across_ponds_ft") != js_to_fixed(d.2, 1) {
                bad += 1;
            }
            if f(row, "order") != s.order as f64 || f(row, "upstream_ac") != js_to_fixed(s.acc_max_ft2 / SQFT_PER_AC, 3) || f(row, "length_ft") != js_to_fixed(s.length_ft, 1) || !(s.acc_max_ft2 >= THRESH_AC * SQFT_PER_AC) {
                bad += 1;
            }
        }
        line(format!("{} stream rows for {} links drawn of {} traced; every one its link's order, area and length, and at or over {THRESH_AC} ac", rows.len(), drawn.len(), r.stream_links), bad == 0 && rows.len() == drawn.len() && geom.features.len() == drawn.len());
        let flows = ds.classes.iter().all(|c| c.stroke.as_ref().is_some_and(|s| s.flow > 0.0));
        let classes: Vec<i32> = drawn.iter().map(|s| s.order).collect();
        line(format!("a class per order ({}), every one running", ds.classes.len()), flows && ds.classes.len() as i32 == classes.iter().copied().max().unwrap_or(1).clamp(1, MAX_ORDER_CLASS) && geom.features.iter().zip(&classes).all(|(g, o)| g.class == order_class(*o)));
        // a stream is drawn from its head down: the area above it never falls along it
        let down = drawn.iter().all(|s| s.acc_max_ft2 >= s.acc_min_ft2);
        line("every link carries at least as much at its foot as at its head".into(), down);
        // no line across a pond: what is drawn and what is left out are the links, and nothing drawn is on water
        let ponds = Water::of(m);
        let len = |p: &[[f64; 2]]| p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>();
        let (mut on_water, mut mids, mut drawn_ft, mut worst) = (0usize, 0usize, 0.0, 0.0f64);
        for (g, d) in geom.features.iter().zip(&cut) {
            let mut here = 0.0;
            for p in geom.parts_of(g) {
                let c = geom.part(&p);
                here += len(c);
                for w in c.windows(2) {
                    mids += 1;
                    on_water += wet(&ponds, [(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5]) as usize;
                }
            }
            drawn_ft += here;
            worst = worst.max((here + d.2 - len(&r.streams[d.0].pts)).abs());
        }
        let across: f64 = cut.iter().map(|d| d.2).sum();
        let whole = r.streams.iter().filter(|s| s.pts.len() >= 2).count() - cut.len();
        line(format!("no stream is drawn across a pond ({} of {OPEN_WATER_AC} ac or more): {on_water} of {mids} drawn segments on one; {drawn_ft:.0} ft drawn + {across:.0} ft across ponds are the links' own lines (worst {worst:.2} ft a link); {whole} links wholly on a pond", ponds.len()), on_water * 200 <= mids && worst <= 1.0 && !ponds.is_empty());

        // ---- the grid, read back
        match &dr.values {
            Some(v) => {
                let bytes = file(&v.chunk)?;
                line(format!("the grid is the raster made again, byte for byte ({} bytes) over {:?}", bytes.len(), v.rect), self.valued(v, &bytes));
                let (size, got) = Values::decode(&bytes).map_err(|e| format!("{GRID}: {e}"))?;
                // which cells are a pond's, and the most that passes through each pond
                let mut pond_of = vec![u32::MAX; got.len()];
                let mut tops: Vec<f64> = Vec::new();
                for (n, w) in Water::of(m).iter().enumerate() {
                    let cells = pond_cells(r, v, w);
                    tops.push(cells.iter().map(|k| r.acc[(r.dh - 1 - k / r.dw) * r.dw + k % r.dw] as f64 / SQFT_PER_AC).fold(0.0, f64::max));
                    for k in cells {
                        pond_of[k] = n as u32;
                    }
                }
                let (mut wrong, mut wet, mut worst, mut levelled) = (0usize, 0usize, 0.0f64, 0usize);
                for j in 0..r.dh {
                    for i in 0..r.dw {
                        let k = (r.dh - 1 - j) * r.dw + i;
                        // off a pond a cell is its block's own value; on one, the pond's
                        let own = r.acc[j * r.dw + i] as f64 / SQFT_PER_AC;
                        let ac = if pond_of[k] == u32::MAX { own } else { tops[pond_of[k] as usize] };
                        levelled += (pond_of[k] != u32::MAX) as usize;
                        let step = got.get(k).copied().unwrap_or(0);
                        wrong += (step != v.step_of(ac)) as usize;
                        if ac > 0.0 {
                            wet += 1;
                            // read back, a value on the scale is its own to half a step
                            if ac >= v.lo && ac <= v.hi {
                                worst = worst.max((v.value_of(step).unwrap_or(f64::NAN) / ac).ln().abs());
                            }
                        }
                    }
                }
                let half = (v.hi / v.lo).ln() / 254.0 / 2.0;
                line(format!("{} x {} cells, {wet} of them ground, north row first; every cell its block's step, and a value read back within {:.2} % (half a step is {:.2} %)", size[0], size[1], worst.exp_m1() * 100.0, half.exp_m1() * 100.0), wrong == 0 && size == [r.dw as u32, r.dh as u32] && size == v.size && worst <= half + 1e-9);
                let herman = tops.iter().cloned().fold(0.0, f64::max);
                line(format!("a pond reads as one value, what passes through it: {levelled} cells of {} ponds; the most through any pond {herman:.2} ac", tops.len()), levelled > 0 && tops.iter().all(|t| *t > 0.0));
                // where the cursor will read it: the largest accumulation on the site, at its own block
                let (mut top, mut at) = (0.0f32, [0.0, 0.0]);
                for j in 0..r.dh {
                    for i in 0..r.dw {
                        if r.acc[j * r.dw + i] > top {
                            (top, at) = (r.acc[j * r.dw + i], [v.rect[0] + (i as f64 + 0.5) * r.d_cell, v.rect[1] + (j as f64 + 0.5) * r.d_cell]);
                        }
                    }
                }
                let read = v.step_at(&got, at[0], at[1]).and_then(|s| v.value_of(s)).unwrap_or(f64::NAN);
                line(format!("read at E {:.0} N {:.0}, where the most ground drains through: {read:.1} ac for {:.2}", at[0], at[1], top as f64 / SQFT_PER_AC), (read / (top as f64 / SQFT_PER_AC)).ln().abs() <= half + 1e-9);
                // the grid's rectangle is the analysis's: a node is the middle of its cell
                let e = rect(r);
                let grid = [r.x0 - r.cell * 0.5, r.y0 - r.cell * 0.5, r.x0 + (r.gw as f64 - 0.5) * r.cell, r.y0 + (r.gh as f64 - 0.5) * r.cell];
                let fits = (0..2).all(|k| e[k] == grid[k]) && (2..4).all(|k| e[k] >= grid[k] && e[k] - grid[k] < r.d_cell);
                line(format!("it lies on the grid it was made on, {} ft a cell", r.d_cell), fits && v.rect == e);
            }
            None => line(format!("{RASTER} declares no values"), false),
        }
        Ok(ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(dw: usize, dh: usize, acc: Vec<f32>) -> AccumResult {
        AccumResult {
            method: AccumMethod::D8, cell: 2.0, stride: 2, dw, dh, d_cell: 4.0, x0: 100.0, y0: 200.0, gw: 2 * dw, gh: 2 * dh,
            acc, sca: Vec::new(), channel_mask: Vec::new(), streams: Vec::new(), stream_count: 0, stream_links: 0, stream_cells: 0, stream_length_ft: 0.0,
            max_order: 0, orders: Vec::new(), threshold_ft2: 0.0, threshold_ac: 0.0, probes: Vec::new(), by_label: Vec::new(), max_acc_ft2: 0.0, max_acc_ac: 0.0,
            surveyed_cells: 0, surveyed_area_ft2: 0.0, exit_total_ft2: 0.0, exit_cells: 0, loops: 0, flats: 0, pond_sinks: 0, pipe_cells: 0, conduits: 0,
        }
    }

    /// A tilted plane four nodes square: ground with no pond on it.
    fn flat() -> sbmm_kernels::Grid {
        sbmm_kernels::Grid { x0: 0.0, y0: 0.0, cell: 2.0, w: 4, h: 4, i0: 0, j0: 0, sw: 4, sh: 4, z: (0..16).map(|k| 100.0 + (k % 4) as f32).collect() }
    }

    #[test]
    fn the_scale_is_the_current_apps_colours_at_the_strength_it_lays_them_on() {
        let v = scale(&result(1, 1, vec![0.0]));
        assert!((v.lo, v.hi, v.log) == (0.02, 1000.0, true));
        assert!(v.step_of(197.82) < 255 && (v.value_of(v.step_of(197.82)).unwrap() / 197.82).ln().abs() < 0.022, "the site's largest is on the scale");
        let c = v.colours();
        // the stops are RAMP's, hillslopes translucent (90 of 255), channels nearly opaque (240)
        assert_eq!(c[1], [30, 52, 74, 90]);
        assert_eq!(c[v.step_of(2.0) as usize], [79, 206, 155, 155]);
        assert_eq!((c[v.step_of(200.0) as usize], c[255]), ([232, 115, 74, 240], [232, 115, 74, 240]), "the last colour, and on past it");
        // the strength stops rising at 10^1.61 = 40.7 ac, where the colour is still on its way to the last stop
        assert_eq!(v.stops.len(), RAMP.len() + 1);
        let knee = c[v.step_of(40.74) as usize];
        assert!(knee[3] == 240 && knee[0] > 232 && knee[0] < 242, "{knee:?}");
        assert_eq!(c[v.step_of(100.0) as usize][3], 240);
        // and between stops it is the app's own interpolation, to a rounding
        for ac in [0.05f64, 0.7, 5.0, 12.0, 30.0, 90.0] {
            let t = ac.log10();
            let got = c[v.step_of(ac) as usize];
            assert!((got[3] as f64 - strength(t)).abs() <= 1.5, "{ac} ac: strength {} for {}", got[3], strength(t));
        }
        assert!(v.stops.windows(2).all(|w| w[1].at > w[0].at));
    }

    #[test]
    fn a_grid_reads_back_as_the_steps_it_was_made_of() {
        let (dw, dh) = (5usize, 3usize);
        let acc: Vec<f32> = (0..dw * dh).map(|k| if k % 4 == 0 { 0.0 } else { (k as f64 * 0.7 * SQFT_PER_AC) as f32 }).collect();
        let r = result(dw, dh, acc.clone());
        let v = scale(&r);
        // (no ponds: a run with none is all this needs)
        let none = Run { r: sbmm_kernels::drainage::drainage(&sbmm_kernels::drainage::DrainageJob::new(&flat())), cds: Vec::new(), links: Vec::new(), cell: 2.0, w: 4, h: 4, secs: 0.0 };
        let (grid, levelled) = steps(&r, &v, &none);
        assert_eq!(levelled, 0);
        let (size, got) = Values::decode(&v.encode(&grid)).unwrap();
        assert_eq!(size, [5, 3]);
        for j in 0..dh {
            for i in 0..dw {
                assert_eq!(got[(dh - 1 - j) * dw + i], v.step_of(acc[j * dw + i] as f64 / SQFT_PER_AC), "the south row is the grid's last");
            }
        }
        assert_eq!(v.rect, [99.0, 199.0, 119.0, 211.0]);
        // the block one in from the south-west corner, read where the engine will read it
        assert_eq!(v.step_at(&got, 105.0, 201.0), Some(v.step_of(0.7)));
    }

    #[test]
    fn the_cells_of_a_pond_are_found_by_their_middles() {
        // a grid 5 x 3 of 4-ft cells from (99, 199); a pond over its middle column and a half
        let r = result(5, 3, vec![1.0; 15]);
        let v = scale(&r);
        let pond = Water { bbox: [106.0, 199.0, 113.0, 211.0], rings: vec![vec![[106.0, 199.0], [113.0, 199.0], [113.0, 211.0], [106.0, 211.0], [106.0, 199.0]]] };
        // middles at x = 101, 105, 109, 113, 117: only 109 is inside (113 is on the edge, outside)
        let mut cells = pond_cells(&r, &v, &pond);
        cells.sort();
        assert_eq!(cells, vec![2, 7, 12], "the middle column, every row");
        // a cell with no value is not the pond's
        let mut acc = vec![1.0; 15];
        acc[2] = 0.0;
        let dry = result(5, 3, acc);
        assert_eq!(pond_cells(&dry, &v, &pond).len(), 2);
    }

    #[test]
    fn a_line_is_cut_at_a_ponds_edge_and_what_is_left_out_is_measured() {
        // a square pond 100 ft across with an island in its middle
        let sq = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b], [a, a]];
        let pond = Water { bbox: [100.0, 100.0, 200.0, 200.0], rings: vec![sq(100.0, 200.0), sq(140.0, 160.0)] };
        let ponds = [pond];
        // straight through the middle: ground, water, the island, water, ground
        let (runs, out) = on_ground(&[[0.0, 150.0], [300.0, 150.0]], &ponds);
        assert_eq!(runs.len(), 3);
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(near(runs[0][0][0], 0.0) && near(runs[0][1][0], 100.0), "to the shore: {:?}", runs[0]);
        assert!(near(runs[1][0][0], 140.0) && near(runs[1][1][0], 160.0), "the island: {:?}", runs[1]);
        assert!(near(runs[2][0][0], 200.0) && near(runs[2][1][0], 300.0), "from the far shore: {:?}", runs[2]);
        assert!(near(out, 80.0), "40 ft of water either side of the island, {out}");
        // a line that never meets water is itself
        let dry = vec![[0.0, 0.0], [50.0, 10.0], [90.0, 90.0]];
        assert_eq!(on_ground(&dry, &ponds), (vec![dry.clone()], 0.0));
        // one that never leaves it is nothing
        let (runs, out) = on_ground(&[[110.0, 110.0], [130.0, 110.0], [130.0, 130.0]], &ponds);
        assert!(runs.is_empty() && near(out, 40.0));
        // a bend on the ground stays a vertex; a bend in the water is gone
        let (runs, _) = on_ground(&[[0.0, 50.0], [50.0, 50.0], [50.0, 120.0], [120.0, 120.0], [120.0, 50.0], [0.0, 60.0]], &ponds);
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].len(), runs[1].len()), (4, 3));
        assert!(near(runs[0][3][0], 100.0) && near(runs[0][3][1], 120.0), "in at the west shore: {:?}", runs[0]);
        assert!(near(runs[1][0][0], 120.0) && near(runs[1][0][1], 100.0), "out at the south shore: {:?}", runs[1]);
    }
}
