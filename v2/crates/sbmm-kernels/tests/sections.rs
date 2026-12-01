//! Stationed cross-sections against `test/kernels.mjs`'s `sections` section,
//! with the jobs built the way that section builds them (which is
//! `js/sections.js` `regenerate`: the swath bbox, the DEM stack over it,
//! 2-ft offsets, and `SBMM.design.gridSpecFor` with the isopach's two height
//! steps when a design is attached), holding the same numbers to the same
//! tolerances. And (ignored unless `SBMM_JS_REF_DESIGN` names a file) the
//! JavaScript itself, value by value:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/design_ref.mjs /tmp/design_ref.json
//! SBMM_JS_REF_DESIGN=/tmp/design_ref.json cargo test -p sbmm-kernels --release --test sections -- --ignored --nocapture
//! ```

mod support;
#[path = "support/design_cmp.rs"]
mod design_cmp;

use design_cmp::{f, f32s, grid_of, grid_ref, hashes, n, pairs, r32, r64, Cmp};
use sbmm_kernels::design::{js_cos, js_sin};
use sbmm_kernels::job::grids_for;
use sbmm_kernels::volume::DesignGrid;
use sbmm_kernels::{elev_of, end_area_volumes, sections, Grid, SectionsJob, SectionsResult};
use serde_json::{json, Value};
use support::{check, hypot, read_json, stack, surface};

const HALF: f64 = 100.0;

fn swath(a: &[[f64; 2]]) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in a { x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]); }
    [x0 - HALF, y0 - HALF, x1 + HALF, y1 + HALF]
}

/// The 300-ft alignment of the bare-ground run.
fn align_a() -> Vec<[f64; 2]> {
    vec![[6371300.0, 2128700.0], [6371300.0 + 300.0 * js_cos(0.6), 2128700.0 + 300.0 * js_sin(0.6)]]
}
/// The alignment over the Southern Residence.
fn align_b() -> Vec<[f64; 2]> { vec![[6370000.0, 2126140.0], [6370300.0, 2126140.0]] }

/// `SBMM.design.gridSpecFor("res_excbottom", bbox)` and its height step.
fn res_excbottom(bbox: [f64; 4]) -> (DesignGrid, f64) {
    let s = surface("res_excbottom");
    let (x0, y0, nx, ny, z) = s.window(bbox);
    (DesignGrid { x0, y0, cell: s.cell, nx, ny, z }, s.zstep)
}
/// The coarsest height step in the DEM stack (`zstepGround`).
fn zstep_ground() -> f64 {
    ["dem_abp", "dem_res", "dem_site"].iter()
        .map(|d| read_json(&format!("data/{d}.json"))["step"].as_f64().unwrap_or(0.0)).fold(0.0, f64::max)
}

fn job<'a>(align: Vec<[f64; 2]>, grids: &'a [Grid], dgrid: Option<&'a DesignGrid>, zd: f64, zg: f64) -> SectionsJob<'a> {
    SectionsJob { align, interval: 50.0, width: 200.0, off_step: 2.0, grids, chm: None, dgrid, zstep_design: zd, zstep_ground: zg }
}

// --------------------------------------------- the recorded numbers ------

/// `test/kernels.mjs` `secSections`, the bare-ground half.
#[test]
fn the_bare_sections_are_the_ground() {
    let s = stack();
    let a = align_a();
    let grids = grids_for(s, swath(&a));
    let r = sections(&job(a.clone(), &grids, None, f64::NAN, f64::NAN)).unwrap();
    assert_eq!((r.ns, r.no), (7, 101));
    check("alignment length", r.total, 300.0, 0.01);
    let (mut worst, mut n_cmp, mut n_nan, mut st_worst) = (0f64, 0usize, 0usize, 0f64);
    let (ux, uy) = ((a[1][0] - a[0][0]) / r.total, (a[1][1] - a[0][1]) / r.total);
    for st in 0..r.ns {
        let (x, y) = (a[0][0] + ux * r.sta[st], a[0][1] + uy * r.sta[st]);
        for o in 0..r.no {
            let off = -HALF + o as f64 * 2.0;
            let mine = elev_of(s, x - uy * off, y + ux * off);
            let got = r.ground[st * r.no + o] as f64;
            if mine.is_nan() || got.is_nan() { n_nan += 1; continue; }
            worst = worst.max((mine - got).abs());
            n_cmp += 1;
        }
        st_worst = st_worst.max(hypot(r.cx[st] - x, r.cy[st] - y));
    }
    println!("  {n_cmp} samples compared, {n_nan} NoData");
    check("ground = the stack's own Dem.at", worst, 0.0, 0.02);
    check("station centres on the alignment", st_worst, 0.0, 1e-6);
    assert!(r.design.is_none() && r.cut_a.is_none() && r.tol.is_none() && r.canopy.is_none());
    assert_eq!(end_area_volumes(&r), None);
}

/// `test/kernels.mjs` `secSections`, the half with res_excbottom attached.
#[test]
fn the_end_areas_over_the_excavation_are_cut_and_dead_banded() {
    let s = stack();
    let b = align_b();
    let bbox = swath(&b);
    let grids = grids_for(s, bbox);
    let (dg, zd) = res_excbottom(bbox);
    let zg = zstep_ground();
    let r2 = sections(&job(b.clone(), &grids, Some(&dg), zd, zg)).unwrap();
    let (ground, design, tol) = (&r2.ground, r2.design.as_ref().unwrap(), r2.tol.as_ref().unwrap());
    let (ca, fa) = (r2.cut_a.as_ref().unwrap(), r2.fill_a.as_ref().unwrap());
    let (mut cut_sum, mut fill_sum, mut worst_a, mut n_off, mut worst_neg, mut tol_max, mut n_dead) =
        (0f64, 0f64, 0f64, 0usize, 0f64, 0f64, 0usize);
    for st in 0..r2.ns {
        let mut net = 0f64;
        for o in 0..r2.no - 1 {
            let (k1, k2) = (st * r2.no + o, st * r2.no + o + 1);
            let (g1, g2, d1, d2) = (ground[k1] as f64, ground[k2] as f64, design[k1] as f64, design[k2] as f64);
            if g1.is_nan() || g2.is_nan() || d1.is_nan() || d2.is_nan() { continue; }
            let (mut h1, mut h2) = (g1 - d1, g2 - d2);
            if h1 < 0.0 { n_off += 1; worst_neg = worst_neg.max(-h1); }
            tol_max = tol_max.max(tol[k1] as f64);
            if h1.abs() <= tol[k1] as f64 { if h1 != 0.0 { n_dead += 1; } h1 = 0.0; }
            if h2.abs() <= tol[k2] as f64 { h2 = 0.0; }
            net += (h1 + h2) / 2.0 * 2.0;
        }
        worst_a = worst_a.max((net - (ca[st] - fa[st])).abs());
        cut_sum += ca[st];
        fill_sum += fa[st];
    }
    println!("  cut {cut_sum:.1} ft2, fill {fill_sum:.2} ft2 over {} stations; {n_dead} offsets dead-banded of {n_off} below ground", r2.ns);
    check("cutA - fillA = plain trapezoid (identity)", worst_a, 0.0, 1e-9);
    assert!(sbmm_kernels::js_to_fixed(worst_neg, 3) <= 0.1, "design above ground in the raw profile: {worst_neg}");
    assert!(tol_max > 0.0 && tol_max < 0.2, "tolerance applied: {tol_max}");
    assert!(fill_sum < 0.0005 * cut_sum, "fill {fill_sum} vs cut {cut_sum}");

    let r3 = sections(&job(b, &grids, Some(&dg), 0.0, 0.0)).unwrap();
    let cut_raw: f64 = r3.cut_a.as_ref().unwrap().iter().sum();
    let mut bound = 0f64;
    for k in 0..r2.ns * r2.no {
        let h = ground[k] as f64 - design[k] as f64;
        if !h.is_nan() && h.abs() <= tol[k] as f64 { bound += tol[k] as f64 * 2.0; }
    }
    println!("  {:.2} % of the raw {cut_raw:.1} ft2 kept", 100.0 * cut_sum / cut_raw);
    assert!(cut_raw - cut_sum <= bound + 1e-9, "cut removed {} > dead band {bound}", cut_raw - cut_sum);
    let (vc, vf) = end_area_volumes(&r2).unwrap();
    println!("  average-end-area volume: cut {vc:.1} ft3, fill {vf:.3} ft3");
    assert!(vc > 0.0 && vf < 0.0005 * vc);
}

/// A level design across a tilted ground: the crossing is split, and the
/// average-end-area volume is the prism's.
#[test]
fn a_crossing_is_split_where_it_crosses() {
    // ground rises 1 ft per 10 ft eastward; design level at the ground's
    // value on the alignment, which runs north along x = 50
    let g = [Grid::whole(0.0, 0.0, 1.0, 101, 101, (0..101 * 101).map(|k| (100.0 + 0.1 * (k % 101) as f64) as f32).collect())];
    let dg = DesignGrid { x0: 0.0, y0: 0.0, cell: 1.0, nx: 101, ny: 101, z: vec![105.0; 101 * 101] };
    let j = SectionsJob { align: vec![[50.0, 20.0], [50.0, 80.0]], interval: 20.0, width: 40.0, off_step: 2.0, grids: &g,
                          chm: None, dgrid: Some(&dg), zstep_design: 0.0, zstep_ground: 0.0 };
    let r = sections(&j).unwrap();
    assert_eq!((r.ns, r.no), (4, 21));
    // left (−) is west (lower ground: fill), right (+) is east (cut); 20 ft each side at 0.1 ft/ft: 20 ft2 each
    for s in 0..r.ns {
        assert!((r.cut_a.as_ref().unwrap()[s] - 20.0).abs() < 1e-3, "{:?}", r.cut_a);
        assert!((r.fill_a.as_ref().unwrap()[s] - 20.0).abs() < 1e-3, "{:?}", r.fill_a);
    }
    let (vc, vf) = end_area_volumes(&r).unwrap();
    assert!((vc - 1200.0).abs() < 0.1 && (vf - 1200.0).abs() < 0.1, "{vc} {vf}");
    assert!(sections(&SectionsJob { align: vec![[0.0, 0.0]], ..j }).is_err(), "one vertex is not an alignment");
}

// ======================= the JavaScript, value by value =====================

fn sections_v(r: &Result<SectionsResult, String>, lim: usize, st: usize) -> (Value, Value, Value) {
    let r = match r { Err(e) => return (Value::Null, Value::Null, json!(e)), Ok(r) => r };
    let o32 = |v: &Option<Vec<f32>>| v.as_ref().map_or(Value::Null, |v| r32(v, lim, st));
    let o64 = |v: &Option<Vec<f64>>| v.as_ref().map_or(Value::Null, |v| r64(v, lim, st));
    let res = json!({
        "ns": r.ns, "no": r.no, "offStep": f(r.off_step), "half": f(r.half), "interval": f(r.interval), "total": f(r.total),
        "sta": r64(&r.sta, lim, st), "cx": r64(&r.cx, lim, st), "cy": r64(&r.cy, lim, st),
        "nx": r64(&r.nx, lim, st), "ny": r64(&r.ny, lim, st), "ground": r32(&r.ground, lim, st),
        "design": o32(&r.design), "canopy": o32(&r.canopy), "cutA": o64(&r.cut_a), "fillA": o64(&r.fill_a), "tol": o32(&r.tol),
    });
    let (vc, vf) = end_area_volumes(r).unwrap_or((0.0, 0.0));
    (res, json!({ "cut": f(vc), "fill": f(vf) }), Value::Null)
}

fn dgrid_of(v: &Value) -> Option<DesignGrid> {
    if v.is_null() { return None; }
    Some(DesignGrid { x0: n(v, "x0"), y0: n(v, "y0"), cell: n(v, "cell"), nx: v["nx"].as_u64().unwrap() as usize,
                      ny: v["ny"].as_u64().unwrap() as usize, z: f32s(&v["z"]) })
}

fn job_v(j: &SectionsJob) -> Value {
    let align: Vec<Value> = j.align.iter().flat_map(|p| [f(p[0]), f(p[1])]).collect();
    let mut o = json!({ "align": align, "interval": f(j.interval), "width": f(j.width), "offStep": f(j.off_step) });
    if j.dgrid.is_some() {
        o["zstepDesign"] = f(j.zstep_design);
        o["zstepGround"] = f(j.zstep_ground);
    }
    o
}

#[test]
#[ignore = "needs SBMM_JS_REF_DESIGN: the output of tests/support/design_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_DESIGN").expect("set SBMM_JS_REF_DESIGN");
    let txt = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let refj: Value = serde_json::from_str(&txt).expect("json");
    let (lim, st) = (refj["limit"].as_u64().unwrap() as usize, refj["step"].as_u64().unwrap() as usize);
    let mut all = Cmp::default();
    let s = stack();
    let real = &refj["real"];

    // ---- the real jobs, built here the way secSections builds them
    {
        let r = &real["sections"];
        let a = align_a();
        let bbox = swath(&a);
        let grids = grids_for(s, bbox);
        let j = job(a, &grids, None, f64::NAN, f64::NAN);
        let mut c = Cmp::default();
        c.walk("bbox", &json!(bbox.iter().map(|&v| f(v)).collect::<Vec<_>>()), &r["bbox"]);
        for (k, (g, v)) in grids.iter().zip(r["grids"].as_array().unwrap()).enumerate() { grid_ref(&mut c, &format!("grids[{k}]"), g, v); }
        let mut jv = job_v(&j);
        jv["dgrid"] = Value::Null;
        let mut jr = r["job"].clone();
        jr["dgrid"] = Value::Null;
        c.walk("job", &jv, &jr);
        let (res, ea, _) = sections_v(&sections(&j), lim, st);
        c.walk("result", &res, &r["result"]);
        c.walk("endArea", &ea, &r["endArea"]);
        c.report("sections: 300-ft alignment, bare");
        all.add(c);
    }
    for (name, which, raw) in [("sections: res_excbottom", "sectionsDesign", false), ("sections: res_excbottom, no steps", "sectionsRaw", true)] {
        let r = &real[which];
        let b = align_b();
        let bbox = swath(&b);
        let grids = grids_for(s, bbox);
        let (dg, zd) = res_excbottom(bbox);
        let mut c = Cmp::default();
        c.walk("bbox", &json!(bbox.iter().map(|&v| f(v)).collect::<Vec<_>>()), &r["bbox"]);
        if !raw {
            for (k, (g, v)) in grids.iter().zip(r["grids"].as_array().unwrap()).enumerate() { grid_ref(&mut c, &format!("grids[{k}]"), g, v); }
            let bytes: Vec<u8> = dg.z.iter().flat_map(|x| x.to_le_bytes()).collect();
            c.walk("dgrid", &json!({ "x0": f(dg.x0), "y0": f(dg.y0), "cell": f(dg.cell), "nx": dg.nx, "ny": dg.ny,
                                     "zstep": f(zd), "hash": hashes(&bytes) }), &r["dgrid"]);
        }
        let j = if raw { job(b, &grids, Some(&dg), 0.0, 0.0) } else { job(b, &grids, Some(&dg), zd, zstep_ground()) };
        c.walk("job", &job_v(&j), &r["job"]);
        let (res, ea, _) = sections_v(&sections(&j), lim, st);
        c.walk("result", &res, &r["result"]);
        c.walk("endArea", &ea, &r["endArea"]);
        c.report(name);
        all.add(c);
    }

    // ---- the synthetic jobs
    for case in refj["synth"]["sections"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let grids: Vec<Grid> = case["grids"].as_array().unwrap().iter().map(grid_of).collect();
        let chm: Option<Vec<Grid>> = case["chm"].as_array().map(|a| a.iter().map(grid_of).collect());
        let dg = dgrid_of(&case["dgrid"]);
        let jv = &case["job"];
        let j = SectionsJob { align: pairs(&jv["align"]), interval: n(jv, "interval"), width: n(jv, "width"),
                              off_step: n(jv, "offStep"), grids: &grids, chm: chm.as_deref(), dgrid: dg.as_ref(),
                              zstep_design: n(jv, "zstepDesign"), zstep_ground: n(jv, "zstepGround") };
        let (res, ea, err) = sections_v(&sections(&j), lim, st);
        let mut c = Cmp::default();
        c.walk("result", &res, &case["result"]);
        c.walk("endArea", &ea, &case["endArea"]);
        c.walk("error", &err, &case["error"]);
        c.report(&format!("sections: {name}"));
        all.add(c);
    }
    all.report("ALL");
    assert_eq!(all.diff, 0, "the native kernel differs from the JavaScript");
}
