//! `runoff` — v14 Phase 2, the design storm (docs/V14_PHASE2_RUNOFF_SPEC.md),
//! and the level-pool routing `js/runoff.js` does on its main thread.
//!
//! The kernel is pure arithmetic over two rasters and a list: no terrain is
//! read, no descent is run and nothing is routed. The label raster says which
//! cell belongs to which catchment, the cover raster says what is on it, and
//! everything else is TR-55 / NEH-630 arithmetic: per catchment the area by
//! cover class, the composite curve number, the runoff depth and volume, the
//! TR-55 time of concentration along Phase 1's longest flow path, the Rational
//! peak, and the SCS unit hydrograph with the storm convolved through it.
//!
//! The AREA of a catchment is Phase 1's own full-resolution count; only the
//! class SHARES come from the label raster. When the host hands in the flow
//! accumulation raster, TR-55's channel-flow test reads the upstream area off
//! it; without one the v14 proxy (the catchment's area times the fraction of
//! the path above the point) stands, and `assumptions.upstream_area` says which.
//!
//! The JavaScript is the reference, corners included: every loop, every order
//! of accumulation, `Math.round`, `toFixed`, `x || y` and V8's own `Math.exp`,
//! `Math.log` and `Math.pow` (see `geom::js_exp`) are carried over as written.
//!
//! [`route_one`] is `js/runoff.js` `routeOne`: Modified Puls over the
//! `overtop` kernel's stage table, the step solved by bisection, a
//! broad-crested weir over the rim and a conduit that passes its inflow once
//! the level reaches it.

use crate::accum::LabelRaster;
use crate::geom::{js_exp, js_log, js_pow};
use crate::{js_round, js_to_fixed, point_in_poly};
use std::collections::BTreeMap;

/// The gamma shape whose dimensionless integral is 4/3, i.e. peak rate factor
/// 484 in English units (`UH_SHAPE`).
pub const UH_SHAPE: f64 = 3.6969;
const ACRE: f64 = 43560.0;

/// `x || y` for a number: `y` when `x` is 0, -0 or NaN.
#[inline]
fn js_or(x: f64, y: f64) -> f64 { if x == 0.0 || x.is_nan() { y } else { x } }

/// `Math.max(a, b)`: NaN when either is, and +0 over -0.
#[inline]
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { return f64::NAN; }
    if a == 0.0 && b == 0.0 { return if a.is_sign_negative() { b } else { a }; }
    if a > b { a } else { b }
}

/// `Math.min(a, b)`: NaN when either is, and -0 under +0.
#[inline]
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { return f64::NAN; }
    if a == 0.0 && b == 0.0 { return if a.is_sign_negative() { a } else { b }; }
    if a < b { a } else { b }
}

/// The land-cover raster (`job.cover`): one class id per cell, row-major,
/// south-up, positioned by its own south-west node.
#[derive(Clone, Copy, Debug)]
pub struct CoverRaster<'a> {
    pub data: &'a [u8],
    pub w: usize,
    pub h: usize,
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
}

/// The flow-accumulation display raster (`job.accum`): square feet per cell,
/// decimated by the maximum over each block, south-up.
#[derive(Clone, Copy, Debug)]
pub struct AccumRaster<'a> {
    pub data: &'a [f32],
    pub w: usize,
    pub h: usize,
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
}

/// One cover class, as `data/cover.json` and the dialog describe it.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverClass {
    pub id: usize,
    pub key: String,
    /// The curve number per hydrologic soil group letter (`cn: {C, D}`); a
    /// letter mapped to `None` is the JavaScript's `null`. `None` as a whole
    /// is a class with no `cn` record.
    pub cn: Option<BTreeMap<String, Option<f64>>>,
    /// The class's own HSG letter; `None` (or an empty string) reads as "C".
    pub hsg: Option<String>,
    /// The Rational runoff coefficient (`c`).
    pub c: Option<f64>,
    /// Manning's n for sheet flow (`n_sheet`); `None` reads as 0.15.
    pub n_sheet: Option<f64>,
    /// A paved surface: TR-55's paved shallow-concentrated velocity.
    pub paved: bool,
}

/// A "draw a cover area" override (`job.overrides[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct CoverOverride {
    pub ring: Vec<[f64; 2]>,
    /// The class every point inside takes.
    pub cls: i64,
}

/// One catchment handed to the kernel (`job.catchments[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RunoffCatchment {
    /// The value the label raster carries for it.
    pub label: i64,
    /// `None` or empty: the label, written as a number.
    pub name: Option<String>,
    pub kind: Option<String>,
    /// Phase 1's own area; `None` or not positive means the sampled one.
    pub area_ft2: Option<f64>,
    /// The longest flow path, `[x, y, z]`, upstream first.
    pub path: Vec<[f64; 3]>,
}

/// A temporal distribution: the cumulative fraction `f` at hour `t_h`.
#[derive(Clone, Debug, PartialEq)]
pub struct Distribution {
    pub t_h: Vec<f64>,
    pub f: Vec<f64>,
}

/// The design storm (`job.storm`). Where the JavaScript reads `v || default`,
/// a 0 or NaN here is the default.
#[derive(Clone, Debug, PartialEq)]
pub struct Storm {
    pub name: Option<String>,
    /// `P_in`, the 24-hour (or `duration_h`) depth; 0 when absent.
    pub p_in: f64,
    /// 24 when 0 or NaN.
    pub duration_h: f64,
    /// The time step asked for, minutes; 6 when 0 or NaN.
    pub dt_min: f64,
    /// `None` (or fewer than two points) is a uniform storm, `{t_h:[0,24], f:[0,1]}`.
    pub dist: Option<Distribution>,
    /// `distName`, echoed into the result.
    pub dist_name: Option<String>,
}

/// A runoff job, with the JavaScript's defaults from [`RunoffJob::new`].
#[derive(Clone, Debug)]
pub struct RunoffJob<'a> {
    /// Phase 1's label raster (`labels`).
    pub labels: LabelRaster<'a>,
    pub cover: Option<CoverRaster<'a>>,
    /// `accum`: when present the channel test reads the upstream area off it.
    pub accum: Option<AccumRaster<'a>>,
    pub classes: Vec<CoverClass>,
    /// The dialog's HSG override per class id (`hsgOf`); an empty letter is no override.
    pub hsg_of: BTreeMap<usize, String>,
    pub overrides: Vec<CoverOverride>,
    pub catchments: Vec<RunoffCatchment>,
    pub storm: Storm,
    /// The ARI's own depth-duration curve, `[hours, inches]` (`idf`).
    pub idf: Vec<[f64; 2]>,
    /// The 2-year 24-hour depth (`P2_24_in`, 3.3).
    pub p2_24_in: f64,
    /// The class a cell with no cover takes (`defaultClass`, -1 = none).
    pub default_class: i64,
    /// `sheetMax_ft` (100).
    pub sheet_max_ft: f64,
    /// `channelStart_ac` (5).
    pub channel_start_ac: f64,
    /// `channelN` (0.035).
    pub channel_n: f64,
    /// `channelR_ft` (1.0).
    pub channel_r_ft: f64,
    /// `minTc_min` (6).
    pub min_tc_min: f64,
    /// `rationalMaxAc` (200).
    pub rational_max_ac: f64,
    /// `uhShape` ([`UH_SHAPE`]).
    pub uh_shape: f64,
}

impl<'a> RunoffJob<'a> {
    pub fn new(labels: LabelRaster<'a>) -> RunoffJob<'a> {
        RunoffJob {
            labels, cover: None, accum: None, classes: Vec::new(), hsg_of: BTreeMap::new(),
            overrides: Vec::new(), catchments: Vec::new(),
            storm: Storm { name: None, p_in: 0.0, duration_h: 24.0, dt_min: 6.0, dist: None, dist_name: None },
            idf: Vec::new(), p2_24_in: 3.3, default_class: -1, sheet_max_ft: 100.0, channel_start_ac: 5.0,
            channel_n: 0.035, channel_r_ft: 1.0, min_tc_min: 6.0, rational_max_ac: 200.0, uh_shape: UH_SHAPE,
        }
    }
}

/// One cover class's share of a catchment.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassShare {
    pub id: usize,
    /// The class's key, or its id written out when the table has no such class.
    pub key: String,
    pub frac: f64,
    pub area_ac: f64,
    /// `None` where the class has no curve number for its letter.
    pub cn: Option<f64>,
    pub hsg: String,
}

/// TR-55's three flow regimes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowMode { Sheet, Shallow, Channel }

impl FlowMode {
    pub fn as_str(&self) -> &'static str {
        match self { FlowMode::Sheet => "sheet", FlowMode::Shallow => "shallow", FlowMode::Channel => "channel" }
    }
}

/// One time-of-concentration segment (`tcSegments[k]`), rounded as the card prints it.
#[derive(Clone, Debug, PartialEq)]
pub struct TcSegment {
    pub kind: FlowMode,
    pub length_ft: f64,
    pub slope_pct: f64,
    /// Manning's n, for sheet flow only.
    pub n: Option<f64>,
    /// The velocity, for shallow and channel flow only.
    pub v_fps: Option<f64>,
    pub t_min: f64,
    /// The cover class's key at the segment's first stretch.
    pub cover: Option<String>,
    /// Where along the path the segment ends.
    pub at_ft: f64,
    /// The upstream area last read (`up_ac`); `None` before any stretch.
    pub up_ac: Option<f64>,
}

/// A hydrograph on the kernel's one time base, cfs per step.
#[derive(Clone, Debug, PartialEq)]
pub struct Hydrograph {
    pub dt_min: f64,
    pub q: Vec<f64>,
}

/// One catchment's design storm (`result.catchments[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct CatchmentRunoff {
    pub label: i64,
    pub name: String,
    pub kind: Option<String>,
    /// Label-raster cells counted with a cover class.
    pub cells: usize,
    /// `sampled_ft2`: those cells' area.
    pub sampled_ft2: f64,
    pub area_ft2: f64,
    pub area_ac: f64,
    /// Largest share first.
    pub classes: Vec<ClassShare>,
    /// The composite curve number; NaN where no class has one.
    pub cn: f64,
    /// `rationalC`.
    pub rational_c: f64,
    /// `S_in`.
    pub s_in: f64,
    /// `Ia_in`.
    pub ia_in: f64,
    /// `Q_in`, the runoff depth.
    pub q_in: f64,
    pub volume_ft3: f64,
    pub volume_acft: f64,
    pub tc_min: f64,
    /// `tcSegments`.
    pub tc_segments: Vec<TcSegment>,
    /// `tcAccum`: the channel test read the accumulation raster.
    pub tc_accum: bool,
    /// `pathLen_ft`.
    pub path_len_ft: f64,
    /// `i_inhr`: the Rational intensity at Tc.
    pub i_inhr: Option<f64>,
    pub i_extrapolated: bool,
    /// `qRational_cfs`: `None` above the area limit (or with no IDF curve).
    pub q_rational_cfs: Option<f64>,
    /// `rationalLimit_ac`.
    pub rational_limit_ac: f64,
    pub tp_h: f64,
    /// `qUH_cfs`: 484·A·Q/Tp.
    pub q_uh_cfs: f64,
    /// `qPeak_cfs`: the convolved storm's peak.
    pub q_peak_cfs: f64,
    /// `tPeak_h`.
    pub t_peak_h: f64,
    /// `hydro` (its `t0_h` is always 0).
    pub hydro: Hydrograph,
    /// `uh`, normalised to one inch over the catchment.
    pub uh: Hydrograph,
    pub excess_in: f64,
}

/// The site total (`result.totals`).
#[derive(Clone, Debug, PartialEq)]
pub struct RunoffTotals {
    pub area_ft2: f64,
    pub area_ac: f64,
    /// Area-weighted, to one decimal; NaN with no area.
    pub cn: f64,
    pub volume_ft3: f64,
    pub volume_acft: f64,
    /// `qPeak_cfs`.
    pub q_peak_cfs: f64,
    /// `tPeak_h`.
    pub t_peak_h: f64,
    /// The plain sum of the catchment hydrographs; `None` with no catchments.
    pub hydro: Option<Hydrograph>,
}

/// The storm as the result echoes it (`result.storm`).
#[derive(Clone, Debug, PartialEq)]
pub struct StormRecord {
    pub name: Option<String>,
    pub p_in: f64,
    pub duration_h: f64,
    /// The one time base, to four places.
    pub dt_min: f64,
    /// `distribution`.
    pub distribution: Option<String>,
}

/// Which upstream area the channel test used (`assumptions.upstreamArea`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpstreamArea { Accumulation, PathProxy }

impl UpstreamArea {
    pub fn as_str(&self) -> &'static str {
        match self {
            UpstreamArea::Accumulation => "flow accumulation (v19 Phase 3)",
            UpstreamArea::PathProxy => "linear in path length (v14 Phase 2 approximation)",
        }
    }
}

/// The rulings the card prints (`result.assumptions`).
#[derive(Clone, Debug, PartialEq)]
pub struct Assumptions {
    pub sheet_max_ft: f64,
    pub channel_start_ac: f64,
    pub channel_n: f64,
    pub channel_r_ft: f64,
    pub min_tc_min: f64,
    pub rational_max_ac: f64,
    /// The letter each class id was read with.
    pub hsg: Vec<String>,
    /// `idf_min_h` / `idf_max_h`: the tabulated durations; NaN with no curve.
    pub idf_min_h: f64,
    pub idf_max_h: f64,
    pub upstream_area: UpstreamArea,
}

/// What [`runoff`] returns.
#[derive(Clone, Debug, PartialEq)]
pub struct RunoffResult {
    pub catchments: Vec<CatchmentRunoff>,
    pub totals: RunoffTotals,
    /// The label raster's cell.
    pub cell: f64,
    /// Its cell count.
    pub cells: usize,
    pub storm: StormRecord,
    /// `P2_24_in`.
    pub p2_24_in: f64,
    /// `uhShape`.
    pub uh_shape: f64,
    pub assumptions: Assumptions,
}

/// The Tc walk's running record: the segments pushed so far and their sum.
struct Seg<'c> {
    segs: Vec<TcSegment>,
    tc_h: f64,
    by_id: &'c [Option<&'c CoverClass>],
}

/// `runoffJob`: the design storm over the catchments.
pub fn runoff(job: &RunoffJob) -> RunoffResult {
    let lab = &job.labels;
    let (lw, lh, lcell, lx0, ly0) = (lab.w, lab.h, lab.cell, lab.x0, lab.y0);
    let acc = job.accum;
    let acc_at = |x: f64, y: f64| -> f64 {
        let a = match acc { Some(a) => a, None => return f64::NAN };
        let ai = js_round((x - a.x0) / a.cell);
        let aj = js_round((y - a.y0) / a.cell);
        if ai < 0.0 || aj < 0.0 || ai >= a.w as f64 || aj >= a.h as f64 { return f64::NAN; }
        let v = a.data[aj as usize * a.w + ai as usize] as f64;
        if v > 0.0 { v } else { f64::NAN }
    };

    // the class table, indexed by id (a later duplicate id wins)
    let mut n_cls = 0usize;
    for c in &job.classes { if c.id + 1 > n_cls { n_cls = c.id + 1; } }
    let mut by_id: Vec<Option<&CoverClass>> = vec![None; n_cls];
    for c in &job.classes { by_id[c.id] = Some(c); }

    // the HSG letter each class is read with
    let mut hsg: Vec<String> = Vec::with_capacity(n_cls);
    for k in 0..n_cls {
        let mut h = match by_id[k] {
            Some(c) => match &c.hsg { Some(s) if !s.is_empty() => s.clone(), _ => "C".to_string() },
            None => "C".to_string(),
        };
        if let Some(o) = job.hsg_of.get(&k) { if !o.is_empty() { h = o.clone(); } }
        hsg.push(h);
    }
    let cn_of = |cls: usize| -> f64 {
        let c = match by_id[cls] { Some(c) => c, None => return f64::NAN };
        let t = match &c.cn { Some(t) => t, None => return f64::NAN };
        match t.get(&hsg[cls]) { Some(Some(v)) => *v, _ => f64::NAN }
    };

    // the catchments, indexed by label (a later duplicate label wins)
    let cats = &job.catchments;
    let mut cat_of: BTreeMap<i64, usize> = BTreeMap::new();
    for (k, c) in cats.iter().enumerate() { cat_of.insert(c.label, k); }
    let mut cells = vec![0usize; cats.len()];
    let mut counts = vec![vec![0f64; n_cls]; cats.len()];

    // the override rings with their boxes
    let ov = &job.overrides;
    let ov_bb: Vec<[f64; 4]> = ov.iter().map(|o| {
        let (mut bx0, mut by0, mut bx1, mut by1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &o.ring {
            if p[0] < bx0 { bx0 = p[0]; }
            if p[0] > bx1 { bx1 = p[0]; }
            if p[1] < by0 { by0 = p[1]; }
            if p[1] > by1 { by1 = p[1]; }
        }
        [bx0, by0, bx1, by1]
    }).collect();
    // the class at a point: the cover raster, then any override drawn over it
    let cover_at = |x: f64, y: f64| -> i64 {
        let mut c: i64 = -1;
        if let Some(cv) = job.cover {
            let ii = js_round((x - cv.x0) / cv.cell);
            let jj = js_round((y - cv.y0) / cv.cell);
            if ii >= 0.0 && jj >= 0.0 && ii < cv.w as f64 && jj < cv.h as f64 {
                c = cv.data[jj as usize * cv.w + ii as usize] as i64;
            }
        }
        for q in (0..ov.len()).rev() {
            let b = ov_bb[q];
            if x < b[0] || x > b[2] || y < b[1] || y > b[3] { continue; }
            if point_in_poly(x, y, &ov[q].ring) { return ov[q].cls; }
        }
        c
    };
    let def_cls = job.default_class;
    let ncls_i = n_cls as i64;

    // ---- 1. the area by cover class, per catchment (the last label looked
    // up is remembered: neighbouring cells nearly always share one)
    let mut last: (i32, Option<usize>) = (i32::MIN, None);
    for j in 0..lh {
        let y = ly0 + j as f64 * lcell;
        for i in 0..lw {
            let lv = lab.data[j * lw + i];
            if lv < 0 { continue; }
            if lv != last.0 { last = (lv, cat_of.get(&(lv as i64)).copied()); }
            let ck = match last.1 { Some(k) => k, None => continue };
            let mut cls = cover_at(lx0 + i as f64 * lcell, y);
            if cls < 0 || cls >= ncls_i || cls == 0 { cls = if def_cls >= 0 { def_cls } else { cls }; }
            if cls < 0 || cls >= ncls_i { continue; }
            cells[ck] += 1;
            counts[ck][cls as usize] += 1.0;
        }
    }

    // ---- 2. the storm
    let st = &job.storm;
    let p = js_or(st.p_in, 0.0);
    let dur_h = js_or(st.duration_h, 24.0);
    let mut dt_min = js_or(st.dt_min, 6.0);
    let uniform = Distribution { t_h: vec![0.0, 24.0], f: vec![0.0, 1.0] };
    let d = match &st.dist { Some(d) if d.t_h.len() >= 2 => d, _ => &uniform };
    let d_last = d.t_h[d.t_h.len() - 1];
    let d_span = d_last - d.t_h[0];
    let f_last = || d.f[d.f.len() - 1];
    // the distribution's time axis is scaled to the storm's own duration
    let frac_at = |t_h: f64| -> f64 {
        let u = d.t_h[0] + (t_h / dur_h) * d_span;
        if u <= d.t_h[0] { return d.f[0]; }
        if u >= d_last { return f_last(); }
        for q in 1..d.t_h.len() {
            if u <= d.t_h[q] {
                let t = (u - d.t_h[q - 1]) / js_or(d.t_h[q] - d.t_h[q - 1], 1e-9);
                return d.f[q - 1] + t * (d.f[q] - d.f[q - 1]);
            }
        }
        f_last()
    };

    // the depth at a duration, log-log over the ARI's own curve (a stable sort)
    let mut idf = job.idf.clone();
    idf.sort_by(|a, b| {
        let dd = a[0] - b[0];
        if dd < 0.0 { std::cmp::Ordering::Less } else if dd > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
    });
    let depth_at = |dh: f64| -> f64 {
        if idf.is_empty() { return f64::NAN; }
        if idf.len() == 1 { return idf[0][1]; }
        let (mut a, mut b) = (idf[0], idf[idf.len() - 1]);
        for q in 1..idf.len() {
            if dh <= idf[q][0] { a = idf[q - 1]; b = idf[q]; break; }
            if q == idf.len() - 1 { a = idf[q - 1]; b = idf[q]; }
        }
        let la = js_log(a[0]);
        let lb = js_log(b[0]);
        let t = (js_log(js_max(dh, 1e-6)) - la) / js_or(lb - la, 1e-9);
        js_exp(js_log(a[1]) + t * (js_log(b[1]) - js_log(a[1])))
    };
    let idf_min = if idf.is_empty() { f64::NAN } else { idf[0][0] };
    let idf_max = if idf.is_empty() { f64::NAN } else { idf[idf.len() - 1][0] };

    // ---- 3. per catchment
    let sheet_max = job.sheet_max_ft;
    let ch_start = job.channel_start_ac;
    let ch_n = job.channel_n;
    let ch_r = job.channel_r_ft;
    let min_tc = job.min_tc_min;
    let max_ac = job.rational_max_ac;
    let p2 = job.p2_24_in;
    let m = job.uh_shape;
    let a2 = lcell * lcell;

    let mut out: Vec<CatchmentRunoff> = Vec::with_capacity(cats.len());
    let mut tc_hs: Vec<f64> = Vec::with_capacity(cats.len());
    for (k, src) in cats.iter().enumerate() {
        let ocells = cells[k];
        let sampled = ocells as f64 * a2;
        let area = match src.area_ft2 { Some(a) if a > 0.0 => a, _ => sampled };
        let area_ac = area / ACRE;

        let (mut cn, mut cr, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
        let mut classes: Vec<ClassShare> = Vec::new();
        for ci in 0..n_cls {
            let cnt = counts[k][ci];
            if cnt == 0.0 { continue; }
            let frac = cnt / js_max(1.0, ocells as f64);
            let cv = cn_of(ci);
            classes.push(ClassShare {
                id: ci, key: by_id[ci].map_or_else(|| ci.to_string(), |c| c.key.clone()), frac,
                area_ac: frac * area_ac, cn: if cv.is_nan() { None } else { Some(cv) }, hsg: hsg[ci].clone(),
            });
            if !cv.is_nan() { cn += frac * cv; wsum += frac; }
            if let Some(Some(c)) = by_id[ci].map(|c| c.c) { cr += frac * c; }
        }
        // b.frac - a.frac, stable
        classes.sort_by(|a, b| {
            let dd = b.frac - a.frac;
            if dd < 0.0 { std::cmp::Ordering::Less } else if dd > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
        });
        let ocn = if wsum > 0.0 { cn / wsum } else { f64::NAN };

        let s = if ocn.is_nan() { f64::NAN } else { 1000.0 / ocn - 10.0 };
        let ia = 0.2 * s;
        let q_in = if p > ia && !s.is_nan() { (p - ia) * (p - ia) / (p + 0.8 * s) } else { 0.0 };
        let volume_ft3 = q_in / 12.0 * area;

        // ---- time of concentration, TR-55 chapter 3
        let path = &src.path;
        let mut sg = Seg { segs: Vec::new(), tc_h: 0.0, by_id: &by_id };
        let mut cum: Vec<f64> = vec![0.0];
        for q2 in 1..path.len() {
            let dx = path[q2][0] - path[q2 - 1][0];
            let dy = path[q2][1] - path[q2 - 1][1];
            cum.push(cum[q2 - 1] + (dx * dx + dy * dy).sqrt());
        }
        let path_ft = cum[cum.len() - 1];
        if path.len() >= 2 && path_ft > 0.0 {
            let mut mode = FlowMode::Sheet;
            let (mut seg_l, mut seg_dz, mut seg_cls) = (0.0f64, 0.0f64, -1i64);
            let mut up_ac_at: Option<f64> = None;
            let push = |sg: &mut Seg, md: FlowMode, len: f64, dz: f64, cls: i64, end_d: f64, up_ac_at: Option<f64>| {
                sg.push(md, len, dz, cls, end_d, up_ac_at, p2, ch_n, ch_r);
            };
            for q2 in 1..path.len() {
                let dd = cum[q2] - cum[q2 - 1];
                if dd <= 0.0 { continue; }
                let up_ft = cum[q2 - 1];
                let up_acc = acc_at(path[q2 - 1][0], path[q2 - 1][1]);
                let up_ac = if up_acc.is_nan() { area_ac * (up_ft / path_ft) } else { up_acc / ACRE };
                let md2 = if up_ft < sheet_max { FlowMode::Sheet }
                          else if up_ac > ch_start { FlowMode::Channel } else { FlowMode::Shallow };
                up_ac_at = Some(up_ac);
                let mut cls2 = cover_at(path[q2 - 1][0], path[q2 - 1][1]);
                if cls2 < 0 { cls2 = def_cls; }
                // a sheet-flow stretch is cut at sheetMax exactly
                if md2 == FlowMode::Sheet && up_ft + dd > sheet_max {
                    let head = sheet_max - up_ft;
                    let zmid = path[q2 - 1][2] + (path[q2][2] - path[q2 - 1][2]) * (head / dd);
                    if mode != md2 && seg_l > 0.0 {
                        push(&mut sg, mode, seg_l, seg_dz, seg_cls, cum[q2 - 1], up_ac_at);
                        seg_l = 0.0; seg_dz = 0.0;
                    }
                    seg_cls = cls2;
                    seg_l += head;
                    seg_dz += zmid - path[q2 - 1][2];
                    push(&mut sg, FlowMode::Sheet, seg_l, seg_dz, seg_cls, sheet_max, up_ac_at);
                    seg_l = dd - head;
                    seg_dz = path[q2][2] - zmid;
                    // the JavaScript decides the rest of this stretch with the
                    // path-length proxy, accumulation raster or not
                    mode = if area_ac * (sheet_max / path_ft) > ch_start { FlowMode::Channel } else { FlowMode::Shallow };
                    seg_cls = cls2;
                    continue;
                }
                if md2 != mode && seg_l > 0.0 {
                    push(&mut sg, mode, seg_l, seg_dz, seg_cls, cum[q2 - 1], up_ac_at);
                    seg_l = 0.0; seg_dz = 0.0;
                }
                mode = md2;
                if seg_l == 0.0 { seg_cls = cls2; }
                seg_l += dd;
                seg_dz += path[q2][2] - path[q2 - 1][2];
            }
            if seg_l > 0.0 { push(&mut sg, mode, seg_l, seg_dz, seg_cls, path_ft, up_ac_at); }
        }
        let mut tc_h = sg.tc_h;
        if !(tc_h > 0.0) { tc_h = min_tc / 60.0; }
        if tc_h * 60.0 < min_tc { tc_h = min_tc / 60.0; }

        // ---- Rational
        let (mut i_inhr, mut extrap) = (f64::NAN, false);
        if !idf.is_empty() {
            let dur = js_max(tc_h, 1.0 / 60.0);
            extrap = dur < idf_min - 1e-9 || dur > idf_max + 1e-9;
            i_inhr = depth_at(dur) / dur;
        }
        let rational_c = cr;
        out.push(CatchmentRunoff {
            label: src.label,
            name: match &src.name { Some(n) if !n.is_empty() => n.clone(), _ => src.label.to_string() },
            kind: match &src.kind { Some(n) if !n.is_empty() => Some(n.clone()), _ => None },
            cells: ocells, sampled_ft2: sampled, area_ft2: area, area_ac, classes, cn: ocn, rational_c,
            s_in: s, ia_in: ia, q_in, volume_ft3, volume_acft: volume_ft3 / ACRE,
            tc_min: js_to_fixed(tc_h * 60.0, 1), tc_segments: sg.segs, tc_accum: acc.is_some(),
            path_len_ft: js_to_fixed(path_ft, 1),
            i_inhr: if i_inhr.is_nan() { None } else { Some(js_to_fixed(i_inhr, 3)) },
            i_extrapolated: extrap,
            q_rational_cfs: if area_ac <= max_ac && !i_inhr.is_nan() { Some(js_to_fixed(rational_c * i_inhr * area_ac, 1)) } else { None },
            rational_limit_ac: max_ac,
            tp_h: 0.0, q_uh_cfs: 0.0, q_peak_cfs: 0.0, t_peak_h: 0.0,
            hydro: Hydrograph { dt_min: 0.0, q: Vec::new() }, uh: Hydrograph { dt_min: 0.0, q: Vec::new() },
            excess_in: 0.0,
        });
        tc_hs.push(tc_h);
    }

    // ---- 3b. ONE time base for every hydrograph: no coarser than the step
    // asked for, nor than a tenth of the shortest Tp on the site
    let mut dt_h = dt_min / 60.0;
    let mut min_tp = f64::INFINITY;
    for &tc in &tc_hs {
        let tpk = dt_h / 2.0 + 0.6 * tc;
        if tpk < min_tp { min_tp = tpk; }
    }
    if min_tp.is_finite() { dt_h = js_min(dt_h, js_max(0.2 / 60.0, min_tp / 10.0)); }
    dt_min = js_to_fixed(dt_h * 60.0, 4);
    let n_storm = js_max(1.0, js_round(dur_h / dt_h)) as usize;

    let mut total: Option<Vec<f64>> = None;
    for (k, o) in out.iter_mut().enumerate() {
        let tc_h2 = tc_hs[k];
        let (s2, ia2) = (o.s_in, o.ia_in);
        let tp = dt_h / 2.0 + 0.6 * tc_h2; // NRCS: D/2 + lag
        let n_uh = js_max(2.0, ((5.0 * tp) / dt_h).ceil() + 1.0) as usize;
        let mut uh = vec![0f64; n_uh];
        let mut usum = 0.0;
        for (q2, v) in uh.iter_mut().enumerate() {
            let u = (q2 as f64 * dt_h) / tp;
            *v = js_pow(u, m) * js_exp(m * (1.0 - u));
            usum += *v;
        }
        // one inch over the catchment, in cfs·h
        let vol_per_in = o.area_ac * (43560.0 / 12.0 / 3600.0);
        let scale = if usum > 0.0 { vol_per_in / (usum * dt_h) } else { 0.0 };
        for v in uh.iter_mut() { *v *= scale; }
        o.tp_h = js_to_fixed(tp, 3);
        o.q_uh_cfs = js_to_fixed(484.0 * (o.area_ac / 640.0) * o.q_in / tp, 1);

        // cumulative excess through the storm, then convolve the increments
        let nq = n_storm + n_uh + 1;
        let mut q = vec![0f64; nq];
        let mut prev_q = 0.0;
        let mut excess = vec![0f64; n_storm + 1];
        for q2 in 1..=n_storm {
            let pt = p * frac_at(q2 as f64 * dt_h);
            let qt = if pt > ia2 && !s2.is_nan() { (pt - ia2) * (pt - ia2) / (pt + 0.8 * s2) } else { 0.0 };
            excess[q2] = qt - prev_q;
            prev_q = qt;
        }
        for q2 in 1..=n_storm {
            let e = excess[q2];
            if e <= 0.0 { continue; }
            for r2 in 0..n_uh { q[q2 - 1 + r2] += e * uh[r2]; }
        }
        let (mut qp, mut tp2) = (0.0f64, 0.0f64);
        for (q2, &v) in q.iter().enumerate() { if v > qp { qp = v; tp2 = q2 as f64 * dt_h; } }
        o.q_peak_cfs = js_to_fixed(qp, 1);
        o.t_peak_h = js_to_fixed(tp2, 2);
        o.excess_in = js_to_fixed(prev_q, 4);

        let tot = total.get_or_insert_with(|| vec![0f64; nq]);
        if nq > tot.len() { tot.resize(nq, 0.0); }
        for (q2, &v) in q.iter().enumerate() { tot[q2] += v; }
        o.hydro = Hydrograph { dt_min, q };
        o.uh = Hydrograph { dt_min, q: uh };
    }

    // ---- 4. the site total
    let (mut t_area, mut t_vol, mut t_cn, mut t_pk, mut t_pk_t) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for o in &out {
        t_area += o.area_ft2;
        t_vol += o.volume_ft3;
        if !o.cn.is_nan() { t_cn += o.cn * o.area_ft2; }
    }
    if let Some(t) = &total {
        for (k, &v) in t.iter().enumerate() { if v > t_pk { t_pk = v; t_pk_t = k as f64 * dt_h; } }
    }
    let totals = RunoffTotals {
        area_ft2: t_area, area_ac: t_area / ACRE,
        cn: if t_area > 0.0 { js_to_fixed(t_cn / t_area, 1) } else { f64::NAN },
        volume_ft3: t_vol, volume_acft: t_vol / ACRE,
        q_peak_cfs: js_to_fixed(t_pk, 1), t_peak_h: js_to_fixed(t_pk_t, 2),
        hydro: total.map(|q| Hydrograph { dt_min, q }),
    };

    RunoffResult {
        catchments: out, totals, cell: lcell, cells: lw * lh,
        storm: StormRecord { name: st.name.clone().filter(|s| !s.is_empty()), p_in: p, duration_h: dur_h, dt_min,
                             distribution: st.dist_name.clone().filter(|s| !s.is_empty()) },
        p2_24_in: p2, uh_shape: m,
        assumptions: Assumptions {
            sheet_max_ft: sheet_max, channel_start_ac: ch_start, channel_n: ch_n, channel_r_ft: ch_r,
            min_tc_min: min_tc, rational_max_ac: max_ac, hsg, idf_min_h: idf_min, idf_max_h: idf_max,
            upstream_area: if acc.is_some() { UpstreamArea::Accumulation } else { UpstreamArea::PathProxy },
        },
    }
}

impl Seg<'_> {
    /// `pushSeg`: one segment, timed by TR-55's equation for its regime.
    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, md: FlowMode, len: f64, dz: f64, cls: i64, end_d: f64, up_ac_at: Option<f64>,
            p2: f64, ch_n: f64, ch_r: f64) {
        if len <= 0.0 { return; }
        let dz = if dz.is_finite() { dz } else { 0.0 };
        let mut s = dz.abs() / len;
        if s < 0.0005 { s = 0.0005; } // TR-55 refuses a zero slope
        let c_rec = if cls >= 0 && (cls as usize) < self.by_id.len() { self.by_id[cls as usize] } else { None };
        let (t_h2, v, n_man) = match md {
            FlowMode::Sheet => {
                let n = c_rec.and_then(|c| c.n_sheet).unwrap_or(0.15);
                (0.007 * js_pow(n * len, 0.8) / (js_pow(p2, 0.5) * js_pow(s, 0.4)), None, Some(n))
            }
            FlowMode::Shallow => {
                let v = (if c_rec.is_some_and(|c| c.paved) { 20.3282 } else { 16.1345 }) * s.sqrt();
                (len / (3600.0 * v), Some(v), None)
            }
            FlowMode::Channel => {
                let v = (1.49 / ch_n) * js_pow(ch_r, 2.0 / 3.0) * s.sqrt();
                (len / (3600.0 * v), Some(v), None)
            }
        };
        self.segs.push(TcSegment {
            kind: md, length_ft: js_to_fixed(len, 1), slope_pct: js_to_fixed(100.0 * s, 2), n: n_man,
            v_fps: v.map(|v| js_to_fixed(v, 2)), t_min: js_to_fixed(t_h2 * 60.0, 2),
            cover: c_rec.map(|c| c.key.clone()), at_ft: js_to_fixed(end_d, 1),
            up_ac: up_ac_at.map(|u| js_to_fixed(u, 2)),
        });
        self.tc_h += t_h2;
    }
}

// ============================================================================
// Level-pool routing (Modified Puls), `js/runoff.js`.
// ============================================================================

/// The broad-crested weir coefficient, Q = C·L·H^1.5 (`WEIR_C`).
pub const WEIR_C: f64 = 3.0;

/// One row of the `overtop` kernel's stage table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageRow {
    pub level: f64,
    pub area_ft2: f64,
    pub storage_ft3: f64,
}

/// Which column `interp` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKey {
    /// `"storage_ft3"`.
    Storage,
    /// `"area_ft2"`.
    Area,
}

impl StageRow {
    fn get(&self, k: StageKey) -> f64 { match k { StageKey::Storage => self.storage_ft3, StageKey::Area => self.area_ft2 } }
}

/// `interp(stage, level, key)`: linear between rows; at or below the first
/// row its value times zero; above the table the top row's area carried on.
pub fn stage_interp(stage: &[StageRow], level: f64, key: StageKey) -> f64 {
    if stage.is_empty() { return 0.0; }
    if level <= stage[0].level { return stage[0].get(key) * 0.0; }
    for i in 1..stage.len() {
        if level <= stage[i].level {
            let t = (level - stage[i - 1].level) / js_or(stage[i].level - stage[i - 1].level, 1e-9);
            return stage[i - 1].get(key) + t * (stage[i].get(key) - stage[i - 1].get(key));
        }
    }
    let top = stage[stage.len() - 1];
    if key == StageKey::Storage { return top.storage_ft3 + (level - top.level) * top.area_ft2; }
    top.area_ft2
}

/// `levelFor(stage, storage)`: the level holding that storage, by 60
/// bisections between the first row and 100 ft above the last.
pub fn level_for(stage: &[StageRow], storage: f64) -> f64 {
    if stage.is_empty() { return f64::NAN; }
    let mut lo = stage[0].level;
    let mut hi = stage[stage.len() - 1].level + 100.0;
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if stage_interp(stage, mid, StageKey::Storage) < storage { lo = mid; } else { hi = mid; }
    }
    (lo + hi) / 2.0
}

/// What `routeOne` is handed (`spec`).
#[derive(Clone, Debug, PartialEq)]
pub struct RouteSpec<'a> {
    pub name: String,
    pub stage: &'a [StageRow],
    /// The rim spill (`rimLevel`); `None` is no weir.
    pub rim_level: Option<f64>,
    /// The rim low's width, feet (`weirLen`); at least 1 is used.
    pub weir_len: f64,
    /// A conduit inlet that passes its inflow once reached (`conduitLevel`).
    pub conduit_level: Option<f64>,
    pub conduit_id: Option<String>,
    /// The inflow hydrograph, cfs per step.
    pub inflow: &'a [f64],
    /// The inflow's own step, minutes (`dtMin`).
    pub dt_min: f64,
}

/// What `routeOne` returns, rounded as the card prints it.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteResult {
    pub name: String,
    /// `stage0`: the table's first level.
    pub stage0: f64,
    pub rim_level: Option<f64>,
    pub conduit_level: Option<f64>,
    pub conduit_id: Option<String>,
    pub weir_len: f64,
    pub peak_level: f64,
    /// `peakT_h`.
    pub peak_t_h: f64,
    /// `peakOut_cfs`.
    pub peak_out_cfs: f64,
    pub overtops: bool,
    /// `overtopT_h`.
    pub overtop_t_h: Option<f64>,
    /// `throughConduit`.
    pub through_conduit: bool,
    /// `conduitT_h`.
    pub conduit_t_h: Option<f64>,
    pub freeboard_ft: Option<f64>,
    /// `volIn_acft`.
    pub vol_in_acft: f64,
    /// `volOut_acft`.
    pub vol_out_acft: f64,
    /// `dStorage_acft`.
    pub d_storage_acft: f64,
    /// `balance_pct`: (in − out − storage change) / in.
    pub balance_pct: f64,
    /// `inflowPeak_cfs`.
    pub inflow_peak_cfs: f64,
    /// The level at the end of every step.
    pub series: Vec<f64>,
    pub dt_min: f64,
    /// `capacityUnknown`: a conduit with no rating passes its inflow.
    pub capacity_unknown: bool,
}

/// `routeOne(spec)`: level-pool routing. `None` for an empty stage table,
/// where the JavaScript throws reading `stage[0].level`.
pub fn route_one(spec: &RouteSpec) -> Option<RouteResult> {
    let stage = spec.stage;
    if stage.is_empty() { return None; }
    let (rim, weir_len, cl, inflow, dt_min) = (spec.rim_level, spec.weir_len, spec.conduit_level, spec.inflow, spec.dt_min);
    let dt = dt_min * 60.0;
    let out_q = |level: f64| -> f64 {
        let mut q = 0.0;
        if let Some(r) = rim { if level > r { q += WEIR_C * js_max(1.0, weir_len) * js_pow(level - r, 1.5); } }
        q
    };
    let passes = |level: f64| -> bool { match cl { Some(c) => level >= c, None => false } };
    let mut s = stage_interp(stage, stage[0].level, StageKey::Storage);
    let mut level = stage[0].level;
    let mut o = 0.0f64;
    let (mut peak_level, mut peak_t, mut peak_o) = (level, 0.0f64, 0.0f64);
    let (mut over_t, mut conduit_t): (Option<f64>, Option<f64>) = (None, None);
    let mut series: Vec<f64> = Vec::with_capacity(inflow.len().saturating_sub(1));
    let (mut vol_in, mut vol_out) = (0.0f64, 0.0f64);
    for i in 1..inflow.len() {
        let (i0, i1) = (inflow[i - 1], inflow[i]);
        // the conduit's pass-through is the inflow at the END of the step
        let pass = i1;
        let f = |sx: f64| -> f64 {
            let lx = level_for(stage, sx);
            let ox = out_q(lx) + if passes(lx) { pass } else { 0.0 };
            sx - s - dt * ((i0 + i1) / 2.0 - (o + ox) / 2.0)
        };
        let mut lo = js_max(0.0, s - dt * (o + 1.0));
        let mut hi = s + dt * (i0 + i1 + 1.0);
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if f(mid) < 0.0 { lo = mid; } else { hi = mid; }
        }
        let sn = (lo + hi) / 2.0;
        let ln = level_for(stage, sn);
        let on = out_q(ln) + if passes(ln) { pass } else { 0.0 };
        vol_in += dt * (i0 + i1) / 2.0;
        vol_out += dt * (o + on) / 2.0;
        s = sn; level = ln; o = on;
        let t_now = i as f64 * dt_min / 60.0;
        if level > peak_level { peak_level = level; peak_t = t_now; }
        if o > peak_o { peak_o = o; }
        if over_t.is_none() { if let Some(r) = rim { if level > r { over_t = Some(t_now); } } }
        if conduit_t.is_none() && passes(level) { conduit_t = Some(t_now); }
        series.push(level);
    }
    let s0 = stage_interp(stage, stage[0].level, StageKey::Storage);
    let mut in_peak = f64::NEG_INFINITY;
    for &v in inflow { in_peak = js_max(in_peak, v); }
    Some(RouteResult {
        name: spec.name.clone(), stage0: stage[0].level, rim_level: rim, conduit_level: cl,
        conduit_id: spec.conduit_id.clone(), weir_len,
        peak_level: js_to_fixed(peak_level, 2), peak_t_h: js_to_fixed(peak_t, 2), peak_out_cfs: js_to_fixed(peak_o, 1),
        overtops: over_t.is_some(), overtop_t_h: over_t.map(|t| js_to_fixed(t, 2)),
        through_conduit: conduit_t.is_some(), conduit_t_h: conduit_t.map(|t| js_to_fixed(t, 2)),
        freeboard_ft: rim.map(|r| js_to_fixed(r - peak_level, 2)),
        vol_in_acft: js_to_fixed(vol_in / ACRE, 2), vol_out_acft: js_to_fixed(vol_out / ACRE, 2),
        d_storage_acft: js_to_fixed((s - s0) / ACRE, 2),
        balance_pct: if vol_in > 0.0 { js_to_fixed(100.0 * (vol_in - vol_out - (s - s0)) / vol_in, 3) } else { 0.0 },
        inflow_peak_cfs: js_to_fixed(in_peak, 1),
        series, dt_min, capacity_unknown: cl.is_some(),
    })
}
