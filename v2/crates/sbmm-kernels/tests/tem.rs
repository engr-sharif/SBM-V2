//! The TEM gridding (`tem`) against `test/kernels.mjs`'s `tem` section
//! (§16.2–16.4: units, the identities, the app's job and the soundings on the
//! lidar), each with the harness's own numbers and tolerance. §16.1 runs the
//! contractor's viewer script itself and has no native restatement; what it
//! proves of the kernel is covered by the identity test below.
//!
//! And (ignored unless `SBMM_JS_REF_TEM` names a file) the JavaScript itself,
//! value by value, for all four TEM kernels — `tem` for every method at the
//! app's job and at a 40-ft cell and on the viewer's own data, `temmap`,
//! `temwaste` and `temseep` over the 20-ft kriged model as the app builds the
//! jobs and with their main switches the other way, the harness's synthetic
//! cases, and V8's `Math.log10`, `Math.pow(10, x)`, `Math.exp` and
//! `Math.hypot` over a spread of arguments:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/tem_ref.mjs /tmp/tem/tem_ref.json
//! SBMM_JS_REF_TEM=/tmp/tem/tem_ref.json cargo test -p sbmm-kernels --release --test tem -- --ignored --nocapture
//! ```
//!
//! Run with `-- --nocapture` to see the numbers.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod support;
#[path = "support/tem_data.rs"]
mod tem_data;

use sbmm_kernels::geom::{hypot, js_exp, js_log10, js_pow};
use sbmm_kernels::{
    elev_of, tem, temmap, temseep, temwaste, TemDatum, TemDir, TemMapJob, TemMapResult, TemMapWhat, TemMethod,
    TemModel, TemResult, TemSeepJob, TemSeepResult, TemStats, TemWasteJob, TemWasteResult, VgType, WasteCv,
    WasteHole, WasteMethod,
};
use serde_json::{json, Map, Value};
use support::check;
use tem_data::*;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<52} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
fn at_most(name: &str, got: f64, most: f64) {
    println!("  {}  {:<52} {:e}   <= {:e}", if got <= most { "PASS" } else { "FAIL" }, name, got, most);
    assert!(got <= most, "{name}: {got} > {most}");
}
/// `+v.toFixed(d)` for a check that rounds before comparing, as the harness does.
fn fixed(v: f64, d: usize) -> f64 { sbmm_kernels::js_to_fixed(v, d) }

// ============ §16.2 units: the same job in feet is the same grid ============

#[test]
fn units_feet_is_metres() {
    println!("§16.2  units: the same job in feet is the same grid");
    let v = viewer();
    let m = tem(&viewer_job(TemMethod::Krig)).unwrap();
    let s = TEM_FT;
    let (x, y, z): (Vec<f64>, Vec<f64>, Vec<f64>) =
        (v.e.iter().map(|q| q * s).collect(), v.n.iter().map(|q| q * s).collect(), v.z.iter().map(|q| q * s).collect());
    let mut jf = viewer_job(TemMethod::Krig);
    jf.x = &x; jf.y = &y; jf.z = &z;
    jf.cell *= s; jf.blank *= s; jf.vg.range *= s;
    let f = tem(&jf).unwrap();
    let n = m.nx * m.ny;
    let (mut worst, mut mask_mis) = (0f64, 0);
    for id in 0..n {
        if f.mask[id] != m.mask[id] { mask_mis += 1; }
        if m.mask[id] == 0 { continue; }
        for l in 0..m.nl { worst = worst.max((f.log[l * n + id] - m.log[l * n + id]).abs() as f64); }
    }
    exact("feet grid = metre grid", (f.nx, f.ny), (m.nx, m.ny));
    exact("feet mask = metre mask", mask_mis, 0);
    at_most("worst |d log10 rho|, ft vs m", worst, 1e-5);
}

// ===================== §16.3 identities =====================================

/// A constant field comes back as the constant from every method: kriging
/// weights sum to one, IDW is a weighted mean, the relaxation's fixed nodes
/// and its initial guess are all the constant. At the viewer's 6-m cell, as
/// the harness runs it.
#[test]
fn constant_field_every_method() {
    println!("§16.3  a constant field is reproduced by every method");
    let v = viewer();
    let cst: Vec<f64> = v.r.iter().map(|_| 37.5).collect();
    let l0 = js_log10(37.5);
    for m in [TemMethod::Krig, TemMethod::Idw, TemMethod::Nn, TemMethod::Mc] {
        let mut j = viewer_job(m);
        j.r = &cst;
        let r = tem(&j).unwrap();
        let n = r.nx * r.ny;
        let mut worst = 0f64;
        for (i, &q) in r.log.iter().enumerate() {
            if !q.is_nan() && r.mask[i % n] != 0 { worst = worst.max((q as f64 - l0).abs()); }
        }
        // the grid is Float32, so the constant comes back rounded to it
        at_most(&format!("constant field, {}", m.as_str()), (worst - ((l0 as f32) as f64 - l0).abs()).abs(), 1e-12);
    }
}

/// A node is inside the blanking distance exactly when a sounding is within
/// it — brute force over every 7th node of the viewer's kriged grid.
#[test]
fn blanking_is_nearest_sounding() {
    println!("§16.3  blanking = nearest sounding <= blank");
    let v = viewer();
    let m = tem(&viewer_job(TemMethod::Nn)).unwrap();
    let mut bad = 0;
    let mut id = 0;
    while id < m.nx * m.ny {
        let x = m.x0 + (id % m.nx) as f64 * m.dx;
        let y = m.y0 + (id / m.nx) as f64 * m.dx;
        let mut d = f64::INFINITY;
        for i in 0..v.e.len() { d = d.min(hypot(v.e[i] - x, v.n[i] - y)); }
        if (if d <= 18.0 { 1 } else { 0 }) != m.mask[id] { bad += 1; }
        id += 7;
    }
    exact("blanking = nearest sounding <= blank", bad, 0);
}

// ========== §16.4 the app's job and the soundings on the lidar ==============

#[test]
fn app_job_and_soundings_on_lidar() {
    println!("§16.4  the app's job (State Plane feet) and the soundings on the lidar");
    let s = soundings();
    let v = viewer();
    exact("soundings x layers", (s.x.len(), s.nl), (v.e.len(), v.nl));
    let stack = support::stack();
    let mut dz = Vec::new();
    let mut nodata = 0;
    for i in 0..s.x.len() {
        let g = elev_of(stack, s.x[i], s.y[i]);
        if !g.is_finite() { nodata += 1; continue; }
        dz.push(s.z[i] - g);
    }
    dz.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| dz[(p * (dz.len() - 1) as f64).floor() as usize];
    exact("soundings on surveyed lidar", nodata, 0);
    check("sounding z - lidar, median (ft)", fixed(q(0.5), 2), 0.0, 0.5);
    at_most("|sounding z - lidar|, p95 (ft)", fixed((-q(0.025)).max(q(0.975)), 2), 1.5);

    let t0 = std::time::Instant::now();
    let a = app_model();
    println!("        tem, app job (krig, 20 ft): {:.2} s natively", t0.elapsed().as_secs_f64());
    // the fitted range in feet is the metric one scaled: the search runs over
    // the same metre-equivalent ranges as the viewer's own fit
    let mut jv = viewer_job(TemMethod::Nn);
    jv.vg.fit = true;
    let fit_mine = tem(&jv).unwrap().vg;
    check("fitted range, ft / 3937*1200 (m)", fixed(a.vg.range / TEM_FT, 3), fit_mine.range, 0.01);
    exact("fitted nugget share and sill", (a.vg.nug, a.vg.sill), (fit_mine.nug, fit_mine.sill));
    exact("the viewer's fit (recorded from the JavaScript)", (fit_mine.range, fit_mine.nug, fit_mine.sill), (150.0, 0.07, 1.15));
    // the app's grid against the viewer's at the soundings themselves: two
    // grids on two datums sampled at the same 1,032 places
    let vk = tem(&viewer_job(TemMethod::Krig)).unwrap();
    let at = |g: &TemResult, x: f64, y: f64, l: usize| -> f64 {
        let gx = sbmm_kernels::js_round((x - g.x0) / g.dx);
        let gy = sbmm_kernels::js_round((y - g.y0) / g.dx);
        if gx < 0.0 || gy < 0.0 || gx >= g.nx as f64 || gy >= g.ny as f64 { return f64::NAN; }
        g.log[l * g.nx * g.ny + gy as usize * g.nx + gx as usize] as f64
    };
    let mut diffs = Vec::new();
    for i in 0..s.x.len() {
        for l in [2, 8, 14] {
            let (p, q) = (at(a, s.x[i], s.y[i], l), at(&vk, v.e[i], v.n[i], l));
            if p.is_finite() && q.is_finite() { diffs.push((p - q).abs()); }
        }
    }
    diffs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    at_most("app vs viewer at soundings, median (log10)", fixed(diffs[diffs.len() >> 1], 4), 0.02);
    // the handover file's grid: 3,305 nodes inside the blanking distance
    exact("app grid (recorded)", (a.nx, a.ny, a.nodes), (69, 79, 3305));
    exact("app variogram (recorded from the JavaScript)", (fixed(a.vg.range, 2), a.vg.nug, a.vg.sill), (492.12, 0.07, 1.15));
}

/// The two error paths a caller can reach with ordinary arguments.
#[test]
fn errors_in_the_javascripts_words() {
    let s = soundings();
    let mut j = app_job(TemMethod::Nn, 20.0);
    j.r = &s.r[..s.r.len() - 1];
    exact("soundings and layers that do not match", tem(&j).unwrap_err().0, "tem: soundings and layers do not match".to_string());
    let mut j = app_job(TemMethod::Nn, 0.05);
    j.blank = 1.0;
    let e = tem(&j).unwrap_err().0;
    exact("a grid that is too fine", e.starts_with("tem: a ") && e.ends_with(" grid is too fine"), true);
}

// ===================== the identity against the JavaScript ==================

#[derive(Default)]
struct Cmp { n: usize, diff: usize, max: f64, first: Vec<String> }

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
    fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        match (a, b) {
            (Value::Null, Value::Null) => { self.n += 1; }
            (Value::Number(_), Value::Number(_)) => self.num(path, a.as_f64().unwrap(), b.as_f64().unwrap()),
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort();
                keys.dedup();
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
        println!("  {:<44} {:>9} values, {:>4} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

fn f(v: f64) -> Value { if v.is_finite() { json!(v) } else { Value::Null } }
fn fo(v: Option<f64>) -> Value { v.map_or(Value::Null, f) }
fn fv(v: &[f64]) -> Value { Value::Array(v.iter().map(|&x| f(x)).collect()) }

/// The two 32-bit hashes `tem_ref.mjs` takes of a raster's bytes.
fn hashes(bytes: &[u8]) -> [u32; 2] {
    let (mut h1, mut h2) = (0x811c9dc5u32, 0x01000193u32 ^ 0x5bd1e995u32);
    for &b in bytes {
        h1 = (h1 ^ b as u32).wrapping_mul(0x01000193);
        h2 = (h2 ^ b as u32).wrapping_mul(0x5bd1e995);
        h2 ^= h2 >> 15;
    }
    [h1, h2]
}

struct Ser { limit: usize, step: usize }

impl Ser {
    fn raw(&self, vals: &[f64], bytes: &[u8]) -> Value {
        if vals.len() <= self.limit { return fv(vals); }
        let sample: Vec<Value> = vals.iter().step_by(self.step).map(|&v| f(v)).collect();
        json!({ "n": vals.len(), "hash": hashes(bytes), "sample": sample })
    }
    fn f32s(&self, a: &[f32]) -> Value {
        let v: Vec<f64> = a.iter().map(|&x| x as f64).collect();
        let b: Vec<u8> = a.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.raw(&v, &b)
    }
    fn u8s(&self, a: &[u8]) -> Value { self.raw(&a.iter().map(|&x| x as f64).collect::<Vec<_>>(), a) }
    fn i32s(&self, a: &[i32]) -> Value {
        let b: Vec<u8> = a.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.raw(&a.iter().map(|&x| x as f64).collect::<Vec<_>>(), &b)
    }

    fn tem(&self, r: &TemResult) -> Value {
        let vg = |v: &sbmm_kernels::Variogram| json!({ "type": v.kind.as_str(), "range": f(v.range), "nug": f(v.nug), "sill": f(v.sill) });
        json!({
            "nx": r.nx, "ny": r.ny, "dx": f(r.dx), "x0": f(r.x0), "y0": f(r.y0), "nl": r.nl, "method": r.method.as_str(),
            "blank": f(r.blank), "mask": self.u8s(&r.mask), "surf": self.f32s(&r.surf), "log": self.f32s(&r.log),
            "sig": r.sig.as_ref().map_or(Value::Null, |s| self.f32s(s)), "nodes": r.nodes,
            "vg": vg(&r.vg), "vgs": r.vgs.as_ref().map_or(Value::Null, |v| Value::Array(v.iter().map(vg).collect())),
            "fitted": r.fitted,
            "exp": { "h": fv(&r.exp.h), "c": fv(&r.exp.c), "pooled": fv(&r.exp.pooled), "lag": f(r.exp.lag) },
            "lmean": fv(&r.lmean), "lstd": fv(&r.lstd),
        })
    }

    fn map(&self, r: &TemMapResult) -> Value {
        let st = |s: &TemStats| json!({ "n": s.n, "min": f(s.min), "p02": f(s.p02), "p10": f(s.p10), "p25": f(s.p25),
            "p50": f(s.p50), "p75": f(s.p75), "p90": f(s.p90), "p98": f(s.p98), "max": f(s.max), "mean": f(s.mean) });
        match r {
            TemMapResult::Interval(i) => json!({
                "what": "interval", "nx": i.nx, "ny": i.ny, "dx": f(i.dx), "x0": f(i.x0), "y0": f(i.y0),
                "datum": if i.datum == TemDatum::Elev { "elev" } else { "depth" }, "a": f(i.a), "b": f(i.b),
                "want": f(i.want), "minCover": f(i.min_cover),
                "thick": self.f32s(&i.thick), "rhoG": self.f32s(&i.rho_g), "rhoL": self.f32s(&i.rho_l),
                "rhoT": self.f32s(&i.rho_t), "cond": self.f32s(&i.cond), "aniso": self.f32s(&i.aniso),
                "n": i.n, "full": i.full, "partial": i.partial, "none": i.none, "area_ft2": f(i.area_ft2),
                "stats": { "rhoG": st(&i.stats.rho_g), "rhoL": st(&i.stats.rho_l), "rhoT": st(&i.stats.rho_t),
                           "cond": st(&i.stats.cond), "aniso": st(&i.stats.aniso), "thick": st(&i.stats.thick) },
            }),
            TemMapResult::Top(t) => json!({
                "what": "top", "nx": t.nx, "ny": t.ny, "dx": f(t.dx), "x0": f(t.x0), "y0": f(t.y0), "thr": f(t.thr),
                "dir": if t.dir == TemDir::Above { "above" } else { "below" }, "from": f(t.from), "blend": t.blend,
                "depth": self.f32s(&t.depth), "thick": self.f32s(&t.thick), "elev": self.f32s(&t.elev),
                "open": self.u8s(&t.open), "atStart": self.u8s(&t.at_start), "found": t.found, "never": t.never,
                "atStartN": t.at_start_n, "openN": t.open_n, "area_ft2": f(t.area_ft2),
                "stats": { "depth": st(&t.stats.depth), "thick": st(&t.stats.thick) },
            }),
            TemMapResult::Support(s) => json!({
                "what": "support", "nx": s.nx, "ny": s.ny, "dx": f(s.dx), "x0": f(s.x0), "y0": f(s.y0),
                "dist": self.f32s(&s.dist), "near": self.i32s(&s.near), "spacing": f(s.spacing), "soundings": s.soundings,
                "stats": st(&s.stats),
            }),
        }
    }

    fn waste(&self, r: &TemWasteResult) -> Value {
        let cv = |c: &Option<WasteCv>| c.as_ref().map_or(Value::Null, |c| json!({
            "rmse": f(c.rmse), "n": c.n, "range": f(c.range), "nugRatio": f(c.nug_ratio), "sill": f(c.sill),
            "holes": c.holes, "r": fo(c.r), "a": fo(c.a), "b": fo(c.b) }));
        json!({
            "nx": r.nx, "ny": r.ny, "dx": f(r.dx), "x0": f(r.x0), "y0": f(r.y0),
            "depth": self.f32s(&r.depth), "se": self.f32s(&r.se), "cov": self.f32s(&r.cov),
            "method": r.method.as_str(), "asked": r.asked.as_str(), "breakFt": f(r.break_ft), "gain": f(r.gain),
            "cv": { "borings": cv(&r.cv.borings), "tem": cv(&r.cv.tem), "mean": { "rmse": f(r.cv.mean.rmse), "n": r.cv.mean.n } },
            "holes": r.holes.iter().map(|h| json!({ "id": h.id, "x": f(h.x), "y": f(h.y), "d": f(h.d), "s": fo(h.s),
                                                     "inSurvey": h.in_survey, "loo": fo(h.loo) })).collect::<Vec<_>>(),
            "cells": r.cells, "volume_yd3": f(r.volume_yd3), "area_ft2": f(r.area_ft2), "mean_ft": f(r.mean_ft),
            "max_ft": f(r.max_ft),
            "targets": r.targets.iter().map(|t| json!({ "x": f(t.x), "y": f(t.y), "depth": f(t.depth), "se": f(t.se), "s": f(t.s) })).collect::<Vec<_>>(),
            "spacing": f(r.spacing),
        })
    }

    fn seep(&self, r: &TemSeepResult) -> Value {
        let p2 = |p: &[f64; 2]| json!([f(p[0]), f(p[1])]);
        json!({
            "nx": r.nx, "ny": r.ny, "dx": f(r.dx), "x0": f(r.x0), "y0": f(r.y0), "zTop": f(r.z_top), "zBot": f(r.z_bot),
            "thr": f(r.thr), "thrAuto": r.thr_auto, "thrPct": f(r.thr_pct),
            "rho": self.f32s(&r.rho), "cond": self.f32s(&r.cond), "below": self.u8s(&r.below), "linked": self.u8s(&r.linked),
            "linkedZones": r.linked_zones, "area_ft2": f(r.area_ft2),
            "stats": { "n": r.stats.n, "p10": f(r.stats.p10), "p50": f(r.stats.p50), "p90": f(r.stats.p90),
                       "min": f(r.stats.min), "max": f(r.stats.max) },
            "route": r.route.as_ref().map_or(Value::Null, |q| json!({
                "nodes": q.nodes, "pts": q.pts.iter().map(p2).collect::<Vec<_>>(), "rho": fv(&q.rho),
                "length_ft": f(q.length_ft), "bottleneck": f(q.bottleneck), "at": p2(&q.at), "median": f(q.median),
                "belowFrac": f(q.below_frac), "resistance": f(q.resistance), "start": p2(&q.start), "end": p2(&q.end) })),
            "srcN": r.src_n, "dstN": r.dst_n,
        })
    }
}

fn num_of(v: &Value) -> Option<f64> { v.as_f64() }
fn arr_f64(v: &Value) -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect() }
fn arr_f32(v: &Value) -> Vec<f32> { v.as_array().unwrap().iter().map(|x| x.as_f64().map_or(f32::NAN, |q| q as f32)).collect() }
fn arr_u8(v: &Value) -> Vec<u8> { v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect() }

/// A `tem` job from its JSON (the soundings named by `src`).
fn tem_job(src: &str, jv: &Value, cst: &'static [f64]) -> sbmm_kernels::TemJob<'static> {
    let mut j = if src == "app" { app_job(TemMethod::Krig, 20.0) } else { viewer_job(TemMethod::Krig) };
    if src == "viewer-constant" { j.r = cst; }
    j.method = match jv["method"].as_str().unwrap_or("krig") {
        "krig" => TemMethod::Krig, "mc" => TemMethod::Mc, "idw" => TemMethod::Idw, "nn" => TemMethod::Nn, m => panic!("{m}"),
    };
    j.cell = num_of(&jv["cell"]).unwrap_or(f64::NAN);
    j.blank = num_of(&jv["blank"]).unwrap_or(f64::NAN);
    let vg = &jv["vg"];
    j.vg.kind = match vg["type"].as_str().unwrap_or("sph") { "sph" => VgType::Sph, "exp" => VgType::Exp, _ => VgType::Gau };
    j.vg.range = num_of(&vg["range"]).unwrap_or(f64::NAN);
    j.vg.nug = num_of(&vg["nug"]);
    j.vg.sill = num_of(&vg["sill"]).unwrap_or(f64::NAN);
    j.vg.k = vg["k"].as_u64().unwrap_or(0) as usize;
    j.vg.per = vg["per"].as_bool().unwrap_or(false);
    j.vg.fit = vg["fit"].as_bool().unwrap_or(false);
    j.vg.lag = num_of(&vg["lag"]).unwrap_or(f64::NAN);
    j.vg.nb = vg["nb"].as_u64().unwrap_or(0) as usize;
    j.vg.rmin = num_of(&vg["rmin"]).unwrap_or(f64::NAN);
    j.vg.rmax = num_of(&vg["rmax"]).unwrap_or(f64::NAN);
    j.vg.rstep = num_of(&vg["rstep"]).unwrap_or(f64::NAN);
    j.mc.t = num_of(&jv["mc"]["t"]);
    j.mc.it = jv["mc"]["it"].as_u64().unwrap_or(0) as usize;
    j.idw.p = num_of(&jv["idw"]["p"]).unwrap_or(f64::NAN);
    j.idw.k = jv["idw"]["k"].as_u64().unwrap_or(0) as usize;
    j
}

/// The map fields of a `temmap` job from its JSON, onto a job for `model`.
fn map_job<'a>(model: TemModel<'a>, jv: &Value, x: &'a [f64], y: &'a [f64]) -> TemMapJob<'a> {
    let what = match jv["what"].as_str().unwrap() { "interval" => TemMapWhat::Interval, "top" => TemMapWhat::Top, _ => TemMapWhat::Support };
    let mut j = TemMapJob::new(model, what);
    j.datum = if jv["datum"].as_str() == Some("elev") { TemDatum::Elev } else { TemDatum::Depth };
    j.a = num_of(&jv["a"]).unwrap_or(f64::NAN);
    j.b = num_of(&jv["b"]).unwrap_or(f64::NAN);
    if let Some(v) = num_of(&jv["minCover"]) { j.min_cover = v; }
    j.thr = num_of(&jv["thr"]).unwrap_or(f64::NAN);
    j.dir = if jv["dir"].as_str() == Some("above") { TemDir::Above } else { TemDir::Below };
    j.from = num_of(&jv["from"]).unwrap_or(0.0);
    j.blend = jv["blend"].as_bool().unwrap_or(false);
    j.x = x;
    j.y = y;
    j
}

/// The fields of a `temwaste` job from its JSON.
fn waste_job<'a>(model: TemModel<'a>, jv: &Value) -> TemWasteJob<'a> {
    let holes: Vec<WasteHole> = jv["holes"].as_array().unwrap().iter().map(|h| WasteHole {
        id: h["id"].as_str().unwrap().to_string(), x: h["x"].as_f64().unwrap_or(f64::NAN),
        y: h["y"].as_f64().unwrap_or(f64::NAN), d: h["d"].as_f64().unwrap_or(f64::NAN) }).collect();
    let mut j = TemWasteJob::new(model, holes);
    j.method = match jv["method"].as_str() { Some("borings") => WasteMethod::Borings, Some("tem") => WasteMethod::Tem, _ => WasteMethod::Auto };
    if let Some(v) = num_of(&jv["breakFt"]) { j.break_ft = v; }
    j.targets = jv["targets"].as_u64().map(|v| v as usize);
    if let Some(v) = num_of(&jv["spacing"]) { j.spacing = v; }
    if let Some(v) = num_of(&jv["gain"]) { j.gain = v; }
    if let Some(a) = jv["ranges"].as_array() { j.ranges = a.iter().map(|x| x.as_f64().unwrap()).collect(); }
    if let Some(a) = jv["nugs"].as_array() { j.nugs = a.iter().map(|x| x.as_f64().unwrap()).collect(); }
    j
}

/// The fields of a `temseep` job from its JSON.
fn seep_job<'a>(model: TemModel<'a>, jv: &Value, src: Option<&'a [u8]>, dst: Option<&'a [u8]>) -> TemSeepJob<'a> {
    let mut j = TemSeepJob::new(model, jv["zTop"].as_f64().unwrap(), jv["zBot"].as_f64().unwrap());
    j.thr = num_of(&jv["thr"]).unwrap_or(f64::NAN);
    j.thr_pct = num_of(&jv["thrPct"]).unwrap_or(f64::NAN);
    j.src = src;
    j.dst = dst;
    j
}

/// A synthetic model written whole into the reference.
struct SynthIn { nx: usize, ny: usize, dx: f64, x0: f64, y0: f64, nl: usize, mask: Vec<u8>, log: Vec<f32>,
                 surf: Option<Vec<f32>>, top: Vec<f64>, bot: Vec<f64>, x: Vec<f64>, y: Vec<f64>,
                 src: Option<Vec<u8>>, dst: Option<Vec<u8>> }

impl SynthIn {
    fn of(jv: &Value) -> SynthIn {
        let u = |k: &str| jv[k].as_u64().unwrap() as usize;
        SynthIn {
            nx: u("nx"), ny: u("ny"), dx: jv["dx"].as_f64().unwrap(), x0: jv["x0"].as_f64().unwrap(), y0: jv["y0"].as_f64().unwrap(),
            nl: u("nl"), mask: arr_u8(&jv["mask"]), log: arr_f32(&jv["log"]),
            surf: jv.get("surf").filter(|v| v.is_array()).map(arr_f32), top: arr_f64(&jv["top_ft"]), bot: arr_f64(&jv["bot_ft"]),
            x: jv.get("x").filter(|v| v.is_array()).map_or(Vec::new(), arr_f64),
            y: jv.get("y").filter(|v| v.is_array()).map_or(Vec::new(), arr_f64),
            src: jv.get("src").filter(|v| v.is_array()).map(arr_u8), dst: jv.get("dst").filter(|v| v.is_array()).map(arr_u8),
        }
    }
    fn model(&self) -> TemModel<'_> {
        TemModel { nx: self.nx, ny: self.ny, dx: self.dx, x0: self.x0, y0: self.y0, nl: self.nl, mask: &self.mask,
                   log: &self.log, surf: self.surf.as_deref(), top_ft: &self.top, bot_ft: &self.bot }
    }
}

fn special(v: &Value) -> f64 {
    match v {
        Value::String(s) => match s.as_str() { "nan" => f64::NAN, "-0" => -0.0, "inf" => f64::INFINITY, "-inf" => f64::NEG_INFINITY, _ => panic!("{s}") },
        _ => v.as_f64().unwrap(),
    }
}

#[test]
#[ignore = "needs SBMM_JS_REF_TEM: the output of tests/support/tem_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::path::PathBuf::from(std::env::var("SBMM_JS_REF_TEM").expect("set SBMM_JS_REF_TEM"));
    let dir = p.parent().unwrap().to_path_buf();
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let ser = Ser { limit: refv["limit"].as_u64().unwrap() as usize, step: refv["step"].as_u64().unwrap() as usize };
    let raw = |k: &str| std::fs::read(dir.join(refv["files"][k].as_str().unwrap())).expect("a raster file");
    let mut total = Cmp::default();
    let mut times: Vec<String> = Vec::new();

    println!("V8's Math functions (the port / the platform's own, not bit-identical to node)");
    {
        let mut per: Map<String, Value> = Map::new();
        let mut c = Cmp::default();
        for (k, t) in refv["trans"].as_array().unwrap().iter().enumerate() {
            let name = t[0].as_str().unwrap();
            let (a, b, r) = (special(&t[1]), if t[2].is_null() { f64::NAN } else { special(&t[2]) }, special(&t[3]));
            let (mine, plat) = match name {
                "log10" => (js_log10(a), a.log10()),
                "pow10" => (js_pow(a, b), a.powf(b)),
                "exp" => (js_exp(a), a.exp()),
                "hypot" => (hypot(a, b), a.hypot(b)),
                _ => panic!("{name}"),
            };
            let e = per.entry(name.to_string()).or_insert(json!([0, 0, 0]));
            let same = |x: f64| x.to_bits() == r.to_bits() || (x.is_nan() && r.is_nan());
            e[0] = json!(e[0].as_u64().unwrap() + 1);
            if !same(mine) { e[1] = json!(e[1].as_u64().unwrap() + 1); }
            if !same(plat) { e[2] = json!(e[2].as_u64().unwrap() + 1); }
            c.num(&format!("{name}[{k}]"), mine, r);
        }
        for (k, v) in &per { println!("  {:<8} {:>7} arguments: the port {:>5} not bit-identical, the platform's {:>6}", k, v[0], v[1], v[2]); }
        c.report("Math");
        total.add(c);
    }

    println!("tem");
    let v = viewer();
    let cst: &'static [f64] = Box::leak(v.r.iter().map(|_| 37.5).collect::<Vec<f64>>().into_boxed_slice());
    let mut app: Option<TemResult> = None;
    for e in refv["tem"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let j = tem_job(e["src"].as_str().unwrap(), &e["job"], cst);
        let t0 = std::time::Instant::now();
        let r = tem(&j).expect("tem");
        times.push(format!("{name}: native {:.0} ms, JavaScript {:.0} ms", t0.elapsed().as_secs_f64() * 1e3, e["ms"].as_f64().unwrap()));
        let mut c = Cmp::default();
        c.walk(name, &ser.tem(&r), &e["result"]);
        c.report(name);
        total.add(c);
        if name == "app 20 ft krig" { app = Some(r); }
    }
    // the model the downstream kernels read, as the JavaScript wrote it
    let gh = &refv["grid"];
    let (nx, ny) = (gh["nx"].as_u64().unwrap() as usize, gh["ny"].as_u64().unwrap() as usize);
    let lg: Vec<f32> = raw("log.f32").chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let sf: Vec<f32> = raw("surf.f32").chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let mk = raw("mask.u8");
    let dry = raw("dry.u8");
    let (src, dst) = (raw("src.u8"), raw("dst.u8"));
    {
        let a = app.as_ref().expect("the app's krig run");
        let mut c = Cmp::default();
        c.walk("the model's raw files", &json!([ser.f32s(&a.log), ser.f32s(&a.surf), ser.u8s(&a.mask)]),
               &json!([ser.f32s(&lg), ser.f32s(&sf), ser.u8s(&mk)]));
        // the host-side masks the Rust tests build for themselves
        let (s2, d2) = seep_masks(a);
        c.walk("dry / source / sink masks", &json!([ser.u8s(&dry_mask(a)), ser.u8s(&s2), ser.u8s(&d2)]),
               &json!([ser.u8s(&dry), ser.u8s(&src), ser.u8s(&dst)]));
        let hs: Vec<Value> = holes_near(a).iter().map(|h| json!({ "id": h.id, "x": f(h.x), "y": f(h.y), "d": f(h.d) })).collect();
        c.walk("holesNear", &Value::Array(hs), &refv["holes"]);
        c.report("the downstream kernels' inputs");
        total.add(c);
    }
    let s = soundings();
    let base = TemModel { nx, ny, dx: gh["dx"].as_f64().unwrap(), x0: gh["x0"].as_f64().unwrap(), y0: gh["y0"].as_f64().unwrap(),
                          nl: gh["nl"].as_u64().unwrap() as usize, mask: &mk, log: &lg, surf: Some(&sf),
                          top_ft: &s.top_ft, bot_ft: &s.bot_ft };

    println!("temmap");
    for e in refv["temmap"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let (x, y): (&[f64], &[f64]) = if e["soundings"].as_bool().unwrap() { (&s.x, &s.y) } else { (&[], &[]) };
        let j = map_job(base, &e["job"], x, y);
        let t0 = std::time::Instant::now();
        let r = temmap(&j).expect("temmap");
        times.push(format!("temmap {name}: native {:.1} ms, JavaScript {:.0} ms", t0.elapsed().as_secs_f64() * 1e3, e["ms"].as_f64().unwrap()));
        let mut c = Cmp::default();
        c.walk(name, &ser.map(&r), &e["result"]);
        c.report(&format!("temmap {name}"));
        total.add(c);
    }
    for e in refv["synthMap"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let si = SynthIn::of(&e["job"]);
        let r = temmap(&map_job(si.model(), &e["job"], &si.x, &si.y)).expect("temmap");
        let mut c = Cmp::default();
        c.walk(name, &ser.map(&r), &e["result"]);
        c.report(&format!("temmap {name}"));
        total.add(c);
    }

    println!("temwaste");
    let dry_model = TemModel { mask: &dry, ..base };
    for e in refv["temwaste"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let j = waste_job(dry_model, &e["job"]);
        let t0 = std::time::Instant::now();
        let r = temwaste(&j).expect("temwaste");
        times.push(format!("temwaste {name}: native {:.1} ms, JavaScript {:.0} ms", t0.elapsed().as_secs_f64() * 1e3, e["ms"].as_f64().unwrap()));
        let mut c = Cmp::default();
        c.walk(name, &ser.waste(&r), &e["result"]);
        c.report(&format!("temwaste {name}"));
        total.add(c);
    }
    for e in refv["synthW"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let si = SynthIn::of(&e["job"]);
        let r = temwaste(&waste_job(si.model(), &e["job"])).expect("temwaste");
        let mut c = Cmp::default();
        c.walk(name, &ser.waste(&r), &e["result"]);
        c.report(&format!("temwaste {name}"));
        total.add(c);
    }

    println!("temseep");
    for e in refv["temseep"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let masks = e["masks"].as_bool().unwrap();
        let j = seep_job(base, &e["job"], masks.then_some(&src[..]), masks.then_some(&dst[..]));
        let t0 = std::time::Instant::now();
        let r = temseep(&j).expect("temseep");
        times.push(format!("temseep {name}: native {:.1} ms, JavaScript {:.0} ms", t0.elapsed().as_secs_f64() * 1e3, e["ms"].as_f64().unwrap()));
        let mut c = Cmp::default();
        c.walk(name, &ser.seep(&r), &e["result"]);
        c.report(&format!("temseep {name}"));
        total.add(c);
    }
    for e in refv["synthS"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let si = SynthIn::of(&e["job"]);
        let r = temseep(&seep_job(si.model(), &e["job"], si.src.as_deref(), si.dst.as_deref())).expect("temseep");
        let mut c = Cmp::default();
        c.walk(name, &ser.seep(&r), &e["result"]);
        c.report(&format!("temseep {name}"));
        total.add(c);
    }

    for t in &times { println!("  {t}"); }
    total.report("ALL");
    assert_eq!(total.diff, 0, "values that are not bit-identical");
}
