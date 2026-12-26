//! Design surfaces and the balance against `test/kernels.mjs`'s `design`
//! section, with the job built the way that section builds it (which is
//! `js/design.js` `jobFor` and `balance`: the apron from the rim, the
//! 260,000-node budget, then the balance's own coarsening to 90,000 nodes and
//! its bracket from the rim), holding the same numbers to the same
//! tolerances. And (ignored unless `SBMM_JS_REF_DESIGN` names a file) the
//! JavaScript itself, value by value:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/design_ref.mjs /tmp/design_ref.json
//! SBMM_JS_REF_DESIGN=/tmp/design_ref.json cargo test -p sbmm-kernels --release --test design -- --ignored --nocapture
//! ```

mod support;
#[path = "support/design_cmp.rs"]
mod design_cmp;

use design_cmp::{f, grid_of, grid_ref, n, pairs, r32, r64, ru32, Cmp};
use sbmm_kernels::design::{js_cos, js_sin};
use sbmm_kernels::geom::hypot;
use sbmm_kernels::job::{dem_for_box, grids_for, sample_perimeter};
use sbmm_kernels::{balance, design, elev_of, js_to_fixed, BalanceJob, BalanceResult, DesignJob, DesignResult, Grid,
                   PadKind, PadSide};
use serde_json::{json, Value};
use support::{check, stack};

// ------------------------------------------- the harness's host side ------

/// `rimStats`: the ground every 4 ft round the footprint.
struct Rim { lo: f64, hi: f64, mean: f64 }
fn rim_stats(stack: &[Grid], pts: &[[f64; 2]]) -> Option<Rim> {
    let zs: Vec<f64> = sample_perimeter(pts, 4.0).iter().map(|p| elev_of(stack, p[0], p[1])).filter(|z| !z.is_nan()).collect();
    if zs.is_empty() { return None; }
    let (mut lo, mut hi, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0f64);
    for &z in &zs { lo = lo.min(z); hi = hi.max(z); sum += z; }
    Some(Rim { lo, hi, mean: sum / zs.len() as f64 })
}

fn poly_perimeter(p: &[[f64; 2]]) -> f64 {
    let mut s = 0f64;
    for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); s += hypot(a[0] - b[0], a[1] - b[1]); }
    s
}

/// `apronFor`.
fn apron_for(stack: &[Grid], pts: &[[f64; 2]], pad_z: f64, ratio: f64, kind: PadKind, grade_pct: f64) -> f64 {
    let Some(st) = rim_stats(stack, pts) else { return 200.0 };
    let spread = (st.hi - pad_z).abs().max((st.lo - pad_z).abs()).max(5.0);
    let tilt = if kind == PadKind::Plane { grade_pct.abs() / 100.0 * poly_perimeter(pts) / 4.0 } else { 0.0 };
    ((spread + tilt + 10.0) * ratio * 1.35).clamp(40.0, 2500.0)
}

/// The pad's parameters, as `designJobFor(pts, pr)` takes them.
#[derive(Clone, Copy)]
pub struct Pr { kind: PadKind, side: PadSide, pad_z: f64, ratio: f64, grade_pct: f64, grade_dir_deg: f64, contour_interval: f64 }

/// `designJobFor` (= `js/design.js` `jobFor`), and the bbox it asked `gridsFor` for.
fn design_job_for<'a>(stack: &[Grid], grids: &'a mut Vec<Grid>, pts: &[[f64; 2]], pr: Pr) -> (DesignJob<'a>, [f64; 4]) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts { x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]); }
    let dem = dem_for_box(stack, [x0, y0, x1, y1]).unwrap_or(&stack[stack.len() - 1]);
    let flat = pr.side == PadSide::In || pr.kind == PadKind::Existing;
    let ap = if flat { dem.cell * 2.0 } else { apron_for(stack, pts, pr.pad_z, pr.ratio, pr.kind, pr.grade_pct) };
    let (bx0, bx1, by0, by1) = (x0 - ap, x1 + ap, y0 - ap, y1 + ap);
    let mut cell = dem.cell;
    while ((bx1 - bx0) / cell + 1.0) * ((by1 - by0) / cell + 1.0) > 260000.0 { cell *= 2.0; }
    let nx = ((bx1 - bx0) / cell).floor() as usize + 1;
    let ny = ((by1 - by0) / cell).floor() as usize + 1;
    let (mut cx, mut cy) = (0f64, 0f64);
    for p in pts { cx += p[0]; cy += p[1]; }
    let bbox = [bx0, by0, bx1, by1];
    *grids = grids_for(stack, bbox);
    (DesignJob {
        poly: pts.to_vec(), kind: pr.kind, pad_z: pr.pad_z, ratio: pr.ratio, side: pr.side,
        grade_pct: pr.grade_pct, grade_dir_deg: pr.grade_dir_deg,
        anchor_x: cx / pts.len() as f64, anchor_y: cy / pts.len() as f64,
        x0: bx0, y0: by0, cell, nx, ny, grids, contour_interval: pr.contour_interval,
    }, bbox)
}

/// `PAD`: a 200-ft square on the bench north-west of the pit.
fn pad() -> Vec<[f64; 2]> {
    let (cx, cy, h) = (6371400.0, 2129100.0, 100.0);
    vec![[cx - h, cy - h], [cx + h, cy - h], [cx + h, cy + h], [cx - h, cy + h]]
}
fn pr_pad(pad_z: f64, ci: f64) -> Pr {
    Pr { kind: PadKind::Pad, side: PadSide::Out, pad_z, ratio: 3.0, grade_pct: 0.0, grade_dir_deg: 0.0, contour_interval: ci }
}

/// The balance job of `js/design.js` `balance()`: the design job, coarsened
/// to 90,000 nodes, target net 0, 40 iterations, bracketed from the rim.
fn coarsen_for_balance<'a>(mut j: DesignJob<'a>, st: &Rim) -> BalanceJob<'a> {
    let mut coarse = 1f64;
    while (j.nx as f64 / coarse) * (j.ny as f64 / coarse) > 90000.0 { coarse *= 2.0; }
    if coarse > 1.0 {
        j.cell *= coarse;
        j.nx = ((j.nx as f64 / coarse).floor() as usize).max(4);
        j.ny = ((j.ny as f64 / coarse).floor() as usize).max(4);
    }
    BalanceJob {
        design: j, target_net_ft3: 0.0,
        z_lo: st.lo - (st.hi - st.lo).abs() - 60.0,
        z_hi: st.hi + (st.hi - st.lo).abs() + 60.0,
        iters: 40.0,
    }
}

// --------------------------------------------- the recorded numbers ------

/// `test/kernels.mjs` `secDesign`, which mirrors `js/design.js` `jobFor` and `balance`.
#[test]
fn the_pad_the_balance_and_the_confirmation_are_the_harnesss() {
    let s = stack();
    let pts = pad();
    let st = rim_stats(s, &pts).expect("ground round the pad");
    let pad_z0 = js_to_fixed(st.mean, 2);
    let mut g = Vec::new();
    let (job, _) = design_job_for(s, &mut g, &pts, pr_pad(pad_z0, 1.0));
    println!("design — 200-ft pad, {}x{} nodes @ {} ft, rim {:.1}-{:.1} ft", job.nx, job.ny, job.cell, st.lo, st.hi);
    let r = design(&job);
    // recorded in test/kernels.mjs (regression guards on preparePad / evalPad / the daylight line)
    check("mean-rim pad elevation", pad_z0, 1382.71, 0.01);
    check("cut at the mean-rim pad, yd3 (1 %)", r.cut / 27.0, 2055.8, 2055.8 * 0.01);
    check("fill at the mean-rim pad, yd3 (1 %)", r.fill / 27.0, 2341.6, 2341.6 * 0.01);
    assert!(r.dl_offsets.len() - 1 > 0, "a daylight loop was found");
    println!("  {} loops, {} specks dropped, {} contour lines", r.dl_offsets.len() - 1, r.dl_dropped, r.c_levels.len());
    assert!(r.zmin <= pad_z0 && r.zmax >= pad_z0, "design range brackets the pad: {} to {}", r.zmin, r.zmax);

    let mut gb = Vec::new();
    let (bj, _) = design_job_for(s, &mut gb, &pts, pr_pad(pad_z0, 0.0));
    let bjob = coarsen_for_balance(bj, &st);
    println!("balance — {}-ft raster ({}x{}), bracket {:.1} to {:.1} ft",
             bjob.design.cell, bjob.design.nx, bjob.design.ny, bjob.z_lo, bjob.z_hi);
    let BalanceResult::Solved { z, cut, fill, net, iters, .. } = balance(&bjob).expect("a bracket that runs") else {
        panic!("solver did not converge");
    };
    println!("  solved pad elevation {z:.4} ft after {iters} bisections");
    check("balanced elevation", js_to_fixed(z, 2), 1382.55, 0.05);
    assert!(net.abs() <= 0.01 * cut.max(fill), "net {net} at the solved level, cut {cut} fill {fill}");

    let mut gc = Vec::new();
    let (cj, _) = design_job_for(s, &mut gc, &pts, pr_pad(js_to_fixed(z, 2), 0.0));
    let cr = design(&cj);
    let net = cr.cut - cr.fill;
    println!("  confirmed on the fine grid: cut {:.0} / fill {:.0} yd3 @ {} ft", cr.cut / 27.0, cr.fill / 27.0, cj.cell);
    assert!(net.abs() <= 0.01 * cr.cut.max(cr.fill), "confirmation does not balance");
}

/// Small grounds where the answer is arithmetic.
#[test]
fn a_flat_pad_on_flat_ground_and_its_slopes() {
    // level ground at 100 ft; a 20 x 20 ft pad at 102 ft, slopes 2:1 outward
    let w = 61usize;
    let g = [Grid::whole(0.0, 0.0, 1.0, w, w, vec![100.0; w * w])];
    let job = DesignJob {
        poly: vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0], [20.0, 40.0]], kind: PadKind::Pad, pad_z: 102.0,
        grade_pct: 0.0, grade_dir_deg: 0.0, anchor_x: 30.0, anchor_y: 30.0, ratio: 2.0, side: PadSide::Out,
        x0: 0.0, y0: 0.0, cell: 1.0, nx: w, ny: w, grids: &g, contour_interval: 0.0,
    };
    let r = design(&job);
    assert_eq!(r.cut, 0.0);
    // the pad's own nodes (21 x 21, the edge counts as inside where the crossing rule says so) are 2 ft of fill
    assert_eq!(r.z[30 * w + 30], 102.0);
    // 2:1 from a 2-ft pad daylights 4 ft out
    assert_eq!(r.z[30 * w + 42], 101.0);
    assert_eq!(r.z[30 * w + 45], 100.0);
    assert!(r.dl_offsets.len() >= 2, "one daylight loop");
    // the balance of a pad on level ground: cut = fill only at the ground
    let bj = BalanceJob { design: job.clone(), target_net_ft3: 0.0, z_lo: 90.0, z_hi: 110.0, iters: 60.0 };
    let BalanceResult::Solved { z, .. } = balance(&bj).unwrap() else { panic!("in reach") };
    assert!((z - 100.0).abs() < 0.005, "{z}");
    let far = BalanceJob { target_net_ft3: 1e9, ..bj };
    assert!(matches!(balance(&far).unwrap(), BalanceResult::OutOfReach { .. }));
}

// ======================= the JavaScript, value by value =====================

fn kind_of(v: &Value) -> PadKind {
    match v["kind"].as_str() { Some("plane") => PadKind::Plane, Some("existing") => PadKind::Existing, _ => PadKind::Pad }
}
fn side_of(v: &Value) -> PadSide { if v["side"].as_str() == Some("in") { PadSide::In } else { PadSide::Out } }

/// A design job written by `jobScalars`, over the given grids.
fn job_of<'a>(v: &Value, grids: &'a [Grid]) -> DesignJob<'a> {
    DesignJob {
        poly: pairs(&v["poly"]), kind: kind_of(v), pad_z: n(v, "padZ"), grade_pct: n(v, "gradePct"),
        grade_dir_deg: n(v, "gradeDirDeg"), anchor_x: n(v, "anchorX"), anchor_y: n(v, "anchorY"), ratio: n(v, "ratio"),
        side: side_of(v), x0: n(v, "x0"), y0: n(v, "y0"), cell: n(v, "cell"),
        nx: v["nx"].as_u64().unwrap() as usize, ny: v["ny"].as_u64().unwrap() as usize, grids,
        contour_interval: n(v, "contourInterval"),
    }
}
fn balance_of<'a>(v: &Value, grids: &'a [Grid]) -> BalanceJob<'a> {
    BalanceJob { design: job_of(v, grids), target_net_ft3: n(v, "targetNet_ft3"), z_lo: n(v, "zLo"), z_hi: n(v, "zHi"),
                 iters: n(v, "iters") }
}

/// The native job in `jobScalars`'s shape, for the real jobs built here.
fn job_v(j: &DesignJob) -> Value {
    let poly: Vec<Value> = j.poly.iter().flat_map(|p| [f(p[0]), f(p[1])]).collect();
    json!({ "poly": poly, "kind": match j.kind { PadKind::Pad => "pad", PadKind::Plane => "plane", PadKind::Existing => "existing" },
            "padZ": f(j.pad_z), "ratio": f(j.ratio), "side": if j.side == PadSide::In { "in" } else { "out" },
            "gradePct": f(j.grade_pct), "gradeDirDeg": f(j.grade_dir_deg), "anchorX": f(j.anchor_x), "anchorY": f(j.anchor_y),
            "x0": f(j.x0), "y0": f(j.y0), "cell": f(j.cell), "nx": j.nx, "ny": j.ny, "contourInterval": f(j.contour_interval) })
}

fn design_v(r: &DesignResult, lim: usize, st: usize) -> Value {
    json!({ "z": r32(&r.z, lim, st), "nx": r.nx, "ny": r.ny, "cell": f(r.cell), "x0": f(r.x0), "y0": f(r.y0),
            "zmin": f(r.zmin), "zmax": f(r.zmax), "cut": f(r.cut), "fill": f(r.fill), "n": r.n,
            "dlOffsets": ru32(&r.dl_offsets, lim, st), "dlCoords": r64(&r.dl_coords, lim, st), "dlDropped": r.dl_dropped,
            "cOffsets": ru32(&r.c_offsets, lim, st), "cCoords": r64(&r.c_coords, lim, st), "cLevels": r64(&r.c_levels, lim, st) })
}

fn balance_v(r: &Result<BalanceResult, String>, lim: usize, st: usize) -> (Value, Value) {
    match r {
        Err(e) => (Value::Null, json!(e)),
        Ok(BalanceResult::Solved { z, cut, fill, net, n, iters, history, target }) => (json!({
            "ok": true, "z": f(*z), "cut": f(*cut), "fill": f(*fill), "net": f(*net), "n": n, "iters": iters,
            "history": r64(history, lim, st), "target": f(*target) }), Value::Null),
        Ok(BalanceResult::OutOfReach { net_lo, net_hi, z_lo, z_hi, reason }) => (json!({
            "ok": false, "netLo": f(*net_lo), "netHi": f(*net_hi), "zLo": f(*z_lo), "zHi": f(*z_hi), "reason": reason }), Value::Null),
    }
}

#[test]
#[ignore = "needs SBMM_JS_REF_DESIGN: the output of tests/support/design_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_DESIGN").expect("set SBMM_JS_REF_DESIGN");
    let txt = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let refj: Value = serde_json::from_str(&txt).expect("json");
    let (lim, st) = (refj["limit"].as_u64().unwrap() as usize, refj["step"].as_u64().unwrap() as usize);
    let mut all = Cmp::default();

    // ---- the plane's direction: Math.cos / Math.sin of deg * PI / 180
    let mut c = Cmp::default();
    for t in refj["trig"].as_array().unwrap() {
        let d = t[0].as_f64().unwrap();
        let a = d * std::f64::consts::PI / 180.0;
        c.num(&format!("cos({d})"), js_cos(a), t[1].as_f64().unwrap());
        c.num(&format!("sin({d})"), js_sin(a), t[2].as_f64().unwrap());
    }
    c.report("Math.cos / Math.sin");
    all.add(c);

    // ---- the real jobs of secDesign, built here the way the harness builds them
    let s = stack();
    let real = &refj["real"];
    let pts = pad();
    let rim = rim_stats(s, &pts).unwrap();
    let mut c = Cmp::default();
    c.walk("rim", &json!({ "lo": f(rim.lo), "hi": f(rim.hi), "mean": f(rim.mean) }),
           &json!({ "lo": real["rim"]["lo"], "hi": real["rim"]["hi"], "mean": real["rim"]["mean"] }));
    let pad_z0 = js_to_fixed(rim.mean, 2);
    c.num("padZ0", pad_z0, real["padZ0"].as_f64().unwrap());
    c.report("rimStats");
    all.add(c);

    for (name, ci, which) in [("design (mean-rim pad)", 1.0, "design"), ("balance", 0.0, "balance"), ("confirmation", 0.0, "confirm")] {
        let r = &real[which];
        let pz = if which == "confirm" { n(&r["job"], "padZ") } else { pad_z0 };
        let mut g = Vec::new();
        let (job, bbox) = design_job_for(s, &mut g, &pts, pr_pad(pz, ci));
        let mut c = Cmp::default();
        c.walk("bbox", &json!(bbox.iter().map(|&v| f(v)).collect::<Vec<_>>()), &r["bbox"]);
        let jr = r["grids"].as_array().unwrap();
        if jr.len() != job.grids.len() { c.bad("grids", format!("{} vs {}", job.grids.len(), jr.len())); }
        for (k, (gg, v)) in job.grids.iter().zip(jr).enumerate() { grid_ref(&mut c, &format!("grids[{k}]"), gg, v); }
        if which == "balance" {
            let bj = coarsen_for_balance(job, &rim);
            let mut jv = job_v(&bj.design);
            let o = jv.as_object_mut().unwrap();
            o.insert("targetNet_ft3".into(), f(bj.target_net_ft3));
            o.insert("zLo".into(), f(bj.z_lo));
            o.insert("zHi".into(), f(bj.z_hi));
            o.insert("iters".into(), f(bj.iters));
            c.walk("job", &jv, &r["job"]);
            let (res, _) = balance_v(&balance(&bj), lim, st);
            c.walk("result", &res, &r["result"]);
        } else {
            c.walk("job", &job_v(&job), &r["job"]);
            c.walk("result", &design_v(&design(&job), lim, st), &r["result"]);
        }
        c.report(name);
        all.add(c);
    }

    // ---- the synthetic jobs
    let syn = &refj["synth"];
    for case in syn["design"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let grids: Vec<Grid> = case["grids"].as_array().unwrap().iter().map(grid_of).collect();
        let job = job_of(&case["job"], &grids);
        let mut c = Cmp::default();
        c.walk("result", &design_v(&design(&job), lim, st), &case["result"]);
        c.report(&format!("design: {name}"));
        all.add(c);
    }
    for case in syn["balance"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let grids: Vec<Grid> = case["grids"].as_array().unwrap().iter().map(grid_of).collect();
        let job = balance_of(&case["job"], &grids);
        let (res, err) = balance_v(&balance(&job), lim, st);
        let mut c = Cmp::default();
        c.walk("result", &res, &case["result"]);
        c.walk("error", &err, &case["error"]);
        c.report(&format!("balance: {name}"));
        all.add(c);
    }
    all.report("ALL");
    assert_eq!(all.diff, 0, "the native kernels differ from the JavaScript");
}
