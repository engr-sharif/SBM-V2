//! `catchment` — the harness's `water` section (test/kernels.mjs §9.1, the
//! catchment check after the raindrop; app call site js/water.js, the
//! raindrop's "catchment" action), and (ignored unless `SBMM_JS_REF_WATER`
//! names a file) the JavaScript identity:
//!
//! node v2/crates/sbmm-kernels/tests/support/water_ref.mjs /tmp/water_ref.json
//! SBMM_JS_REF_WATER=/tmp/water_ref.json cargo test -p sbmm-kernels --release --test catchment -- --ignored --nocapture

mod support;

use sbmm_kernels::job::grid_spec;
use sbmm_kernels::{catchment, CatchmentError, CatchmentJob, CatchmentResult, Grid};
use serde_json::{json, Value};
use support::{check, dem, read_json};

fn swale() -> (Grid, f64, f64, Value) {
    let dref = read_json("test/fixtures/drop_ref.json")["swale"].clone();
    let d = [dref["drop"][0].as_f64().unwrap(), dref["drop"][1].as_f64().unwrap()];
    let g = grid_spec(dem("dem_abp"), Some([d[0] - 700.0, d[1] - 700.0, d[0] + 700.0, d[1] + 700.0]), 0)
        .expect("the swale window");
    let sc = g.cell;
    (g, d[0] - sc / 2.0, d[1] - sc / 2.0, dref)
}

// ===================== §9.1 the swale catchment ==========================

#[test]
fn the_swale_catchment() {
    println!("§9.1  catchment — the swale window, the reference's drop");
    let (g, x, y, dref) = swale();
    // the window asserts its own shape first, as the harness does
    assert_eq!([g.i0, g.j0, g.sw, g.sh], [431, 736, 1402, 1402], "swale window shape (i0/j0/sw/sh)");
    let t0 = std::time::Instant::now();
    let r = catchment(&CatchmentJob { grid: &g, x, y }).expect("a catchment");
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let want = dref["catchment"]["cells"].as_f64().unwrap();
    // pct("catchment cells", ca.cells, dref.catchment.cells, 3)
    check("catchment cells", r.cells as f64, want, want * 0.03);
    // recorded from this commit (the JavaScript gives the same): exact
    assert_eq!(r.cells, 3046, "catchment cells (recorded)");
    assert_eq!(r.area_ft2, 3046.0, "1-ft cells: the area is the count");
    assert_eq!(r.touches_edge, dref["catchment"]["touchesEdge"].as_bool().unwrap(), "touchesEdge");
    assert_eq!(r.rings.len(), 3, "rings (recorded)");
    assert_eq!(r.mask.iter().filter(|&&m| m != 0).count() as u32, r.cells, "the mask is the cells");
    println!("  area {} ft2, touchesEdge {}, rings {}, {:.0} ms", r.area_ft2, r.touches_edge, r.rings.len(), ms);

    // the windowed spec and the same ground as a standalone grid agree exactly
    let s = catchment(&CatchmentJob { grid: &g.standalone(), x, y }).expect("a catchment");
    assert_eq!(s, r, "the window and the standalone grid give the same catchment");
}

#[test]
fn refusals_carry_the_javascripts_words() {
    let z: Vec<f32> = (0..100).map(|k| if k == 44 { f32::NAN } else { (k % 10 + k / 10) as f32 }).collect();
    let g = Grid::whole(0.0, 0.0, 1.0, 10, 10, z);
    let e = |x: f64, y: f64| catchment(&CatchmentJob { grid: &g, x, y }).unwrap_err();
    assert_eq!(e(-0.6, 3.0), CatchmentError::Outside);
    assert_eq!(e(3.0, 9.5), CatchmentError::Outside);
    assert_eq!(e(4.2, 3.9), CatchmentError::NoTerrain);
    assert_eq!(e(f64::NAN, 3.0), CatchmentError::NoTerrain);
    assert_eq!(CatchmentError::Outside.to_string(), "the point is outside the terrain window");
    assert_eq!(CatchmentError::NoTerrain.to_string(), "no surveyed terrain under that point");
}

// ===================== the identity with the JavaScript ===================

#[derive(Default)]
struct Cmp { max: f64, diff: usize, n: usize, first: Vec<String> }

impl Cmp {
    fn num(&mut self, path: &str, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        self.max = if d.is_nan() { f64::INFINITY } else { self.max.max(d) };
        if self.first.len() < 12 { self.first.push(format!("{path}: rust {a:?} js {b:?}")); }
    }
    fn bad(&mut self, path: &str, what: String) {
        self.n += 1;
        self.diff += 1;
        self.max = f64::INFINITY;
        if self.first.len() < 12 { self.first.push(format!("{path}: {what}")); }
    }
    fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        if let (Some(x), Some(y)) = (special(a), special(b)) { return self.num(path, x, y); }
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort();
                keys.dedup();
                for k in keys {
                    self.walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() { return self.bad(path, format!("length {} vs {}", x.len(), y.len())); }
                for (i, (p, q)) in x.iter().zip(y).enumerate() { self.walk(&format!("{path}[{i}]"), p, q); }
            }
            _ => { self.n += 1; if a != b { self.bad(path, format!("rust {a} js {b}")); } }
        }
    }
    fn report(&self, what: &str) {
        println!("  {:<36} {:>8} values, {:>3} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

/// A number as the reference writes it ("nan", "inf", "-inf", "-0" for the
/// ones JSON cannot carry); none for anything that is not a number.
fn special(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => match s.as_str() {
            "nan" => Some(f64::NAN), "inf" => Some(f64::INFINITY), "-inf" => Some(f64::NEG_INFINITY),
            "-0" => Some(-0.0), _ => None,
        },
        _ => None,
    }
}
fn sp(v: f64) -> Value {
    if v.is_nan() { json!("nan") } else if v == f64::INFINITY { json!("inf") }
    else if v == f64::NEG_INFINITY { json!("-inf") } else if v == 0.0 && v.is_sign_negative() { json!("-0") }
    else { json!(v) }
}

fn ser(r: &CatchmentResult) -> Value {
    json!({
        "area_ft2": sp(r.area_ft2), "cells": r.cells, "touchesEdge": r.touches_edge, "cell": sp(r.cell),
        "rings": r.rings.iter().map(|ring| ring.iter().map(|p| json!([sp(p[0]), sp(p[1])])).collect::<Vec<_>>())
                  .collect::<Vec<_>>(),
    })
}

fn grid_of(v: &Value) -> Grid {
    let u = |k: &str| v[k].as_u64().unwrap() as usize;
    let f = |k: &str| v[k].as_f64().unwrap();
    let z: Vec<f32> = v["z"].as_array().unwrap().iter().map(|x| special(x).unwrap() as f32).collect();
    Grid { x0: f("x0"), y0: f("y0"), cell: f("cell"), w: u("w"), h: u("h"), i0: u("i0"), j0: u("j0"),
           sw: u("sw"), sh: u("sh"), z }
}

#[test]
#[ignore = "needs SBMM_JS_REF_WATER: the output of tests/support/water_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_WATER").expect("set SBMM_JS_REF_WATER");
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let (mut total, mut diffs) = (0usize, 0usize);
    for e in refv["catchment"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let g = if let Some(rl) = e.get("real") {
            let b: Vec<f64> = rl["bbox"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let g = grid_spec(dem(rl["dem"].as_str().unwrap()), Some([b[0], b[1], b[2], b[3]]),
                              rl["pad"].as_i64().unwrap()).expect("a window");
            if rl.get("standalone").and_then(|v| v.as_bool()) == Some(true) { g.standalone() } else { g }
        } else {
            grid_of(&e["grid"])
        };
        let (x, y) = (special(&e["x"]).unwrap(), special(&e["y"]).unwrap());
        let mut c = Cmp::default();
        match catchment(&CatchmentJob { grid: &g, x, y }) {
            Ok(r) => {
                if e["result"].is_null() { c.bad(name, format!("rust answered, js refused: {}", e["error"])); }
                else { c.walk(name, &ser(&r), &e["result"]); }
            }
            Err(err) => {
                c.n += 1;
                if e["error"].as_str() != Some(err.message()) {
                    c.bad(name, format!("rust refused \"{}\", js {}", err.message(), e["error"]));
                }
            }
        }
        c.report(name);
        total += c.n;
        diffs += c.diff;
    }
    println!("catchment identity: {total} values, {diffs} not bit-identical");
    assert_eq!(diffs, 0, "the native catchment differs from the JavaScript");
}
