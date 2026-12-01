//! The smart boundaries against `test/kernels.mjs`'s `smart` section
//! (`secSmart`), each job built the way that section builds it — which
//! mirrors `js/smartbound.js` `windowSpec()` / `runWand()` / `runCbound()` /
//! `runToe()` / `runStands()` with that file's own DEF parameters — and held
//! to the section's own numbers and tolerances. And (ignored unless
//! `SBMM_JS_REF_SMART` names a file) the JavaScript itself, value by value:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/smart_ref.mjs /tmp/smart_ref.json
//! SBMM_JS_REF_SMART=/tmp/smart_ref.json cargo test -p sbmm-kernels --release --test smart -- --ignored --nocapture
//! ```
//!
//! Run with `-- --nocapture` to see the numbers.

mod support;

use sbmm_kernels::job::{dem_for_box, grid_spec};
use sbmm_kernels::{canopy_stands, contour_boundary, pile_wand, pile_wand_preview, point_in_poly, toe_crest,
                   CboundJob, CboundResult, Grid, StandsJob, StandsResult, ToeCrestJob, ToeCrestResult, WandJob,
                   WandPreview, WandResult};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use support::{check, dem, hypot, read_json, repo, stack};

const AC: f64 = 43560.0;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<44} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
fn pct(name: &str, got: f64, reference: f64, p: f64) { check(name, got, reference, reference.abs() * p / 100.0); }
fn at_most(name: &str, got: f64, limit: f64) {
    println!("  {}  {:<44} {:.4}  <= {}", if got <= limit { "PASS" } else { "FAIL" }, name, got, limit);
    assert!(got <= limit, "{name}: {got} > {limit}");
}

/// The canopy height model, decoded the way `test/lib/terrain.mjs`
/// `loadDem("chm")` decodes it: terrain-RGB, `z = zmin + (v-1)*step` in f64
/// stored as f32, `v == 0` NoData, PNG row 0 north, the grid south-up.
fn chm() -> &'static Grid {
    static G: OnceLock<Grid> = OnceLock::new();
    G.get_or_init(|| {
        let meta = read_json("data/chm.json");
        let f = |k: &str| meta[k].as_f64().unwrap_or_else(|| panic!("chm.json: {k}"));
        let (w, h) = (f("w") as usize, f("h") as usize);
        let (zmin, step) = (f("zmin"), f("step"));
        let bytes = std::fs::read(repo().join("data/chm.png")).expect("chm.png");
        let mut dec = png::Decoder::new(&bytes[..]);
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut rd = dec.read_info().expect("png header");
        let mut buf = vec![0u8; rd.output_buffer_size()];
        let info = rd.next_frame(&mut buf).expect("png frame");
        let ch = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            c => panic!("chm.png: expected RGB/RGBA, got {c:?}"),
        };
        assert_eq!((info.width as usize, info.height as usize), (w, h), "chm: png vs json size");
        let mut z = vec![0f32; w * h];
        for r in 0..h {
            let line = &buf[r * info.line_size..];
            let dst = (h - 1 - r) * w;
            for cx in 0..w {
                let v = line[cx * ch] as u32 * 256 + line[cx * ch + 1] as u32;
                z[dst + cx] = if v == 0 { f32::NAN } else { (zmin + (v as f64 - 1.0) * step) as f32 };
            }
        }
        Grid::whole(f("x0"), f("y0"), f("cell"), w, h, z)
    })
}

/// The harness's `windowSpec(cx, cy, halfFt)`: the finest DEM holding the
/// whole box (else the site grid), the box padded 4 cells.
fn window_spec(cx: f64, cy: f64, half: f64) -> Grid {
    let bbox = [cx - half, cy - half, cx + half, cy + half];
    let d = dem_for_box(stack(), bbox).unwrap_or_else(|| dem("dem_site"));
    grid_spec(d, Some(bbox), 4).expect("that point is outside the surveyed terrain")
}

/// The harness's `ptsFrom(coords, n, keepClosed)`.
fn pts_from(coords: &[f64], n: usize, keep_closed: bool) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = (0..n).map(|i| [coords[i * 2], coords[i * 2 + 1]]).collect();
    if out.len() > 3 && !keep_closed {
        let (a, b) = (out[0], out[out.len() - 1]);
        if (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6 { out.pop(); }
    }
    out
}
fn poly_area(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); s += a[0] * b[1] - b[0] * a[1]; }
    s.abs() / 2.0
}
fn ring_dist(x: f64, y: f64, p: &[[f64; 2]]) -> f64 {
    let mut best = f64::INFINITY;
    let mut j = p.len() - 1;
    for i in 0..p.len() {
        let (a, b) = (p[j], p[i]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { ((x - a[0]) * dx + (y - a[1]) * dy) / l2 } else { 0.0 };
        let t = t.clamp(0.0, 1.0);
        best = best.min(hypot(x - (a[0] + t * dx), y - (a[1] + t * dy)));
        j = i;
    }
    best
}
fn fixed(v: f64, d: usize) -> f64 { sbmm_kernels::js_to_fixed(v, d) }

const PILE3: (f64, f64) = (6371744.0, 2128677.0);

// ===================== the wand on Pile 3 part 1 ==========================

/// `secSmart`'s wand, the e2e's own case (DEF.wand: r 35, thresh 0.75,
/// smooth 18, slopeCut 0.30, a 420-ft window; tol 1.0).
#[test]
fn wand_on_pile_3_part_1() {
    let (px, py) = PILE3;
    let g = window_spec(px, py, 420.0);
    println!("wand — {}x{} cells of the {}-ft grid", g.sw, g.sh, g.cell);
    let mut job = WandJob::new(&g, 35.0, 0.75, px, py);
    job.smooth = Some(18.0);
    job.slope_cut = Some(0.30);
    job.tol = Some(1.0);
    let w = pile_wand(&job).expect("a mound");
    let pts = pts_from(&w.coords, w.n_pts, false);
    pct("traced area (ac)", poly_area(&pts) / AC, 0.2248, 2.0);
    check("vertices", pts.len() as f64, 51.0, 5.0);
    let d = hypot(pts[0][0] - pts[pts.len() - 1][0], pts[0][1] - pts[pts.len() - 1][1]);
    exact("closed ring, distinct ends", d > 0.01 && pts.len() > 8, true);
    exact("residual rings in the window", w.rings, 1);
    at_most("click to the traced ring (ft)", fixed(ring_dist(px, py, &pts), 2), 5.0);
    exact("click inside the ring (recorded: it is not)", point_in_poly(px, py, &pts), false);
    pct("vs the memo's part area (ac)", poly_area(&pts) / AC, 0.184, 40.0);
    println!("        peak {:.2} ft, steep {:.0} %, touched edge {}", w.peak, w.steep_pct, w.touched_edge);
}

// ===================== the contour snap on the Herman impoundment =========

/// `secSmart`'s cbound (DEF.cbound: level null, smooth 3, a 1300-ft window,
/// which falls back to the 2-ft site grid).
#[test]
fn cbound_on_the_herman_impoundment() {
    let (hx, hy) = (6372743.0, 2127834.0);
    let g = window_spec(hx, hy, 1300.0);
    println!("cbound — {}x{} cells of the {}-ft grid", g.sw, g.sh, g.cell);
    let mut job = CboundJob::new(&g, hx, hy);
    job.smooth = Some(3.0);
    let r = contour_boundary(&job).expect("a contour");
    let pts = pts_from(&r.coords, r.n_pts, false);
    exact("fell back to the 2-ft grid", g.cell, 2.0);
    let a = poly_area(&pts) / AC;
    exact("area is the impoundment (15 to 26 ac)", a > 15.0 && a < 26.0, true);
    check("traced area (ac)", a, 20.363, 0.4);
    check("contour level (ft)", r.level, 1336.83, 0.05);
    exact("encloses the click", point_in_poly(hx, hy, &pts), true);
    exact("a closed ring encloses it", r.enclosing, true);
    println!("        clicked {:.2} -> {:.2} ft, {} vertices, {} rings, {} open", r.sampled, r.level, r.n_pts, r.rings, r.open_lines);
}

// ===================== toe / crest at the same pile =======================

/// `secSmart`'s toecrest (DEF.toe: thresh 0.15, smooth 12, a 320-ft window).
#[test]
fn toecrest_at_pile_3() {
    let (px, py) = PILE3;
    let g = window_spec(px, py, 320.0);
    let r = toe_crest(&ToeCrestJob { grid: &g, cx: px, cy: py, thresh: 0.15, smooth: Some(12.0), lag: None, tol: None })
        .expect("a line");
    let pts = pts_from(&r.coords, r.n_pts, true);
    exact("a usable line", r.n_pts >= 3, true);
    pct("line length (ft)", r.length, 154.1, 3.0);
    at_most("distance from the click (ft)", fixed(r.dist_ft, 1), 60.0);
    let mut raw = 0.0;
    for i in 1..r.n_pts {
        raw += hypot(r.coords[i * 2] - r.coords[(i - 1) * 2], r.coords[i * 2 + 1] - r.coords[(i - 1) * 2 + 1]);
    }
    check("length over the raw coords", raw, r.length, 0.01);
    let mut app = 0.0;
    for i in 1..pts.len() { app += hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]); }
    check("the app's line = the kernel's length", app, r.length, 1e-6);
    println!("        {} chains crossed the threshold", r.chains);
}

// ===================== stands over the e2e's polygon ======================

/// `secSmart`'s stands (DEF.stands: thresh 6, minArea 500, closeR 1) over
/// the CHM window of a 500 x 450 ft polygon, padded 3 cells.
#[test]
fn stands_over_the_e2e_polygon() {
    let c = chm();
    let poly = [[6371200.0, 2129000.0], [6371700.0, 2129000.0], [6371700.0, 2129450.0], [6371200.0, 2129450.0]];
    let bb: [f64; 4] = [6371200.0, 2129000.0, 6371700.0, 2129450.0];
    let cx0 = bb[0].max(c.x0);
    let cy0 = bb[1].max(c.y0);
    let cx1 = bb[2].min(c.x0 + (c.w as f64 - 1.0) * c.cell);
    let cy1 = bb[3].min(c.y0 + (c.h as f64 - 1.0) * c.cell);
    let g = grid_spec(c, Some([cx0, cy0, cx1, cy1]), 3).expect("inside the CHM");
    let flat: Vec<f64> = poly.iter().flat_map(|p| [p[0], p[1]]).collect();
    println!("stands — {}x{} cells of the CHM", g.sw, g.sh);
    let s = canopy_stands(&StandsJob { grid: &g, poly: Some(&flat), thresh: 6.0, min_area: 500.0, close_r: Some(1.0), tol: None });
    check("stands", s.stands.len() as f64, 7.0, 1.0);
    pct("total canopy area (ac)", s.total_area / AC, 3.81, 2.0);
    pct("tallest in the largest stand (ft)", s.stands[0].max_h, 72.3, 2.0);
    exact("none under the minimum area", s.stands.iter().all(|t| t.cell_area >= 500.0), true);
    exact("every stand traced a ring", s.stands.iter().all(|t| t.n_pts >= 4), true);
    for t in s.stands.iter().take(7) {
        println!("        stand {:.0} ft2 (ring {:.0}), mean {:.1}, max {:.1}, {} vertices", t.cell_area, t.ring_area, t.mean_h, t.max_h, t.n_pts);
    }
}

// ===================== the JavaScript, value by value =====================

fn hashes(bytes: &[u8]) -> [u32; 2] {
    let (mut h1, mut h2) = (0x811c9dc5u32, 0x01000193u32 ^ 0x5bd1e995u32);
    for &b in bytes {
        h1 = (h1 ^ b as u32).wrapping_mul(0x01000193);
        h2 = (h2 ^ b as u32).wrapping_mul(0x5bd1e995);
        h2 ^= h2 >> 15;
    }
    [h1, h2]
}
fn f(v: f64) -> Value {
    if v.is_nan() { Value::Null } else if v.is_infinite() { json!(if v > 0.0 { "inf" } else { "-inf" }) } else { json!(v) }
}
fn arr(v: &[f64]) -> Value { Value::Array(v.iter().map(|&x| f(x)).collect()) }

fn wand_v(r: &WandResult) -> Value {
    json!({ "coords": arr(&r.coords), "nPts": r.n_pts, "area": f(r.area), "cells": r.cells, "cellArea": f(r.cell_area),
            "peak": f(r.peak), "rings": r.rings, "steepPct": f(r.steep_pct), "touchedEdge": r.touched_edge, "closed": r.closed })
}
fn preview_v(r: &WandPreview, limit: usize, step: usize) -> Value {
    let rgba = if r.rgba.len() <= limit { json!(r.rgba) } else {
        let sample: Vec<u8> = r.rgba.iter().step_by(step).copied().collect();
        json!({ "n": r.rgba.len(), "hash": hashes(&r.rgba), "sample": sample })
    };
    json!({ "rgba": rgba, "W": r.w, "H": r.h, "bx0": f(r.bx0), "by0": f(r.by0), "bx1": f(r.bx1), "by1": f(r.by1) })
}
fn cbound_v(r: &CboundResult) -> Value {
    json!({ "coords": arr(&r.coords), "nPts": r.n_pts, "area": f(r.area), "level": f(r.level), "sampled": f(r.sampled),
            "autoLevel": r.auto_level, "rings": r.rings, "openLines": r.open_lines, "enclosing": r.enclosing })
}
fn toe_v(r: &ToeCrestResult) -> Value {
    json!({ "coords": arr(&r.coords), "nPts": r.n_pts, "length": f(r.length), "chains": r.chains, "distFt": f(r.dist_ft) })
}
fn stands_v(r: &StandsResult) -> Value {
    json!({ "stands": r.stands.iter().map(|s| json!({ "coords": arr(&s.coords), "nPts": s.n_pts, "ringArea": f(s.ring_area),
                "cellArea": f(s.cell_area), "meanH": f(s.mean_h), "maxH": f(s.max_h) })).collect::<Vec<_>>(),
            "dropped": r.dropped, "components": r.components, "totalArea": f(r.total_area), "thresh": f(r.thresh) })
}

/// The grid a case ran on: written out, or rebuilt from the same PNG and
/// checked against the JavaScript's hash of the window's bytes.
fn grid_of(d: &Value) -> Grid {
    let u = |k: &str| d[k].as_u64().unwrap_or_else(|| panic!("grid.{k}")) as usize;
    if let Some(name) = d["dem"].as_str() {
        let full: &Grid = if name == "chm" { chm() } else { dem(name) };
        let (i0, j0, sw, sh) = (u("i0"), u("j0"), u("sw"), u("sh"));
        let mut z = Vec::with_capacity(sw * sh);
        for j in 0..sh { let s = (j0 + j) * full.w + i0; z.extend_from_slice(&full.z[s..s + sw]); }
        let bytes: Vec<u8> = z.iter().flat_map(|v| v.to_le_bytes()).collect();
        let want = [d["hash"][0].as_u64().unwrap() as u32, d["hash"][1].as_u64().unwrap() as u32];
        assert_eq!(hashes(&bytes), want, "{name}: the window's bytes differ from the JavaScript's");
        return Grid { x0: full.x0, y0: full.y0, cell: full.cell, w: full.w, h: full.h, i0, j0, sw, sh, z };
    }
    let z: Vec<f32> = d["z"].as_array().unwrap().iter().map(|v| v.as_f64().map_or(f32::NAN, |x| x as f32)).collect();
    Grid { x0: d["x0"].as_f64().unwrap(), y0: d["y0"].as_f64().unwrap(), cell: d["cell"].as_f64().unwrap(),
           w: u("w"), h: u("h"), i0: u("i0"), j0: u("j0"), sw: u("sw"), sh: u("sh"), z }
}

/// Run one case the native way; `Ok(value)` in the shape the reference writes, or the error's words.
fn run_case(c: &Value, limit: usize, step: usize) -> Result<Value, String> {
    let kind = c["kind"].as_str().unwrap();
    let j = &c["job"];
    let g = grid_of(&j["grid"]);
    let opt = |k: &str| j[k].as_f64();
    let req = |k: &str| j[k].as_f64().unwrap_or(f64::NAN);            // undefined compares as NaN does
    match kind {
        "wand" => {
            let ramp: Vec<[f64; 3]> = j["ramp"].as_array().map_or(Vec::new(), |a| a.iter()
                .map(|s| [s[0].as_f64().unwrap(), s[1].as_f64().unwrap(), s[2].as_f64().unwrap()]).collect());
            let job = WandJob { grid: &g, r: req("r"), thresh: req("thresh"), cx: req("cx"), cy: req("cy"),
                                smooth: opt("smooth"), slope_cut: opt("slopeCut"), slope_lag: opt("slopeLag"),
                                tol: opt("tol"), alpha: opt("alpha"), ramp: &ramp };
            if j["mode"] == "preview" { Ok(preview_v(&pile_wand_preview(&job), limit, step)) }
            else { pile_wand(&job).map(|r| wand_v(&r)) }
        }
        "cbound" => contour_boundary(&CboundJob { grid: &g, cx: req("cx"), cy: req("cy"), level: opt("level"),
                                                   level_eps: opt("levelEps"), smooth: opt("smooth"), tol: opt("tol") })
            .map(|r| cbound_v(&r)),
        "toecrest" => toe_crest(&ToeCrestJob { grid: &g, cx: req("cx"), cy: req("cy"), thresh: req("thresh"),
                                               smooth: opt("smooth"), lag: opt("lag"), tol: opt("tol") })
            .map(|r| toe_v(&r)),
        "stands" => {
            let poly: Option<Vec<f64>> = j["poly"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect());
            Ok(stands_v(&canopy_stands(&StandsJob { grid: &g, poly: poly.as_deref(), thresh: req("thresh"),
                                                    min_area: req("minArea"), close_r: opt("closeR"), tol: opt("tol") })))
        }
        k => panic!("unknown kind {k}"),
    }
}

#[derive(Default)]
struct Cmp { n: usize, bad: Vec<String> }

/// Value by value: numbers by `==` on the f64 (bit-identical but for the
/// sign of zero, which JSON drops), a missing key the same as null.
fn cmp(path: &str, a: &Value, b: &Value, c: &mut Cmp) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort(); keys.dedup();
            for k in keys { cmp(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), c); }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() { c.bad.push(format!("{path}: length {} vs {}", x.len(), y.len())); return; }
            for (i, (p, q)) in x.iter().zip(y).enumerate() { cmp(&format!("{path}[{i}]"), p, q, c); }
        }
        (Value::Number(p), Value::Number(q)) => {
            c.n += 1;
            let (p, q) = (p.as_f64().unwrap(), q.as_f64().unwrap());
            if p != q { c.bad.push(format!("{path}: {p:?} vs {q:?} ({:e})", p - q)); }
        }
        _ => { c.n += 1; if a != b { c.bad.push(format!("{path}: {a} vs {b}")); } }
    }
}

#[test]
#[ignore = "needs SBMM_JS_REF_SMART: the output of tests/support/smart_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_SMART").expect("set SBMM_JS_REF_SMART");
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let limit = refv["limit"].as_u64().unwrap() as usize;
    let step = refv["step"].as_u64().unwrap() as usize;
    let (mut total, mut failed) = (0usize, 0usize);
    for c in refv["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let mut k = Cmp::default();
        let mine = run_case(c, limit, step);
        let mut theirs = Map::new();
        match (&mine, c.get("error")) {
            (Err(e), Some(Value::String(js))) => { k.n += 1; if e != js { k.bad.push(format!("error: {e:?} vs {js:?}")); } }
            (Err(e), _) => k.bad.push(format!("native error {e:?}, the JavaScript succeeded")),
            (Ok(_), Some(js)) => k.bad.push(format!("native succeeded, the JavaScript said {js}")),
            (Ok(v), None) => { theirs.insert("out".into(), c["out"].clone()); cmp("out", v, &c["out"], &mut k); }
        }
        total += k.n;
        if k.bad.is_empty() {
            println!("  PASS  {:<52} {:>6} values identical", name, k.n);
        } else {
            failed += 1;
            println!("  FAIL  {:<52} {} of {} differ", name, k.bad.len(), k.n);
            for b in k.bad.iter().take(8) { println!("          {b}"); }
        }
    }
    println!("{} cases, {} values compared, {} cases differ", refv["cases"].as_array().unwrap().len(), total, failed);
    assert_eq!(failed, 0, "cases differ from the JavaScript");
}
