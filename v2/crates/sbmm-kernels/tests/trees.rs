//! `treeDetect` (`runJob` kind `"trees"`) against the current app's harness
//! section `secTrees` in `test/kernels.mjs` (call site `js/trees.js`
//! `detect` / `fromKernel`, and `tools/trees_detect.mjs`), with the same
//! numbers and the same tolerances.
//!
//! And (ignored unless `SBMM_JS_REF_TREES` names a file) the JavaScript
//! reference identity: every case `tests/support/trees_ref.mjs` ran, compared
//! value by value, every number to the bit.
//!
//! node v2/crates/sbmm-kernels/tests/support/trees_ref.mjs /tmp/trees_ref.json
//! SBMM_JS_REF_TREES=/tmp/trees_ref.json cargo test -p sbmm-kernels --release --test trees -- --ignored --nocapture

mod support;
#[path = "support/named.rs"]
mod named;

use named::{grid_of, raster_named};
use sbmm_kernels::job::grid_spec;
use sbmm_kernels::{tree_detect, TreeJob, TreeResult};
use serde_json::Value;
use support::check;

fn pct(name: &str, got: f64, reference: f64, p: f64) { check(name, got, reference, reference.abs() * p / 100.0); }

/// `+v.toFixed(1)`, as the harness rounds a height before comparing it.
fn fixed1(v: f64) -> f64 { sbmm_kernels::js_to_fixed(v, 1) }

#[test]
fn sec_trees_recorded() {
    // test/kernels.mjs secTrees: the e2e's 800 x 800 ft CHM window, pad 2
    let chm = raster_named("chm");
    let g = grid_spec(chm, Some([6371000.0, 2128900.0, 6371800.0, 2129700.0]), 2).expect("window");
    println!("trees — the e2e's 800x800 ft CHM window ({}x{} cells @ {} ft)", g.sw, g.sh, g.cell);
    let r = tree_detect(&g, &TreeJob { min_h: 6.0, min_crown: Some(4.0), cut_frac: None }).expect("trees");
    let mut hs: Vec<f64> = r.h.iter().map(|&v| v as f64).collect();
    hs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pct("trees detected", r.n as f64, 548.0, 2.0);
    check("median height", fixed1(hs[hs.len() / 2]), 27.9, 0.2);
    check("tallest", fixed1(hs[hs.len() - 1]), 72.3, 0.1);
    assert!(hs[0] >= 6.0, "nothing below the 6-ft minimum: {}", hs[0]);
    assert_eq!(hs.iter().filter(|&&v| v > 150.0).count(), 0, "nothing implausibly tall");
    let (x0, y0) = g.origin();
    let outside = (0..r.n).filter(|&i| r.x[i] < x0 || r.x[i] > x0 + (g.sw as f64 - 1.0) * g.cell
                                      || r.y[i] < y0 || r.y[i] > y0 + (g.sh as f64 - 1.0) * g.cell).count();
    assert_eq!(outside, 0, "all inside the window");
    let mut areas = r.area.clone();
    areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("  {} local maxima, {} dropped below the minimum crown, median crown {:.0} ft2",
             r.maxima, r.dropped, areas[r.n / 2]);
    // the inventory's own identities
    assert_eq!(r.maxima - r.dropped, r.n);
    for k in 0..r.n {
        assert!(r.area[k] as f64 >= 4.0);
        assert_eq!(r.radius[k], ((r.area[k] as f64 / std::f64::consts::PI).sqrt()) as f32);
    }
}

#[test]
fn no_maxima_is_the_javascripts_error() {
    let chm = raster_named("chm");
    let g = grid_spec(chm, Some([6371000.0, 2128900.0, 6371800.0, 2129700.0]), 2).unwrap();
    let e = tree_detect(&g, &TreeJob { min_h: 200.0, min_crown: Some(4.0), cut_frac: None }).unwrap_err();
    assert_eq!(e.0, "no canopy maxima at or above 200 ft in this window");
}

// ---------------------------------------------------------------- identity ---

struct Cmp { n: usize, bad: Vec<String> }
impl Cmp {
    fn num(&mut self, path: &str, rust: f64, js: &Value) {
        self.n += 1;
        // JSON carries no -0 and no NaN (null): a zero matches a zero, null matches NaN
        let ok = match js.as_f64() { Some(j) => j.to_bits() == rust.to_bits() || (j == 0.0 && rust == 0.0), None => rust.is_nan() };
        if !ok { self.bad.push(format!("{path}: rust {rust:?} js {js}")); }
    }
    fn arr(&mut self, path: &str, rust: &[f64], js: &Value) {
        let a = js.as_array().unwrap_or_else(|| panic!("{path}: not an array"));
        if a.len() != rust.len() { self.bad.push(format!("{path}: length rust {} js {}", rust.len(), a.len())); return; }
        for (i, (r, j)) in rust.iter().zip(a).enumerate() { self.num(&format!("{path}[{i}]"), *r, j); }
    }
}

fn job_of(v: &Value) -> TreeJob {
    TreeJob { min_h: v["minH"].as_f64().unwrap_or(f64::NAN), min_crown: v["minCrown"].as_f64(), cut_frac: v["cutFrac"].as_f64() }
}

fn compare(r: &TreeResult, js: &Value, c: &mut Cmp) {
    let f = |v: &[f32]| v.iter().map(|&x| x as f64).collect::<Vec<_>>();
    c.arr("x", &r.x, &js["x"]);
    c.arr("y", &r.y, &js["y"]);
    c.arr("h", &f(&r.h), &js["h"]);
    c.arr("area", &f(&r.area), &js["area"]);
    c.arr("radius", &f(&r.radius), &js["radius"]);
    c.num("n", r.n as f64, &js["n"]);
    c.num("maxima", r.maxima as f64, &js["maxima"]);
    c.num("dropped", r.dropped as f64, &js["dropped"]);
    c.num("minH", r.min_h, &js["minH"]);
}

#[test]
#[ignore = "needs SBMM_JS_REF_TREES: the output of tests/support/trees_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_TREES").expect("set SBMM_JS_REF_TREES");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("reference file")).expect("json");
    let cases = doc["trees"].as_array().expect("trees");
    let (mut total, mut failed) = (0usize, 0usize);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let g = grid_of(&case["grid"]);
        let got = tree_detect(&g, &job_of(&case["job"]));
        let mut c = Cmp { n: 0, bad: Vec::new() };
        match (&got, case.get("error")) {
            (Err(e), Some(js)) => { c.n += 1; if e.0 != js.as_str().unwrap() { c.bad.push(format!("error: rust {:?} js {js}", e.0)); } }
            (Ok(r), None) => compare(r, &case["result"], &mut c),
            (Ok(_), Some(js)) => c.bad.push(format!("rust succeeded, js threw {js}")),
            (Err(e), None) => c.bad.push(format!("rust threw {:?}, js succeeded", e.0)),
        }
        total += c.n;
        println!("  {}  {:<44} {:>7} values{}", if c.bad.is_empty() { "SAME" } else { "DIFF" }, name, c.n,
                 match &got { Ok(r) => format!(", {} trees", r.n), Err(_) => ", error".into() });
        for b in c.bad.iter().take(20) { println!("      {b}"); }
        if !c.bad.is_empty() { failed += 1; }
    }
    println!("trees identity: {} cases, {} values, {} cases differ", cases.len(), total, failed);
    assert_eq!(failed, 0);
}
