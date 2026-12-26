//! The move changed nothing: the same jobs through the JavaScript reference
//! (`js/compute.js`, pure JavaScript, no WASM core) and through this crate,
//! compared value by value.
//!
//! The JavaScript half is `tests/support/compute_ref.mjs`, a node script that
//! loads `js/compute.js` the way `test/kernels.mjs` loads it
//! (`vm.runInThisContext`), builds each job the way that harness builds it,
//! and writes every output as JSON (NaN as null). Point `SBMM_JS_REF` at that
//! file and run
//!
//! ```text
//! SBMM_JS_REF=/path/to/compute_ref.json cargo test -p sbmm-kernels --test js_identity -- --ignored --nocapture
//! ```
//!
//! The file's shape is documented by the readers below. Expectation: bit
//! identity everywhere (`wasm/sbmm-kernels` already matched the JavaScript to
//! the bit, and the Delaunay port reproduces d3-delaunay's triangle list), so
//! the test reports the largest absolute difference and the count of values
//! that are not bit-identical, and fails on any of the latter.

mod support;

use sbmm_kernels::flowpath::FlowResult;
use sbmm_kernels::job::{build_volume_job, grid_spec, BaseMode};
use sbmm_kernels::{contours, drainage, fill, flowpath, Base, Conduit, DrainageJob, FlowJob, Grid};
use serde_json::Value;
use support::{dem, pts2, read_json, stack};

#[derive(Default)]
struct Cmp { max: f64, diff: usize, n: usize }

impl Cmp {
    fn add(&mut self, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) || (a == 0.0 && b == 0.0) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        if d.is_nan() || d > self.max { self.max = if d.is_nan() { f64::INFINITY } else { d }; }
    }
    fn report(&self, what: &str) -> bool {
        println!("  {:<44} {:>9} values, {:>6} not bit-identical, largest |diff| {:e}",
                 what, self.n, self.diff, self.max);
        self.diff == 0
    }
}

fn num(v: &Value) -> f64 { v.as_f64().unwrap_or(f64::NAN) }
fn nums(v: &Value) -> Vec<f64> { v.as_array().map(|a| a.iter().map(num).collect()).unwrap_or_default() }

fn cmp_slice(c: &mut Cmp, a: &[f64], b: &[f64]) {
    if a.len() != b.len() { c.diff += a.len().max(b.len()); c.max = f64::INFINITY; return; }
    for (x, y) in a.iter().zip(b) { c.add(*x, *y); }
}

fn rings_flat(r: &[Vec<[f64; 2]>]) -> Vec<f64> { r.iter().flat_map(|q| q.iter().flat_map(|p| [p[0], p[1], f64::NAN])).collect() }
fn rings_flat_js(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().flat_map(|q| q.as_array().unwrap().iter().flat_map(|p| [num(&p[0]), num(&p[1]), f64::NAN]).collect::<Vec<_>>()).collect()
}

fn reference() -> Option<Value> {
    let p = std::env::var("SBMM_JS_REF").ok()?;
    let txt = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    Some(serde_json::from_str(&txt).expect("reference JSON"))
}

fn cmp_flow(name: &str, r: &FlowResult, js: &Value, ids: &[String]) -> bool {
    let mut ok = true;
    assert_eq!(r.reason.as_str(), js["reason"].as_str().unwrap(), "{name}: reason");
    assert_eq!(r.steps as f64, num(&js["steps"]), "{name}: steps");
    let mut c = Cmp::default();
    let pts: Vec<f64> = r.pts.iter().flat_map(|p| *p).collect();
    cmp_slice(&mut c, &pts, &nums(&js["pts"]));
    for (a, k) in [(r.length_ft, "length_ft"), (r.length_raw_ft, "lengthRaw_ft"), (r.fall_ft, "fall_ft"),
                   (r.z_end_ft, "zEnd_ft"), (r.pipe_ft, "pipe_ft")] { c.add(a, num(&js[k])); }
    cmp_slice(&mut c, &r.end, &nums(&js["end"]));
    match (&r.exit, js["exit"].as_array()) {
        (Some(e), Some(j)) => { c.add(e[0], num(&j[0])); c.add(e[1], num(&j[1])); }
        (None, None) => {}
        _ => panic!("{name}: exit presence differs"),
    }
    ok &= c.report(&format!("flowpath {name}: path, lengths, end"));
    let mut cl = Cmp::default();
    let jl = js["legs"].as_array().unwrap();
    assert_eq!(r.legs.len(), jl.len(), "{name}: legs");
    for (l, j) in r.legs.iter().zip(jl) {
        assert_eq!(ids[l.conduit], j["id"].as_str().unwrap(), "{name}: leg conduit");
        assert_eq!(l.seg as f64, num(&j["seg"]));
        assert_eq!(l.at as f64, num(&j["at"]));
        cl.add(l.length_ft, num(&j["length_ft"]));
        cmp_slice(&mut cl, &l.from, &nums(&j["from"]));
        cmp_slice(&mut cl, &l.to, &nums(&j["to"]));
    }
    if !jl.is_empty() { ok &= cl.report(&format!("flowpath {name}: {} conduit legs", jl.len())); }
    let mut cp = Cmp::default();
    let jp = js["ponds"].as_array().unwrap();
    assert_eq!(r.ponds.len(), jp.len(), "{name}: ponds");
    for (p, j) in r.ponds.iter().zip(jp) {
        for (a, k) in [(p.level, "level"), (p.depth_ft, "depth_ft"), (p.cells as f64, "cells"),
                       (p.area_ft2, "area_ft2"), (p.volume_ft3, "volume_ft3")] { cp.add(a, num(&j[k])); }
        cmp_slice(&mut cp, &p.entry, &nums(&j["entry"]));
        if let Some(o) = &p.outlet { cmp_slice(&mut cp, o, &nums(&j["outlet"])); } else { assert!(j["outlet"].is_null()); }
        assert_eq!(p.via.map(|v| ids[v].clone()), j["via"].as_str().map(String::from), "{name}: pond via");
        cmp_slice(&mut cp, &rings_flat(&p.rings), &rings_flat_js(&j["rings"]));
    }
    ok &= cp.report(&format!("flowpath {name}: {} ponds incl. outlines", jp.len()));
    ok
}

#[test]
#[ignore = "needs SBMM_JS_REF: the JavaScript reference's outputs, of tests/support/compute_ref.mjs"]
fn javascript_reference_identity() {
    let Some(js) = reference() else { panic!("set SBMM_JS_REF to the reference JSON") };
    let mut ok = true;

    // ---- volume, four bases, built natively from the same ring ----
    let piles = read_json("data/piles.json");
    let ring = pts2(&piles.as_array().unwrap().iter().find(|p| p["name"] == "Pile 1 (Fig 2)").unwrap()["ring"]);
    for (tag, mode, mul) in [("tin", BaseMode::Tin, 1.0), ("tin4", BaseMode::Tin, 4.0),
                             ("plane", BaseMode::Plane, 1.0), ("lowest", BaseMode::Lowest, 1.0)] {
        let j = &js["volume"][tag];
        let b = build_volume_job(stack(), &ring, mode, mul).unwrap();
        let mut c = Cmp::default();
        let perim: Vec<f64> = b.job.perim.iter().flat_map(|p| *p).collect();
        cmp_slice(&mut c, &perim, &nums(&j["perim"]));
        ok &= c.report(&format!("volume {tag}: perimeter samples"));
        if let Base::Tin { tri } = &b.job.base {
            let jt: Vec<u32> = j["tri"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
            let same = *tri == jt;
            println!("  {:<44} {:>9} indices, triangle list {}", format!("volume {tag}: Delaunay vs d3-delaunay"),
                     jt.len(), if same { "IDENTICAL" } else { "DIFFERS" });
            ok &= same;
        }
        let r = sbmm_kernels::volume(&b.job);
        let mut c = Cmp::default();
        for (a, k) in [(r.fill, "fill"), (r.cut, "cut"), (r.n as f64, "n"), (r.hmax, "hmax"), (r.hmin, "hmin"),
                       (r.hsum, "hsum"), (r.zmin, "zmin"), (r.zmax, "zmax")] { c.add(a, num(&j[k])); }
        let hg: Vec<f64> = r.h_grid.iter().map(|v| *v as f64).collect();
        cmp_slice(&mut c, &hg, &nums(&j["hGrid"]));
        ok &= c.report(&format!("volume {tag}: totals + height grid"));
        if tag == "tin" { println!("    fill {:.6} yd3 (js {:.6}), net {:.6} yd3", r.fill / 27.0, num(&j["fill"]) / 27.0, (r.fill - r.cut) / 27.0); }
    }

    // ---- contours ----
    let cmp_contours = |name: &str, c: &sbmm_kernels::Contours, j: &Value| -> bool {
        let mut m = Cmp::default();
        cmp_slice(&mut m, &c.levels, &nums(&j["levels"]));
        cmp_slice(&mut m, &c.offsets.iter().map(|v| *v as f64).collect::<Vec<_>>(), &nums(&j["offsets"]));
        cmp_slice(&mut m, &c.coords, &nums(&j["coords"]));
        assert_eq!(c.truncated, j["truncated"].as_bool().unwrap());
        m.report(&format!("contours {name}: {} lines", c.len()))
    };
    let n = 801usize;
    let mut z = vec![0f32; n * n];
    for jj in 0..n { for i in 0..n {
        let d = support::hypot(i as f64 - 400.5, jj as f64 - 400.5);
        z[jj * n + i] = if d <= 400.0 { (100.0 - 100.0 * d / 400.0) as f32 } else { f32::NAN };
    } }
    ok &= cmp_contours("cone", &contours(&Grid::whole(0.0, 0.0, 1.0, n, n, z), 10.0, 1, 500_000), &js["contours"]["cone"]);
    let site = dem("dem_site");
    let abp = dem("dem_abp");
    let mine_box = [abp.x0, abp.y0, abp.x0 + (abp.w as f64 - 1.0) * abp.cell, abp.y0 + (abp.h as f64 - 1.0) * abp.cell];
    let mine = grid_spec(site, Some(mine_box), 0).unwrap();
    ok &= cmp_contours("mine 10 ft / stride 5", &contours(&mine, 10.0, 5, 500_000), &js["contours"]["mine"]);
    ok &= cmp_contours("mine 2 ft / stride 1", &contours(&mine, 2.0, 1, 2_000_000), &js["contours"]["mine2"]);

    // ---- flowpath ----
    let dref = read_json("test/fixtures/drop_ref.json");
    let d = [num(&dref["swale"]["drop"][0]), num(&dref["swale"]["drop"][1])];
    let swale = grid_spec(abp, Some([d[0] - 700.0, d[1] - 700.0, d[0] + 700.0, d[1] + 700.0]), 0).unwrap();
    let none: Vec<String> = Vec::new();
    ok &= cmp_flow("swale", &flowpath(&FlowJob::new(&swale, d[0] - 0.5, d[1] - 0.5)).unwrap(), &js["flowpath"]["swale"], &none);
    let mut raw = FlowJob::new(&swale, d[0] - 0.5, d[1] - 0.5);
    raw.simplify_ft = Some(0.0);
    ok &= cmp_flow("swale raw", &flowpath(&raw).unwrap(), &js["flowpath"]["swaleRaw"], &none);
    ok &= cmp_flow("window chain", &flowpath(&FlowJob::new(&swale, 6371600.0 - 0.5, 2128900.0 - 0.5)).unwrap(), &js["flowpath"]["chain"], &none);

    let gis = read_json("data/design_gis.json");
    let hring = pts2(&gis["features"].as_array().unwrap().iter()
        .find(|f| f["properties"]["layer"] == "water" && f["properties"]["name"] == "Herman Impoundment").unwrap()["geometry"]["coordinates"][0]);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &hring { x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]); }
    let herman = grid_spec(site, Some([x0 - 800.0, y0 - 800.0, x1 + 800.0, y1 + 800.0]), 0).unwrap();
    let href = read_json("test/fixtures/herman_ref.json");
    let mut rt = FlowJob::new(&herman, num(&href["primary"]["next"][0]), num(&href["primary"]["next"][1]));
    rt.block_ring = Some(hring.clone());
    ok &= cmp_flow("overflow route (blocked ring)", &flowpath(&rt).unwrap(), &js["flowpath"]["route"], &none);

    let sj = &js["flowpath"]["stormJob"];
    let cds = sj["conduits"].as_array().unwrap();
    let ids: Vec<String> = cds.iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    let conduits: Vec<Conduit> = cds.iter().map(|c| Conduit {
        ix: num(&c["ix"]), iy: num(&c["iy"]), rim: num(&c["rim"]), ox: num(&c["ox"]), oy: num(&c["oy"]),
        len: num(&c["len"]), next: c["next"].as_str().and_then(|n| ids.iter().position(|i| i == n)),
    }).collect();
    let wdem = dem(sj["dem"].as_str().unwrap());
    let w = nums(&sj["win"]);
    let wgrid = grid_spec(wdem, Some([w[0], w[1], w[2], w[3]]), 0).unwrap();
    let mut st = FlowJob::new(&wgrid, num(&sj["x"]), num(&sj["y"]));
    st.conduits = conduits;
    ok &= cmp_flow(&format!("storm (Herman, {} conduits)", ids.len()), &flowpath(&st).unwrap(), &js["flowpath"]["storm"], &ids);

    // ---- fill ----
    let (f, _) = fill(&herman.z, herman.sw, herman.sh, &[], false);
    let mut s = 0f64;
    let mut cnt = 0f64;
    for v in &f { if !v.is_nan() { s += *v as f64; cnt += 1.0; } }
    let mut c = Cmp::default();
    c.add(s, num(&js["fill"]["sum"]));
    c.add(cnt, num(&js["fill"]["count"]));
    cmp_slice(&mut c, &f[1_000_000..1_000_200].iter().map(|v| *v as f64).collect::<Vec<_>>(), &nums(&js["fill"]["sample"]));
    ok &= c.report("fill (Herman window): sum, count, sample");

    // ---- drainage ----
    let r = drainage(&DrainageJob::new(&herman));
    let jd = &js["drainage"];
    let mut c = Cmp::default();
    for (a, k) in [(r.surveyed as f64, "surveyed"), (r.ponds_total as f64, "pondsTotal"), (r.loops as f64, "loops"),
                   (r.flats as f64, "flats"), (r.pond_sinks as f64, "pondSinks")] { c.add(a, num(&jd[k])); }
    cmp_slice(&mut c, &r.labels.iter().map(|v| *v as f64).collect::<Vec<_>>(), &nums(&jd["labels"]));
    cmp_slice(&mut c, &r.first.iter().map(|v| *v as f64).collect::<Vec<_>>(), &nums(&jd["first"]));
    ok &= c.report("drainage: counts + both label rasters");
    let js_sinks = jd["sinks"].as_array().unwrap();
    assert_eq!(r.sinks.len(), js_sinks.len());
    let mut c = Cmp::default();
    let mut rounded = 0f64;
    for (s, j) in r.sinks.iter().zip(js_sinks) {
        assert_eq!(s.label as f64, num(&j["label"]));
        c.add(s.cells as f64, num(&j["cells"]));
        c.add(s.x, num(&j["x"]));
        c.add(s.y, num(&j["y"]));
        cmp_slice(&mut c, &rings_flat(&s.rings), &rings_flat_js(&j["rings"]));
        cmp_slice(&mut c, &s.path.iter().flat_map(|p| *p).collect::<Vec<_>>(),
                  &j["path"].as_array().unwrap().iter().flat_map(|p| [num(&p[0]), num(&p[1])]).collect::<Vec<_>>());
        // the host rounds longest_ft to 0.1 ft (toFixed(1))
        rounded = rounded.max((s.longest_ft - num(&j["longest_ft"])).abs());
    }
    ok &= c.report(&format!("drainage: {} sinks (cells, position, rings, path)", r.sinks.len()));
    let js_ponds = jd["ponds"].as_array().unwrap();
    assert_eq!(r.ponds.len(), js_ponds.len());
    let mut c = Cmp::default();
    for (p, j) in r.ponds.iter().zip(js_ponds) {
        assert_eq!(p.label as f64, num(&j["label"]));
        c.add(p.cells as f64, num(&j["cells"]));
        c.add(p.contributing_cells as f64, num(&j["contributing_cells"]));
        let cell2 = r.cell * r.cell;
        c.add((p.level * p.cells as f64 - p.sum_z) * cell2, num(&j["volume_ft3"]));
        cmp_slice(&mut c, &rings_flat(&p.rings), &rings_flat_js(&j["rings"]));
        cmp_slice(&mut c, &rings_flat(&p.contributing_rings), &rings_flat_js(&j["contributing_rings"]));
        rounded = rounded.max((p.level - num(&j["level"])).abs() - 0.005);
    }
    ok &= c.report(&format!("drainage: {} ponds (cells, volume, outlines)", r.ponds.len()));
    println!("  drainage: values the host rounds (longest_ft to 0.1, level to 0.01) agree within the rounding: {}",
             rounded <= 0.05);
    assert!(rounded <= 0.05);
    assert!(ok, "the crate and the JavaScript reference differ");
}
