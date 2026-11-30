//! The design storm against `test/kernels.mjs`: its `runoff` section's
//! synthetic checks (§12.1–12.4 — the curve-number equation, the composite
//! curve number, TR-55's segments, the unit hydrograph's two identities, the
//! level-pool routing's volume balance), each with the harness's own numbers
//! and tolerance, plus the time-base rule and the Rational method's area limit
//! the kernel states in its own comments. And (ignored unless
//! `SBMM_JS_REF_RUNOFF` names a file) the JavaScript itself, value by value,
//! on the synthetic cases, the real site for three storms with and without the
//! accumulation raster, the three ponds routed, and V8's `Math.exp`,
//! `Math.log` and `Math.pow` over a spread of arguments:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/runoff_ref.mjs /tmp/runoff/runoff_ref.json
//! SBMM_JS_REF_RUNOFF=/tmp/runoff/runoff_ref.json cargo test -p sbmm-kernels --release --test runoff -- --ignored --nocapture
//! ```
//!
//! Run with `-- --nocapture` to see the numbers.

mod support;

use sbmm_kernels::accum::LabelRaster;
use sbmm_kernels::geom::{js_exp, js_log, js_pow};
use sbmm_kernels::runoff::{
    level_for, route_one, runoff, stage_interp, AccumRaster, CatchmentRunoff, CoverClass, CoverOverride,
    CoverRaster, Distribution, FlowMode, RouteResult, RouteSpec, RunoffCatchment, RunoffJob, RunoffResult,
    StageKey, StageRow, Storm,
};
use sbmm_kernels::js_to_fixed;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use support::{check, read_json};

const AC: f64 = 43560.0;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<52} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}

/// `pct(name, got, ref, tol)` of the harness: within `tol` per cent.
fn pct(name: &str, got: f64, reference: f64, tol: f64) {
    let p = 100.0 * (got - reference).abs() / reference.abs();
    println!("  {}  {:<52} {:>14.4}   ref {:>14.4}   {:.4} % (<= {tol} %)", if p <= tol { "PASS" } else { "FAIL" }, name, got, reference, p);
    assert!(p <= tol, "{name}: got {got}, ref {reference}, {p} %");
}

// ===================== the rainfall table, as js/runoff.js reads it ========

fn rain() -> &'static Value {
    static R: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    R.get_or_init(|| read_json("data/rainfall.json"))
}
fn dist_of(name: &str) -> Distribution {
    let d = &rain()["distributions"][name];
    let v = |k: &str| d[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
    Distribution { t_h: v("t_h"), f: v("f") }
}
/// `idfFor(rain, ari)`: the ARI's own depth-duration points, by duration.
fn idf_for(ari: u32) -> Vec<[f64; 2]> {
    let r = rain();
    let mut out = Vec::new();
    for k in r["durations"].as_array().unwrap() {
        let row = &r["table"][k.as_str().unwrap()];
        if let Some(v) = row["depths"][ari.to_string()].as_f64() { out.push([row["hours"].as_f64().unwrap(), v]); }
    }
    out.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    out
}
/// `depthFor(rain, ari, hours)`: the table's own row, else log-log between rows.
fn depth_for(ari: u32, hours: f64) -> f64 {
    let pts = idf_for(ari);
    for p in &pts { if (p[0] - hours).abs() < 1e-9 { return p[1]; } }
    let (mut a, mut b) = (pts[0], pts[pts.len() - 1]);
    for i in 1..pts.len() {
        if hours <= pts[i][0] { a = pts[i - 1]; b = pts[i]; break; }
        if i == pts.len() - 1 { a = pts[i - 1]; b = pts[i]; }
    }
    let t = (js_log(hours) - js_log(a[0])) / (js_log(b[0]) - js_log(a[0]));
    js_exp(js_log(a[1]) + t * (js_log(b[1]) - js_log(a[1])))
}

// ===================== building a synthetic job ============================

fn class(id: usize, key: &str, cn: Option<(f64, f64)>, hsg: Option<&str>, c: Option<f64>, n_sheet: Option<f64>, paved: bool) -> CoverClass {
    CoverClass {
        id, key: key.into(),
        cn: Some(match cn {
            Some((cc, dd)) => BTreeMap::from([("C".to_string(), Some(cc)), ("D".to_string(), Some(dd))]),
            None => BTreeMap::from([("C".to_string(), None), ("D".to_string(), None)]),
        }),
        hsg: hsg.map(|s| s.to_string()), c, n_sheet, paved,
    }
}
fn nodata() -> CoverClass { class(0, "nodata", None, None, None, None, false) }

/// The rasters a synthetic job reads: one label everywhere, the cover given.
struct Synth { lab: Vec<i32>, cov: Vec<u8>, w: usize, h: usize, cell: f64 }

impl Synth {
    fn new(w: usize, h: usize, cell: f64, label: i32, cov: impl Fn(usize, usize) -> u8) -> Synth {
        let mut c = vec![0u8; w * h];
        for j in 0..h { for i in 0..w { c[j * w + i] = cov(i, j); } }
        Synth { lab: vec![label; w * h], cov: c, w, h, cell }
    }
    fn job(&self) -> RunoffJob<'_> {
        let mut j = RunoffJob::new(LabelRaster { data: &self.lab, w: self.w, h: self.h, cell: self.cell, x0: 0.0, y0: 0.0 });
        j.cover = Some(CoverRaster { data: &self.cov, w: self.w, h: self.h, cell: self.cell, x0: 0.0, y0: 0.0 });
        j
    }
}
fn storm(p: f64, dist: &str) -> Storm {
    Storm { name: Some(format!("P={p}")), p_in: p, duration_h: 24.0, dt_min: 6.0, dist: Some(dist_of(dist)), dist_name: None }
}
fn catchment(label: i64, area_ft2: f64, path: Vec<[f64; 3]>) -> RunoffCatchment {
    RunoffCatchment { label, name: Some("synthetic".into()), kind: None, area_ft2: Some(area_ft2), path }
}

// ===================== §12.1 the curve-number arithmetic ===================

/// Q = (P − 0.2S)² / (P + 0.8S), S = 1000/CN − 10, through the kernel on a
/// one-class catchment (±0.01 in, both rounded to four places, as the harness
/// compares them). The spec's worked example prints 2.17 in for P 4.0 / CN 85;
/// that does not satisfy the equation (it is the answer for CN ≈ 81.4), the
/// equation gives 2.458 and the equation is the authority. CN 70 → 1.33 in
/// agrees exactly.
#[test]
fn the_curve_number_equation() {
    let cn_q = |p: f64, cn: f64| { let s = 1000.0 / cn - 10.0; (p - 0.2 * s) * (p - 0.2 * s) / (p + 0.8 * s) };
    for (cn, spec) in [(85.0, 2.458), (70.0, 1.33)] {
        let sy = Synth::new(40, 40, 10.0, 7, |_, _| 1);
        let mut j = sy.job();
        j.classes = vec![nodata(), class(1, "x", Some((cn, cn)), Some("C"), Some(0.5), Some(0.15), false)];
        j.catchments = vec![catchment(7, 40.0 * 40.0 * 100.0, Vec::new())];
        j.storm = storm(4.0, "uniform");
        j.idf = vec![[1.0, 1.0], [24.0, 4.0]];
        j.default_class = 1;
        let c = &runoff(&j).catchments[0];
        check(&format!("Q at P 4.0 in, CN {cn}"), js_to_fixed(c.q_in, 4), js_to_fixed(cn_q(4.0, cn), 4), 0.01);
        check("  and the equation, not the spec's 2.17", js_to_fixed(c.q_in, 3), spec, 0.0015);
        exact("  its composite CN", c.cn, cn);
    }
}

fn two_class() -> Synth { Synth::new(100, 100, 10.0, 3, |i, _| if i < 30 { 1 } else { 2 }) }
fn two_class_job(sy: &Synth) -> RunoffJob<'_> {
    let mut j = sy.job();
    j.classes = vec![nodata(), class(1, "a", Some((98.0, 98.0)), Some("C"), Some(0.95), Some(0.011), true),
                     class(2, "b", Some((79.0, 84.0)), Some("C"), Some(0.35), Some(0.15), false)];
    j.catchments = vec![catchment(3, 100.0 * 100.0 * 100.0, Vec::new())];
    j.storm = storm(4.0, "uniform");
    j.idf = vec![[1.0, 1.0], [24.0, 4.0]];
    j.default_class = 2;
    j
}

/// The composite CN of a two-class catchment is the area-weighted value
/// (±0.001), the Rational C with it, the shares add to 1 (±1e-9), and an
/// override ring over all of it makes it one class.
#[test]
fn the_composite_curve_number() {
    let sy = two_class();
    let j = two_class_job(&sy);
    let c = &runoff(&j).catchments[0];
    check("composite CN, 30 % paved + 70 % grass", c.cn, 0.3 * 98.0 + 0.7 * 79.0, 0.001);
    check("  and the Rational C with it", c.rational_c, 0.3 * 0.95 + 0.7 * 0.35, 0.001);
    check("  class shares add to 1", c.classes.iter().map(|k| k.frac).sum(), 1.0, 1e-9);
    exact("  largest share first", c.classes.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
    let mut jo = two_class_job(&sy);
    jo.overrides = vec![CoverOverride { ring: vec![[-100.0, -100.0], [3000.0, -100.0], [3000.0, 3000.0], [-100.0, 3000.0]], cls: 1 }];
    check("an override ring makes it all paved", runoff(&jo).catchments[0].cn, 98.0, 0.001);
    let mut jh = two_class_job(&sy);
    jh.hsg_of = BTreeMap::from([(2usize, "D".to_string())]);
    check("the dialog's HSG D reads class b at its D number", runoff(&jh).catchments[0].cn, 0.3 * 98.0 + 0.7 * 84.0, 0.001);
}

// ===================== §12.2 time of concentration =========================

fn tc_sy() -> Synth { Synth::new(60, 20, 10.0, 5, |_, _| 7) }
fn tc_job(sy: &Synth, area_ft2: f64) -> RunoffJob<'_> {
    let mut j = sy.job();
    j.classes = vec![nodata(), class(7, "grass", Some((79.0, 84.0)), Some("C"), Some(0.35), Some(0.15), false)];
    let path: Vec<[f64; 3]> = (0..=10).map(|k| [k as f64 * 50.0, 0.0, 100.0 - 0.02 * k as f64 * 50.0]).collect();
    j.catchments = vec![catchment(5, area_ft2, path)];
    j.storm = storm(4.0, "uniform");
    j.idf = vec![[1.0, 1.0], [24.0, 4.0]];
    j.default_class = 7;
    j
}

/// A 500-ft path at 2 % on a half-acre catchment: sheet flow over the first
/// 100 ft (TR-55 eq 3-3, ±0.02 min), shallow concentrated over the rest
/// (16.1345·√s, ±0.01 fps; ±0.02 min), Tc their sum (±0.03 min). The same path
/// under 200 acres goes into channel flow and its Tc is shorter.
#[test]
fn tr55_segments() {
    let sy = tc_sy();
    let c = runoff(&tc_job(&sy, 0.5 * AC)).catchments.remove(0);
    let (s, p2) = (0.02f64, 3.3f64);
    let t_sheet = 0.007 * (0.15f64 * 100.0).powf(0.8) / (p2.powf(0.5) * s.powf(0.4));
    let v_sc = 16.1345 * s.sqrt();
    let t_sc = 400.0 / (3600.0 * v_sc);
    let segs = &c.tc_segments;
    exact("segments", segs.len(), 2);
    exact("  the first is sheet flow", segs[0].kind, FlowMode::Sheet);
    check("  sheet 100 ft, TR-55 eq 3-3 (min)", segs[0].t_min, t_sheet * 60.0, 0.02);
    exact("  the second is shallow concentrated", segs[1].kind, FlowMode::Shallow);
    check("  unpaved velocity 16.1345*sqrt(s) (fps)", segs[1].v_fps.unwrap(), v_sc, 0.01);
    check("  400 ft of it (min)", segs[1].t_min, t_sc * 60.0, 0.02);
    check("Tc = the sum of the segments (min)", c.tc_min, (t_sheet + t_sc) * 60.0, 0.03);
    let big = runoff(&tc_job(&sy, 200.0 * AC)).catchments.remove(0);
    let kinds: Vec<&str> = big.tc_segments.iter().map(|q| q.kind.as_str()).collect();
    println!("    200 ac on the same path: {}", kinds.join(">"));
    assert!(big.tc_segments.iter().any(|q| q.kind == FlowMode::Channel), "200 ac on the same path uses channel flow");
    assert!(big.tc_min < c.tc_min, "and its Tc is shorter: {} < {}", big.tc_min, c.tc_min);
}

// ===================== §12.3 the SCS unit hydrograph =======================

fn uh_catchment() -> CatchmentRunoff {
    let sy = Synth::new(50, 50, 20.0, 2, |_, _| 7);
    let mut j = sy.job();
    j.classes = vec![nodata(), class(7, "grass", Some((80.0, 84.0)), Some("C"), Some(0.35), Some(0.15), false)];
    let path: Vec<[f64; 3]> = (0..=20).map(|k| [k as f64 * 200.0, 0.0, 200.0 - 0.03 * k as f64 * 200.0]).collect();
    j.catchments = vec![catchment(2, 40.0 * AC, path)];
    j.storm = Storm { name: Some("25-yr 24-h".into()), p_in: 6.4, duration_h: 24.0, dt_min: 6.0, dist: Some(dist_of("IA")), dist_name: None };
    j.idf = idf_for(25);
    j.p2_24_in = depth_for(2, 24.0);
    j.default_class = 7;
    runoff(&j).catchments.remove(0)
}

/// Volume = Q·A and peak = 484·A·Q/Tp, both within 1 %, and the storm
/// hydrograph's volume is Q x A within 1 %, its peak at or below the single
/// burst's: the shape factor 3.6969 is what makes both identities hold.
#[test]
fn the_unit_hydrographs_two_identities() {
    let c = uh_catchment();
    let dt_h = c.hydro.dt_min / 60.0;
    let uh_vol: f64 = c.uh.q.iter().sum::<f64>() * dt_h * 3600.0;
    pct("unit hydrograph volume = 1 in over the area", uh_vol, 40.0 * AC / 12.0, 1.0);
    let uh_peak = c.uh.q.iter().cloned().fold(f64::NEG_INFINITY, f64::max) * c.q_in;
    pct("its peak x Q = 484*A*Q/Tp", uh_peak, 484.0 * (c.area_ac / 640.0) * c.q_in / c.tp_h, 1.0);
    let h_vol: f64 = c.hydro.q.iter().sum::<f64>() * dt_h * 3600.0;
    pct("the storm hydrograph's volume = Q x A", h_vol, c.volume_ft3, 1.0);
    assert!(c.q_peak_cfs <= c.q_uh_cfs * 1.001, "the storm peak {} is at or below the single-burst peak {}", c.q_peak_cfs, c.q_uh_cfs);
    println!("    Tc {} min, Tp {} h, step {} min, Q {:.2} in over {:.1} ac", c.tc_min, c.tp_h, c.hydro.dt_min, c.q_in, c.area_ac);
}

/// ONE time base: no coarser than the step asked for nor than a tenth of the
/// shortest Tp on the site, never finer than 0.2 min — and every catchment's
/// hydrograph, and the site total, is on it.
#[test]
fn the_time_base_rule() {
    let sy = tc_sy();
    for (area, asked) in [(0.5 * AC, 6.0), (200.0 * AC, 6.0), (0.5 * AC, 0.5)] {
        let mut j = tc_job(&sy, area);
        j.storm.dt_min = asked;
        let r = runoff(&j);
        let c = &r.catchments[0];
        let tc_h = c.tc_min / 60.0;
        let tp = asked / 60.0 / 2.0 + 0.6 * tc_h;
        let want = (asked / 60.0).min((0.2f64 / 60.0).max(tp / 10.0)) * 60.0;
        println!("    asked {asked} min, Tc {} min: step {} min, a tenth of Tp {:.4} min", c.tc_min, c.hydro.dt_min, tp * 6.0);
        check("  the step (min; Tc is printed to 0.1 min, so +/- 0.004)", c.hydro.dt_min, want, 0.004);
        assert!(c.hydro.dt_min <= asked, "no coarser than asked");
        assert!(c.hydro.dt_min <= tp * 6.0 + 0.004, "no coarser than a tenth of Tp");
        exact("  the unit hydrograph is on it", c.uh.dt_min, c.hydro.dt_min);
        exact("  the storm record says so", r.storm.dt_min, c.hydro.dt_min);
    }
    // two catchments: the shorter Tp decides for both
    let sy2 = Synth::new(60, 20, 10.0, 5, |_, _| 7);
    let mut lab2 = sy2.lab.clone();
    for j in 0..20 { for i in 30..60 { lab2[j * 60 + i] = 6; } }
    let mut j = tc_job(&sy2, 0.5 * AC);
    j.labels = LabelRaster { data: &lab2, w: 60, h: 20, cell: 10.0, x0: 0.0, y0: 0.0 };
    let long: Vec<[f64; 3]> = (0..=40).map(|k| [k as f64 * 100.0, 0.0, 300.0 - 0.01 * k as f64 * 100.0]).collect();
    j.catchments.push(RunoffCatchment { label: 6, name: Some("long".into()), kind: None, area_ft2: Some(30.0 * AC), path: long });
    let r = runoff(&j);
    exact("two catchments share one step", r.catchments[0].hydro.dt_min, r.catchments[1].hydro.dt_min);
    let total = r.totals.hydro.as_ref().unwrap();
    exact("  the site total is their plain sum, as long as the longer", total.q.len(),
          r.catchments.iter().map(|c| c.hydro.q.len()).max().unwrap());
    for (k, v) in total.q.iter().enumerate() {
        let s: f64 = r.catchments.iter().map(|c| c.hydro.q.get(k).copied().unwrap_or(0.0)).sum();
        assert!((v - s).abs() <= 1e-9 * s.abs().max(1.0), "total at {k}");
    }
}

/// The Rational method is reported up to `rationalMaxAc` (200 ac) and refused
/// above it, the limit echoed on the card.
#[test]
fn the_rational_area_limit() {
    let sy = tc_sy();
    for (ac, reported) in [(0.5, true), (199.0, true), (200.0, true), (201.0, false), (900.0, false)] {
        let c = runoff(&tc_job(&sy, ac * AC)).catchments.remove(0);
        println!("    {ac} ac: Rational {:?} cfs (C {}, i {:?} in/h)", c.q_rational_cfs, c.rational_c, c.i_inhr);
        exact(&format!("  {ac} ac: a Rational peak is reported"), c.q_rational_cfs.is_some(), reported);
        exact("  the limit is on the card", c.rational_limit_ac, 200.0);
        if let Some(q) = c.q_rational_cfs {
            check("  and it is C i A", q, js_to_fixed(c.rational_c * c.i_inhr.unwrap() * c.area_ac, 1), 0.06 * c.area_ac.max(1.0));
        }
    }
}

// ===================== §12.4 level-pool routing ============================

fn prism() -> Vec<StageRow> {
    (0..=480).map(|k| StageRow { level: k as f64 * 0.25, area_ft2: 10000.0, storage_ft3: k as f64 * 0.25 * 10000.0 }).collect()
}
fn prism_inflow() -> Vec<f64> {
    (0..=240).map(|i| if i < 60 { i as f64 * 0.5 } else { (30.0 - (i - 60) as f64 * 0.25).max(0.0) }).collect()
}
fn route(stage: &[StageRow], inflow: &[f64], rim: Option<f64>, conduit: Option<f64>) -> RouteResult {
    route_one(&RouteSpec { name: "prism".into(), stage, rim_level: rim, weir_len: 20.0, conduit_level: conduit,
                           conduit_id: None, inflow, dt_min: 6.0 }).expect("a stage table")
}
/// The inflow volume, the trapezoid rule over the inflow, ft³.
fn vol_in(inflow: &[f64], dt_min: f64) -> f64 {
    (1..inflow.len()).map(|i| dt_min * 60.0 * (inflow[i - 1] + inflow[i]) / 2.0).sum()
}

/// A prismatic pond (10,000 ft², a stage every 0.25 ft): with the rim above
/// every stage nothing leaves, the storage IS the inflow volume (±0.5 %) and
/// the peak stage is that volume over the area (±0.02 ft); with a rim at 4 ft
/// it overtops and the balance still closes (±0.5 %), the peak outflow on the
/// weir's own rating (±0.5 cfs); a conduit at 2 ft passes the inflow and the
/// pond stops rising near it.
#[test]
fn level_pool_routing_conserves_volume() {
    let stage = prism();
    let inflow = prism_inflow();
    let vin = vol_in(&inflow, 6.0);
    let dry = route(&stage, &inflow, Some(999.0), None);
    pct("nothing leaves: storage = inflow volume", dry.d_storage_acft * AC, vin, 0.5);
    let peak = dry.series.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    check("  the peak stage is that volume / the area (ft)", peak, vin / 10000.0, 0.02);
    check("  and the card reads the same in ac-ft", dry.vol_in_acft, js_to_fixed(vin / AC, 2), 0.0);
    exact("  it does not overtop", dry.overtops, false);
    let wet = route(&stage, &inflow, Some(4.0), None);
    check("inflow - outflow = change in storage (%)", wet.balance_pct, 0.0, 0.5);
    exact("  and it overtopped the 4-ft rim", wet.overtops, true);
    let wpeak = wet.series.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    check("  peak outflow on the weir's own rating (cfs)", wet.peak_out_cfs, 3.0 * 20.0 * (wpeak - 4.0).powf(1.5), 0.5);
    let pipe = route(&stage, &inflow, Some(999.0), Some(2.0));
    exact("a conduit at 2 ft passes the inflow", pipe.through_conduit, true);
    assert!(pipe.peak_level < 3.0, "so the pond stops rising near it: {}", pipe.peak_level);
    println!("    dry peak {} ft, wet peak {} ft at {} cfs, pipe peak {} ft", dry.peak_level, wet.peak_level, wet.peak_out_cfs, pipe.peak_level);
    exact("an empty stage table is refused", route_one(&RouteSpec { name: "none".into(), stage: &[], rim_level: None,
          weir_len: 1.0, conduit_level: None, conduit_id: None, inflow: &inflow, dt_min: 6.0 }), None);
}

/// `interp` and `levelFor` invert each other inside the table, and above it
/// the top row's area carries on.
#[test]
fn stage_lookup_and_its_inverse() {
    let st = vec![StageRow { level: 100.0, area_ft2: 500.0, storage_ft3: 0.0 },
                  StageRow { level: 101.0, area_ft2: 1500.0, storage_ft3: 1000.0 },
                  StageRow { level: 102.0, area_ft2: 2500.0, storage_ft3: 3000.0 }];
    exact("at the first row: zero", stage_interp(&st, 100.0, StageKey::Storage), 0.0);
    exact("halfway up: linear", stage_interp(&st, 101.5, StageKey::Storage), 2000.0);
    exact("the area halfway up", stage_interp(&st, 101.5, StageKey::Area), 2000.0);
    exact("above the table: the top area carries on", stage_interp(&st, 103.0, StageKey::Storage), 5500.0);
    for s in [10.0, 999.0, 2500.0, 5500.0] {
        check(&format!("level_for(storage {s}) round trip"), stage_interp(&st, level_for(&st, s), StageKey::Storage), s, 1e-6);
    }
}

// ===================== the JavaScript, value by value ======================

#[derive(Default)]
struct Cmp { max: f64, diff: usize, n: usize, first: Vec<String> }

impl Cmp {
    fn num(&mut self, path: &str, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) || (a == 0.0 && b == 0.0) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        if d.is_nan() || d > self.max { self.max = if d.is_nan() { f64::INFINITY } else { d }; }
        if self.first.len() < 12 { self.first.push(format!("{path}: rust {a:?} js {b:?}")); }
    }
    fn bad(&mut self, path: &str, what: String) {
        self.n += 1;
        self.diff += 1;
        self.max = f64::INFINITY;
        if self.first.len() < 12 { self.first.push(format!("{path}: {what}")); }
    }
    /// Walk two JSON trees; a key absent on one side counts as null, and a
    /// number is compared by its bits.
    fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        match (a, b) {
            (Value::Null, Value::Null) => { self.n += 1; }
            (Value::Number(_), Value::Number(_)) => self.num(path, a.as_f64().unwrap(), b.as_f64().unwrap()),
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort(); keys.dedup();
                for k in keys {
                    self.walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() { self.bad(path, format!("length {} vs {}", x.len(), y.len())); return; }
                for (i, (p, q)) in x.iter().zip(y).enumerate() { self.walk(&format!("{path}[{i}]"), p, q); }
            }
            _ => { self.n += 1; if a != b { self.bad(path, format!("rust {a} js {b}")); } }
        }
    }
    fn add(&mut self, o: Cmp) { self.n += o.n; self.diff += o.diff; self.max = self.max.max(o.max); self.first.extend(o.first); }
    fn report(&self, what: &str) {
        println!("  {:<34} {:>9} values, {:>4} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

fn f(v: f64) -> Value { if v.is_finite() { json!(v) } else { Value::Null } }
fn fo(v: Option<f64>) -> Value { v.map_or(Value::Null, f) }
fn hydro_v(h: &sbmm_kernels::runoff::Hydrograph, t0: bool) -> Value {
    let mut m = Map::new();
    m.insert("dt_min".into(), f(h.dt_min));
    if t0 { m.insert("t0_h".into(), json!(0)); }
    m.insert("q".into(), Value::Array(h.q.iter().map(|&v| f(v)).collect()));
    Value::Object(m)
}

/// The result in the shape `runoffJob` returns it (less `ms`).
fn ser(r: &RunoffResult) -> Value {
    let cats: Vec<Value> = r.catchments.iter().map(|c| json!({
        "label": c.label, "name": c.name, "kind": c.kind, "cells": c.cells,
        "sampled_ft2": f(c.sampled_ft2), "area_ft2": f(c.area_ft2), "area_ac": f(c.area_ac),
        "classes": c.classes.iter().map(|k| json!({ "id": k.id, "key": k.key, "frac": f(k.frac), "area_ac": f(k.area_ac),
                                                     "cn": fo(k.cn), "hsg": k.hsg })).collect::<Vec<_>>(),
        "cn": f(c.cn), "rationalC": f(c.rational_c), "S_in": f(c.s_in), "Ia_in": f(c.ia_in), "Q_in": f(c.q_in),
        "volume_ft3": f(c.volume_ft3), "volume_acft": f(c.volume_acft), "tc_min": f(c.tc_min),
        "tcSegments": c.tc_segments.iter().map(|s| json!({
            "kind": s.kind.as_str(), "length_ft": f(s.length_ft), "slope_pct": f(s.slope_pct), "n": fo(s.n),
            "v_fps": fo(s.v_fps), "t_min": f(s.t_min), "cover": s.cover, "at_ft": f(s.at_ft), "up_ac": fo(s.up_ac) })).collect::<Vec<_>>(),
        "tcAccum": c.tc_accum, "pathLen_ft": f(c.path_len_ft), "i_inhr": fo(c.i_inhr), "i_extrapolated": c.i_extrapolated,
        "qRational_cfs": fo(c.q_rational_cfs), "rationalLimit_ac": f(c.rational_limit_ac), "tp_h": f(c.tp_h),
        "qUH_cfs": f(c.q_uh_cfs), "qPeak_cfs": f(c.q_peak_cfs), "tPeak_h": f(c.t_peak_h),
        "hydro": hydro_v(&c.hydro, true), "uh": hydro_v(&c.uh, false), "excess_in": f(c.excess_in),
    })).collect();
    let t = &r.totals;
    let a = &r.assumptions;
    json!({
        "catchments": cats,
        "totals": { "area_ft2": f(t.area_ft2), "area_ac": f(t.area_ac), "cn": f(t.cn), "volume_ft3": f(t.volume_ft3),
                    "volume_acft": f(t.volume_acft), "qPeak_cfs": f(t.q_peak_cfs), "tPeak_h": f(t.t_peak_h),
                    "hydro": t.hydro.as_ref().map_or(Value::Null, |h| hydro_v(h, false)) },
        "cell": f(r.cell), "cells": r.cells,
        "storm": { "name": r.storm.name, "P_in": f(r.storm.p_in), "duration_h": f(r.storm.duration_h),
                   "dt_min": f(r.storm.dt_min), "distribution": r.storm.distribution },
        "P2_24_in": f(r.p2_24_in), "uhShape": f(r.uh_shape),
        "assumptions": { "sheetMax_ft": f(a.sheet_max_ft), "channelStart_ac": f(a.channel_start_ac), "channelN": f(a.channel_n),
                         "channelR_ft": f(a.channel_r_ft), "minTc_min": f(a.min_tc_min), "rationalMaxAc": f(a.rational_max_ac),
                         "hsg": a.hsg, "idf_min_h": f(a.idf_min_h), "idf_max_h": f(a.idf_max_h),
                         "upstreamArea": a.upstream_area.as_str() },
    })
}

fn route_v(r: &RouteResult) -> Value {
    json!({
        "name": r.name, "stage0": f(r.stage0), "rimLevel": fo(r.rim_level), "conduitLevel": fo(r.conduit_level),
        "conduitId": r.conduit_id, "weirLen": f(r.weir_len), "peakLevel": f(r.peak_level), "peakT_h": f(r.peak_t_h),
        "peakOut_cfs": f(r.peak_out_cfs), "overtops": r.overtops, "overtopT_h": fo(r.overtop_t_h),
        "throughConduit": r.through_conduit, "conduitT_h": fo(r.conduit_t_h), "freeboard_ft": fo(r.freeboard_ft),
        "volIn_acft": f(r.vol_in_acft), "volOut_acft": f(r.vol_out_acft), "dStorage_acft": f(r.d_storage_acft),
        "balance_pct": f(r.balance_pct), "inflowPeak_cfs": f(r.inflow_peak_cfs),
        "series": r.series.iter().map(|&v| f(v)).collect::<Vec<_>>(), "dt_min": f(r.dt_min),
        "capacityUnknown": r.capacity_unknown,
    })
}

fn nf(v: &Value) -> f64 { v.as_f64().unwrap_or(f64::NAN) }
fn opt(v: &Value) -> Option<f64> { v.as_f64() }
fn opt_s(v: &Value) -> Option<String> { v.as_str().map(|s| s.to_string()) }

/// The rasters a reference job names: inline arrays, or files beside the JSON.
#[derive(Default)]
struct Rasters { lab: Vec<i32>, cov: Option<Vec<u8>>, acc: Option<Vec<f32>> }

fn read_file(dir: &std::path::Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}
fn rasters_of(jv: &Value, dir: &std::path::Path) -> Rasters {
    let data = |r: &Value| -> Option<Vec<f64>> { r["data"].as_array().map(|a| a.iter().map(nf).collect()) };
    let lab = match data(&jv["labels"]) {
        Some(d) => d.iter().map(|&v| v as i32).collect(),
        None => read_file(dir, jv["labels"]["file"].as_str().unwrap()).chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
    };
    let cov = if jv["cover"].is_null() { None } else {
        Some(match data(&jv["cover"]) { Some(d) => d.iter().map(|&v| v as u8).collect(), None => read_file(dir, jv["cover"]["file"].as_str().unwrap()) })
    };
    let acc = if jv["accum"].is_null() { None } else {
        Some(match data(&jv["accum"]) {
            Some(d) => d.iter().map(|&v| v as f32).collect(),
            None => read_file(dir, jv["accum"]["file"].as_str().unwrap()).chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
        })
    };
    Rasters { lab, cov, acc }
}
fn geo(r: &Value) -> (usize, usize, f64, f64, f64) {
    (r["w"].as_u64().unwrap() as usize, r["h"].as_u64().unwrap() as usize, nf(&r["cell"]), nf(&r["x0"]), nf(&r["y0"]))
}

/// A reference job rebuilt field for field, `== null` meaning the default.
fn job_of<'a>(jv: &Value, ras: &'a Rasters) -> RunoffJob<'a> {
    let (w, h, cell, x0, y0) = geo(&jv["labels"]);
    let mut j = RunoffJob::new(LabelRaster { data: &ras.lab, w, h, cell, x0, y0 });
    if let Some(c) = &ras.cov { let (w, h, cell, x0, y0) = geo(&jv["cover"]); j.cover = Some(CoverRaster { data: c, w, h, cell, x0, y0 }); }
    if let Some(a) = &ras.acc { let (w, h, cell, x0, y0) = geo(&jv["accum"]); j.accum = Some(AccumRaster { data: a, w, h, cell, x0, y0 }); }
    j.classes = jv["classes"].as_array().map_or(Vec::new(), |a| a.iter().map(|c| CoverClass {
        id: c["id"].as_u64().unwrap() as usize, key: c["key"].as_str().unwrap().into(),
        cn: c["cn"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), opt(v))).collect()),
        hsg: opt_s(&c["hsg"]), c: opt(&c["c"]), n_sheet: opt(&c["n_sheet"]),
        paved: c["paved"].as_bool().unwrap_or_else(|| c["paved"].as_f64().is_some_and(|v| v != 0.0)),
    }).collect());
    if let Some(o) = jv["hsgOf"].as_object() {
        j.hsg_of = o.iter().map(|(k, v)| (k.parse::<usize>().unwrap(), v.as_str().unwrap_or("").to_string())).collect();
    }
    if let Some(a) = jv["overrides"].as_array() {
        j.overrides = a.iter().map(|o| CoverOverride { ring: support::pts2(&o["ring"]), cls: o["cls"].as_i64().unwrap() }).collect();
    }
    j.catchments = jv["catchments"].as_array().unwrap().iter().map(|c| RunoffCatchment {
        label: c["label"].as_i64().unwrap(), name: opt_s(&c["name"]), kind: opt_s(&c["kind"]), area_ft2: opt(&c["area_ft2"]),
        path: c["path"].as_array().map_or(Vec::new(), |a| a.iter().map(|p| [nf(&p[0]), nf(&p[1]), nf(&p[2])]).collect()),
    }).collect();
    let st = &jv["storm"];
    let dist = st["dist"].as_object().map(|d| Distribution {
        t_h: d["t_h"].as_array().unwrap().iter().map(nf).collect(), f: d["f"].as_array().unwrap().iter().map(nf).collect() });
    j.storm = Storm { name: opt_s(&st["name"]), p_in: opt(&st["P_in"]).unwrap_or(0.0), duration_h: opt(&st["duration_h"]).unwrap_or(f64::NAN),
                      dt_min: opt(&st["dt_min"]).unwrap_or(f64::NAN), dist, dist_name: opt_s(&st["distName"]) };
    j.idf = jv["idf"].as_array().map_or(Vec::new(), |a| a.iter().map(|p| [nf(&p[0]), nf(&p[1])]).collect());
    let num = |k: &str, d: f64| opt(&jv[k]).unwrap_or(d);
    j.p2_24_in = num("P2_24_in", 3.3);
    j.default_class = jv["defaultClass"].as_i64().unwrap_or(-1);
    j.sheet_max_ft = num("sheetMax_ft", 100.0);
    j.channel_start_ac = num("channelStart_ac", 5.0);
    j.channel_n = num("channelN", 0.035);
    j.channel_r_ft = num("channelR_ft", 1.0);
    j.min_tc_min = num("minTc_min", 6.0);
    j.rational_max_ac = num("rationalMaxAc", 200.0);
    j.uh_shape = num("uhShape", sbmm_kernels::runoff::UH_SHAPE);
    j
}

fn special(v: &Value) -> f64 {
    match v {
        Value::String(s) => match s.as_str() { "nan" => f64::NAN, "-0" => -0.0, "inf" => f64::INFINITY, "-inf" => f64::NEG_INFINITY, _ => panic!("{s}") },
        _ => v.as_f64().unwrap(),
    }
}

/// `data/cover.png` decoded the way test/kernels.mjs coverRasterN does it:
/// each pixel's colour looked up in data/cover.json's class palette (0 where
/// none matches), PNG row 0 north, the raster south-up.
fn decode_cover() -> Vec<u8> {
    let meta = read_json("data/cover.json");
    let (w, h) = (meta["grid"]["w"].as_u64().unwrap() as usize, meta["grid"]["h"].as_u64().unwrap() as usize);
    let mut key = std::collections::HashMap::new();
    for c in meta["classes"].as_array().unwrap() {
        let rgb: Vec<u32> = c["rgb"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
        key.insert((rgb[0] << 16) | (rgb[1] << 8) | rgb[2], c["id"].as_u64().unwrap() as u8);
    }
    let bytes = std::fs::read(support::repo().join("data/cover.png")).expect("data/cover.png");
    let mut dec = png::Decoder::new(&bytes[..]);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut rd = dec.read_info().expect("png header");
    let mut buf = vec![0u8; rd.output_buffer_size()];
    let info = rd.next_frame(&mut buf).expect("png frame");
    let ch = match info.color_type { png::ColorType::Rgb => 3, png::ColorType::Rgba => 4, c => panic!("cover.png: {c:?}") };
    assert_eq!((info.width as usize, info.height as usize), (w, h), "cover.png vs cover.json");
    let mut out = vec![0u8; w * h];
    for r in 0..h {
        let line = &buf[r * info.line_size..];
        let dst = (h - 1 - r) * w;
        for i in 0..w {
            let k = ((line[i * ch] as u32) << 16) | ((line[i * ch + 1] as u32) << 8) | line[i * ch + 2] as u32;
            out[dst + i] = key.get(&k).copied().unwrap_or(0);
        }
    }
    out
}

#[test]
#[ignore = "needs SBMM_JS_REF_RUNOFF: the output of tests/support/runoff_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::path::PathBuf::from(std::env::var("SBMM_JS_REF_RUNOFF").expect("set SBMM_JS_REF_RUNOFF"));
    let dir = p.parent().unwrap().to_path_buf();
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let mut total = Cmp::default();

    println!("Math.exp, Math.log, Math.pow");
    {
        let mut n: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
        let mut c = Cmp::default();
        for t in refv["trans"].as_array().unwrap() {
            let fname = t[0].as_str().unwrap();
            let (a, b, want) = (special(&t[1]), if t[2].is_null() { 0.0 } else { special(&t[2]) }, special(&t[3]));
            let (std_v, port) = match fname {
                "exp" => (a.exp(), js_exp(a)),
                "log" => (a.ln(), js_log(a)),
                _ => (a.powf(b), js_pow(a, b)),
            };
            let same = |x: f64| x.to_bits() == want.to_bits() || (x.is_nan() && want.is_nan());
            let e = n.entry(match fname { "exp" => "exp", "log" => "log", _ => "pow" }).or_insert([0; 3]);
            e[0] += 1;
            if !same(std_v) { e[1] += 1; }
            c.n += 1;
            if !same(port) {
                e[2] += 1;
                c.diff += 1;
                c.max = c.max.max((port - want).abs());
                if c.first.len() < 12 { c.first.push(format!("{fname}({a:?}, {b:?}): rust {port:?} js {want:?}")); }
            }
        }
        for (k, v) in &n {
            println!("  Math.{k:<4} {:>7} arguments: the platform's f64 differs from V8 on {:>6}, the port on {}", v[0], v[1], v[2]);
        }
        c.report("transcendentals (the port)");
        total.add(c);
    }

    println!("the synthetic cases (§12 and the corners)");
    for s in refv["synth"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let ras = rasters_of(&s["job"], &dir);
        let r = runoff(&job_of(&s["job"], &ras));
        let mut c = Cmp::default();
        c.walk(name, &ser(&r), &s["result"]);
        c.report(name);
        total.add(c);
    }

    println!("the inputs");
    {
        let t0 = std::time::Instant::now();
        let cov = decode_cover();
        let file = read_file(&dir, refv["files"]["cover.u8"].as_str().unwrap());
        let same = cov == file;
        println!("  data/cover.png decoded natively in {:.2} s: {} cells, {}", t0.elapsed().as_secs_f64(), cov.len(),
                 if same { "equal to the JavaScript's cover raster" } else { "DIFFERENT" });
        let mut c = Cmp::default();
        c.n += 1;
        if !same { c.bad("cover raster", "the native decode differs".into()); }
        total.add(c);
    }

    println!("the site (§12.5, §12.6)");
    let mut times: Vec<String> = Vec::new();
    let mut first_result: Option<RunoffResult> = None;
    for e in refv["site"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let ras = rasters_of(&e["job"], &dir);
        let job = job_of(&e["job"], &ras);
        let t0 = std::time::Instant::now();
        let r = runoff(&job);
        let secs = t0.elapsed().as_secs_f64();
        times.push(format!("{name}: native {:.1} ms, JavaScript {} ms", secs * 1000.0, e["ms"]));
        let mut c = Cmp::default();
        c.walk(name, &ser(&r), &e["result"]);
        c.report(name);
        total.add(c);

        if name == "25-yr 24-h IA accum" { recorded(&r, e); }
        if name.starts_with("25-yr 24-h IA proxy") {
            for c in &r.catchments { assert!(!c.tc_accum, "the proxy run says it used the proxy"); }
            exact("  the proxy run names its upstream area", r.assumptions.upstream_area.as_str(),
                  "linear in path length (v14 Phase 2 approximation)");
        }
        if e["first"].as_bool() == Some(true) { first_result = Some(r); }
    }

    println!("routeOne");
    for e in refv["routes"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let sv = &e["spec"];
        let stage: Vec<StageRow> = sv["stage"].as_array().unwrap().iter()
            .map(|q| StageRow { level: nf(&q["level"]), area_ft2: nf(&q["area_ft2"]), storage_ft3: nf(&q["storage_ft3"]) }).collect();
        let mut inflow: Vec<f64> = sv["inflow"].as_array().unwrap().iter().map(nf).collect();
        // the three ponds route the first-capture run's own hydrograph: take
        // it from the NATIVE run, so the chain kernel -> routing is native end to end
        if let (Some(lab), Some(fr)) = (e["firstLabel"].as_i64(), &first_result) {
            let c = fr.catchments.iter().find(|c| c.label == lab).expect("the pond's catchment");
            let mut cc = Cmp::default();
            cc.walk(&format!("{name} inflow"), &Value::Array(c.hydro.q.iter().map(|&v| f(v)).collect()), &sv["inflow"]);
            if cc.diff > 0 { cc.report(&format!("{name} inflow")); }
            total.add(cc);
            inflow = c.hydro.q.clone();
        }
        let spec = RouteSpec { name: sv["name"].as_str().unwrap().into(), stage: &stage, rim_level: opt(&sv["rimLevel"]),
                               weir_len: nf(&sv["weirLen"]), conduit_level: opt(&sv["conduitLevel"]),
                               conduit_id: opt_s(&sv["conduitId"]), inflow: &inflow, dt_min: nf(&sv["dtMin"]) };
        let t0 = std::time::Instant::now();
        let r = route_one(&spec).expect("a stage table");
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        times.push(format!("route {name}: native {ms:.2} ms, JavaScript {:.2} ms", nf(&e["ms"])));
        let mut c = Cmp::default();
        c.walk(&format!("route {name}"), &route_v(&r), &e["result"]);
        c.report(&format!("route {name}"));
        total.add(c);
        recorded_pond(&e["via"], &r);
    }
    for t in &times { println!("  {t}"); }
    total.report("ALL");
    assert_eq!(total.diff, 0, "values that are not bit-identical");
}

/// The numbers `RUNOFF_REC` in test/kernels.mjs records, with its tolerances:
/// the provisional 25-year 24-hour storm with the accumulation raster.
fn recorded(r: &RunoffResult, e: &Value) {
    println!("  the recorded numbers (RUNOFF_REC)");
    check("the storm's depth (in)", r.storm.p_in, 6.4, 0.001);
    check("site area, Phase 1's own (ac)", r.totals.area_ac, 978.49, 0.05);
    check("site composite CN", r.totals.cn, 82.2, 0.5);
    check("site runoff volume (ac-ft)", r.totals.volume_acft, 356.69, 1.0);
    check("site peak, SCS (cfs, +/- 2 %)", r.totals.q_peak_cfs, 1034.8, 1034.8 * 0.02);
    let id_of = |label: i64| -> String {
        e["ids"].as_array().unwrap().iter().find(|q| q["label"].as_i64() == Some(label)).map_or(String::new(), |q| q["id"].as_str().unwrap().into())
    };
    for (id, vol, tc, peak) in [("lake", 146.49, 54.6, 438.9), ("off", 103.87, 6.5, 427.7), ("outfall:storm_main_lower", 106.34, 27.8, 392.7)] {
        let c = r.catchments.iter().find(|c| id_of(c.label) == id).unwrap_or_else(|| panic!("the {id} catchment"));
        check(&format!("{id}: volume (ac-ft)"), c.volume_acft, vol, 0.5);
        check(&format!("  Tc from the real accumulation (min)"), c.tc_min, tc, 0.5);
        check(&format!("  SCS peak (cfs, +/- 3 %)"), c.q_peak_cfs, peak, (peak * 0.03f64).max(1.0));
        exact("  it says it read the accumulation", c.tc_accum, true);
    }
    for c in &r.catchments {
        if c.area_ac > 200.0 { exact(&format!("no Rational peak above 200 ac ({:.2} ac)", c.area_ac), c.q_rational_cfs, None); }
    }
    let sum: f64 = r.catchments.iter().map(|c| c.volume_ft3).sum();
    check("the catchment volumes add to the site's (ac-ft)", sum / AC, r.totals.volume_acft, 0.01);
    exact("every catchment has a curve number", r.catchments.iter().all(|c| !c.cn.is_nan()), true);
}

/// `RUNOFF_REC.ponds`: the v13 rim and conduit goldens and the routed peaks.
fn recorded_pond(via: &Value, r: &RouteResult) {
    let Some(via) = via.as_str() else { return };
    let (rim, conduit, peak) = match via {
        "herman_pipe_s" => (1343.84, 1341.55, 1337.27),
        "pond_culvert" => (1416.04, 1415.74, 1415.75),
        "green_outlet" => (1399.14, 1394.50, 1393.11),
        _ => return,
    };
    check(&format!("{}: rim spill (the v13 golden, ft)", r.name), r.rim_level.unwrap(), rim, 0.02);
    check("  its conduit spill (the v13 golden, ft)", r.conduit_level.unwrap(), conduit, 0.02);
    check("  routed peak stage (recorded, ft)", r.peak_level, peak, 0.05);
    exact("  overtops the rim? (recorded)", r.overtops, false);
    check("  volume balance (%)", r.balance_pct, 0.0, 0.5);
}
