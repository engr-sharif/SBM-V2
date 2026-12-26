//! The kernels against the published numbers, restated from
//! `test/kernels.mjs`. Every job is built the way that harness (and the app)
//! builds it, and every number says where it comes from: a published golden,
//! an arithmetic identity, the planner's §9 reference fixture, or a value
//! recorded from the JavaScript harness (a regression guard, labelled so).
//!
//! Run with `-- --nocapture` to see the numbers.

mod support;

use sbmm_kernels::flowpath::Reason;
use sbmm_kernels::job::{build_volume_job, build_volume_job_whole, grid_spec, BaseMode};
use sbmm_kernels::{contours, drainage, fill, flowpath, Conduit, DrainageJob, FlowJob, Grid};
use support::{check, dem, hypot, pts2, read_json, stack};

const AC: f64 = 43560.0;

fn pile1() -> Vec<[f64; 2]> {
    let piles = read_json("data/piles.json");
    let p = piles.as_array().unwrap().iter()
        .find(|p| p["name"].as_str() == Some("Pile 1 (Fig 2)"))
        .expect("data/piles.json has no \"Pile 1 (Fig 2)\"");
    pts2(&p["ring"])
}

fn poly_area(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() { let (a, b) = (p[i], p[(i + 1) % p.len()]); s += a[0] * b[1] - b[0] * a[1]; }
    s.abs() / 2.0
}

// ============================ 1. VOLUME ===================================

/// THE golden number (the handover file): Pile 1 (Fig 2 traced), perimeter-TIN base,
/// 278.4 yd³ fill / −48.1 net, ±10. If a change moves it, the change is wrong.
#[test]
fn volume_pile1_golden() {
    let ring = pile1();
    let b = build_volume_job(stack(), &ring, BaseMode::Tin, 1.0).expect("job");
    let r = sbmm_kernels::volume(&b.job);
    let yd3 = |v: f64| v / 27.0;
    println!("volume — Pile 1 (Fig 2), TIN base, {}-ft DEM @ {} ft, {} perimeter samples, {} triangles",
             b.dem_cell, b.step, b.n_perim, match &b.job.base { sbmm_kernels::Base::Tin { tri } => tri.len() / 3, _ => 0 });
    println!("  fill {:.3} yd3, cut {:.3} yd3, net {:.3} yd3, {} cells, terrain {:.2}-{:.2} ft, hmax {:.3} ft",
             yd3(r.fill), yd3(r.cut), yd3(r.fill - r.cut), r.n, r.zmin, r.zmax, r.hmax);
    check("fill (yd3)", yd3(r.fill), 278.4, 10.0);
    check("net fill - cut (yd3)", yd3(r.fill - r.cut), -48.1, 10.0);
    // recorded from the JavaScript harness: the footprint and the grid shape,
    // which the two yd3 numbers are insensitive to at +/- 10
    check("footprint area (ac)", poly_area(&ring) / AC, 0.16734, 0.0002);
    assert_eq!(b.step, 1.0, "integration step");
    let cells: Vec<String> = b.job.grids.iter().map(|g| format!("{}", g.cell)).collect();
    assert_eq!(cells.join(","), "1,2", "grids shipped (finest first)");
}

/// The same ring on an independently built TIN (a quarter of the sampling
/// density) and the lowest-rim base, the harness's two self-checks.
#[test]
fn volume_independent_bases_agree() {
    let ring = pile1();
    let r1 = sbmm_kernels::volume(&build_volume_job(stack(), &ring, BaseMode::Tin, 1.0).unwrap().job);
    let r4 = sbmm_kernels::volume(&build_volume_job(stack(), &ring, BaseMode::Tin, 4.0).unwrap().job);
    let rl = sbmm_kernels::volume(&build_volume_job(stack(), &ring, BaseMode::Lowest, 1.0).unwrap().job);
    let rp = sbmm_kernels::volume(&build_volume_job(stack(), &ring, BaseMode::Plane, 1.0).unwrap().job);
    println!("  1/4-density TIN fill {:.1} yd3, lowest-rim fill {:.1}, plane fill {:.1}",
             r4.fill / 27.0, rl.fill / 27.0, rp.fill / 27.0);
    check("1/4-density TIN fill (yd3, +/-25 %)", r4.fill / 27.0, r1.fill / 27.0, 0.25 * r1.fill / 27.0);
    // a fixed base at the lowest perimeter point is below the TIN everywhere
    assert!(rl.fill >= r1.fill, "lowest-rim base must report at least the TIN's fill");
    // a fixed base at the highest ground cannot report any fill
    let rf = sbmm_kernels::volume(&build_volume_job(stack(), &ring, BaseMode::Fixed(r1.zmax + 1.0), 1.0).unwrap().job);
    assert_eq!(rf.fill, 0.0);
    assert!(rf.cut > 0.0);
}

// ============================ 2. CONTOURS =================================

/// A cone: every ring's length is 2πr (apex 100 ft, base radius 400 ft, 1-ft
/// cells, centre on a half-cell so no level falls on a node).
#[test]
fn contours_cone_identity() {
    let (r0, cxy) = (400.0, 400.5);
    let n = 2 * 400 + 1;
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let d = hypot(i as f64 - cxy, j as f64 - cxy);
            z[j * n + i] = if d <= r0 { (100.0 - 100.0 * d / r0) as f32 } else { f32::NAN };
        }
    }
    let g = Grid::whole(0.0, 0.0, 1.0, n, n, z);
    let c = contours(&g, 10.0, 1, 500_000);
    let mut rings = 0;
    let mut stubs = 0;
    let mut worst = 0f64;
    for k in 0..c.len() {
        let l = c.line(k);
        let mut len = 0.0;
        for q in 1..l.len() { len += hypot(l[q][0] - l[q - 1][0], l[q][1] - l[q - 1][1]); }
        if len <= 1.0 { stubs += 1; continue; }
        rings += 1;
        let r = r0 * (100.0 - c.levels[k]) / 100.0;
        let e = (len - 2.0 * std::f64::consts::PI * r).abs() / (2.0 * std::f64::consts::PI * r) * 100.0;
        println!("  level {:>3} ft: r {:>3.0} ft, {:>4} vertices, {:.1} ft (2*pi*r = {:.1})",
                 c.levels[k], r, l.len(), len, 2.0 * std::f64::consts::PI * r);
        if e > worst { worst = e; }
    }
    assert_eq!(rings, 9, "ring count");
    assert_eq!(stubs, 0, "stubs emitted");
    println!("  worst ring length error {worst:.3} %");
    assert!(worst < 1.0, "every ring length = 2*pi*r within 1 %, worst {worst}");
    assert!(!c.truncated);
}

/// The real 2-ft site grid over the mine-area window, shipped as a WINDOW of
/// the site grid and as a standalone sub-grid: identical output (the v9.7
/// rule). Polyline counts are recorded from the JavaScript harness.
#[test]
fn contours_window_equals_standalone() {
    let site = dem("dem_site");
    let abp = dem("dem_abp");
    let mine_box = [abp.x0, abp.y0, abp.x0 + (abp.w as f64 - 1.0) * abp.cell, abp.y0 + (abp.h as f64 - 1.0) * abp.cell];
    let win = grid_spec(site, Some(mine_box), 0).unwrap();
    let sub = win.standalone();
    let stride = (sbmm_kernels::js_round(10.0 / site.cell).max(1.0) as usize)
        .max(((sub.w * sub.h) as f64 / 1.5e6).sqrt().ceil() as usize);
    assert_eq!(stride, 5, "the app's stride at 10 ft on the 2-ft grid");
    let a = contours(&sub, 10.0, stride, 500_000);
    let b = contours(&win, 10.0, stride, 500_000);
    assert_eq!(a, b, "windowed spec = standalone sub-grid, bit for bit");
    let mut over10 = 0;
    for k in 0..a.len() {
        let l = a.line(k);
        let mut len = 0.0;
        for q in 1..l.len() { len += hypot(l[q][0] - l[q - 1][0], l[q][1] - l[q - 1][1]); }
        if len > 10.0 { over10 += 1; }
    }
    println!("  window i0/j0 {}/{}, {}x{}, {} polylines ({} over 10 ft), {} vertices",
             win.i0, win.j0, win.sw, win.sh, a.len(), over10, a.coords.len() / 2);
    check("polylines (recorded, +/-5 %)", a.len() as f64, 218.0, 218.0 * 0.05);
    check("polylines over 10 ft (recorded, +/-5 %)", over10 as f64, 189.0, 189.0 * 0.05);
    assert!(!a.truncated);
}

// ============================ 3. FLOWPATH =================================

struct Swale { grid: Grid, x: f64, y: f64 }

/// §9.1: the reference drop ±700 ft on dem_abp, pad 0. The reference labels
/// cell CENTRES, the kernels sample at nodes, so the drop is moved half a cell
/// south-west to start on the same sample (not a correction of the kernel).
fn swale() -> Swale {
    let dref = &read_json("test/fixtures/drop_ref.json")["swale"];
    let d = pts2(&serde_json::json!([dref["drop"]]))[0];
    let abp = dem("dem_abp");
    let grid = grid_spec(abp, Some([d[0] - 700.0, d[1] - 700.0, d[0] + 700.0, d[1] + 700.0]), 0).unwrap();
    let sc = grid.cell;
    Swale { grid, x: d[0] - sc / 2.0, y: d[1] - sc / 2.0 }
}

#[test]
fn flowpath_reproduces_drop_ref() {
    let dref = read_json("test/fixtures/drop_ref.json")["swale"].clone();
    let s = swale();
    assert_eq!((s.grid.i0, s.grid.j0, s.grid.sw, s.grid.sh), (431, 736, 1402, 1402), "swale window shape");
    let fp = flowpath(&FlowJob::new(&s.grid, s.x, s.y)).expect("run");
    let f = |v: &serde_json::Value| v.as_f64().unwrap();
    check("z at the drop", fp.pts[0][2], f(&dref["start"][2]), 0.05);
    assert_eq!(fp.reason.as_str(), dref["reason"].as_str().unwrap(), "reason");
    let (ex, ey) = (f(&dref["end"][0]), f(&dref["end"][1]));
    check("end (last vertex) distance (ft)", hypot(fp.end[0] - ex, fp.end[1] - ey), 0.0, 3.0);
    check("last surveyed z on the run", fp.z_end_ft, 1326.10, 0.1);
    let rl = f(&dref["length_ft"]);
    println!("  run length {:.2} ft (ref {rl}, -3 % / +0.5 %), {} vertices, {} steps, fall {:.2} ft",
             fp.length_ft, fp.pts.len(), fp.steps, fp.fall_ft);
    assert!(fp.length_ft >= rl * 0.97 && fp.length_ft <= rl * 1.005, "simplified run length");
    let rp = dref["ponds"].as_array().unwrap();
    assert_eq!(fp.ponds.len(), rp.len(), "ponds >= 0.25 ft");
    for (i, (p, q)) in fp.ponds.iter().zip(rp).enumerate() {
        check(&format!("pond {} level", i + 1), p.level, f(&q["level"]), 0.03);
        check(&format!("pond {} cells", i + 1), p.cells as f64, f(&q["cells"]), 2.0);
        assert!(!p.rings.is_empty(), "pond {} has an outline", i + 1);
    }

    // the unsimplified run is the reference path vertex for vertex
    let mut raw_job = FlowJob::new(&s.grid, s.x, s.y);
    raw_job.simplify_ft = Some(0.0);
    let raw = flowpath(&raw_job).unwrap();
    assert_eq!(raw.pts.len() as f64, f(&dref["n"]), "raw path vertices");
    check("raw path length", raw.length_ft, rl, 0.05);
    // the reference's own (simplified) vertices are vertices of its raw path,
    // so each must be one of ours, half a cell north-east (the labelling)
    let rpts = dref["pts"].as_array().unwrap();
    let mut worst = 0f64;
    for q in rpts {
        let best = raw.pts.iter().map(|p| hypot(p[0] + 0.5 - f(&q[0]), p[1] + 0.5 - f(&q[1])))
            .fold(f64::INFINITY, f64::min);
        worst = worst.max(best);
    }
    println!("  {} reference vertices, worst distance to our raw path {worst} ft", rpts.len());
    check("raw path vs reference, worst vertex (ft)", worst, 0.0, 1e-9);
}

/// §9.1's note: the drop at E 6371600 N 2128900 falls into a 4.46-ft-deep,
/// 1,878-cell pond and leaves the window.
#[test]
fn flowpath_window_chain() {
    let s = swale();
    let sc = s.grid.cell;
    let wc = flowpath(&FlowJob::new(&s.grid, 6371600.0 - sc / 2.0, 2128900.0 - sc / 2.0)).unwrap();
    assert_eq!(wc.reason, Reason::Window);
    assert!(wc.exit.is_some(), "window-chain exit");
    check("window-chain pond depth", wc.ponds[0].depth_ft, 4.46, 0.05);
    check("window-chain pond cells", wc.ponds[0].cells as f64, 1878.0, 2.0);
    // refusals are refusals
    assert!(flowpath(&FlowJob::new(&s.grid, s.grid.x0, s.grid.y0)).is_err(), "drop outside the window");
}

/// v12: a conduit is a topological shortcut. A bowl whose bottom carries an
/// inlet: with no conduits the drop ponds and spills over the rim; with a
/// conduit whose outlet is outside the window the run ends "conduit" at that
/// outlet with exactly one leg of the drawn length; an empty conduit list is
/// the no-conduit run to the bit.
#[test]
fn flowpath_conduit_shortcut() {
    let n = 101usize;
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let d = hypot(i as f64 - 50.0, j as f64 - 50.0);
            // a bowl 10 ft deep inside a radius-30 rim, sloping away outside it
            z[j * n + i] = if d < 30.0 { (100.0 + d / 3.0) as f32 } else { (110.0 - (d - 30.0) / 10.0) as f32 };
        }
    }
    // a notch in the rim on the east side makes the spill unique
    for i in 78..82 { z[50 * n + i] = 105.0; }
    let g = Grid::whole(0.0, 0.0, 1.0, n, n, z);
    let base = flowpath(&FlowJob::new(&g, 40.0, 50.0)).unwrap();
    let mut empty = FlowJob::new(&g, 40.0, 50.0);
    empty.conduits = Vec::new();
    assert_eq!(flowpath(&empty).unwrap(), base, "empty conduit list = no conduits");
    assert!(base.legs.is_empty());
    assert!(!base.ponds.is_empty(), "the bowl ponds without a drain");

    let mut job = FlowJob::new(&g, 40.0, 50.0);
    job.conduits = vec![Conduit { ix: 50.0, iy: 50.0, rim: 101.0, ox: 500.0, oy: 500.0, len: 123.4, next: None }];
    let r = flowpath(&job).unwrap();
    println!("  no drain: {} ponds, reason {}, level {:.2};  with a drain: reason {}, legs {}, pipe {} ft",
             base.ponds.len(), base.reason.as_str(), base.ponds[0].level, r.reason.as_str(), r.legs.len(), r.pipe_ft);
    assert_eq!(r.reason, Reason::Conduit);
    assert_eq!(r.exit, Some([500.0, 500.0]));
    assert_eq!(r.legs.len(), 1);
    assert_eq!(r.pipe_ft, 123.4);
    assert!(r.ponds.iter().all(|p| p.level <= 101.0 + 1e-9), "the pond stops at the inlet's rim");
}

// ============================ 4. SIMPLIFY =================================

#[test]
fn simplify_closed_ring_does_not_collapse() {
    // a circle, closed (first == last), as marching squares emits it
    let mut ring: Vec<[f64; 2]> = (0..200).map(|k| {
        let a = k as f64 / 200.0 * std::f64::consts::TAU;
        [1000.0 + 50.0 * a.cos(), 2000.0 + 50.0 * a.sin()]
    }).collect();
    ring.push(ring[0]);
    let s = sbmm_kernels::simplify_path(&ring, 0.5);
    println!("  circle: {} -> {} vertices", ring.len(), s.len());
    assert!(s.len() >= 10, "a closed ring keeps its shape ({} vertices)", s.len());
    assert_eq!(s[0], s[s.len() - 1], "and stays closed");
    // a square with collinear midpoints keeps exactly its corners
    let sq = [[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 5.0], [10.0, 10.0], [5.0, 10.0], [0.0, 10.0], [0.0, 5.0], [0.0, 0.0]];
    let s = sbmm_kernels::simplify_path(&sq, 0.1);
    assert_eq!(s, vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]);
    // short paths are returned unchanged
    assert_eq!(sbmm_kernels::simplify_path(&sq[..4], 100.0), sq[..4].to_vec());
}

// ============================ 5. FILL =====================================

/// The filled DEM never lowers ground, leaves the edge alone, fills a closed
/// bowl flat to its pour level, and a conduit sink below the rim drains it.
#[test]
fn fill_identities() {
    let n = 41usize;
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let d = hypot(i as f64 - 20.0, j as f64 - 20.0);
            z[j * n + i] = if d < 10.0 { (50.0 + d) as f32 } else { (62.0 - (d - 10.0) * 0.1) as f32 };
        }
    }
    let (f, par) = fill(&z, n, n, &[], true);
    let par = par.unwrap();
    for k in 0..n * n { assert!(f[k] >= z[k], "F >= z"); }
    for i in 0..n { assert_eq!(f[i], z[i]); assert_eq!(f[(n - 1) * n + i], z[(n - 1) * n + i]); }
    // the bowl fills to the lowest ground on its rim ring
    let pour = f[20 * n + 20];
    assert!(pour > 59.0 && pour <= 62.0, "pour level {pour}");
    assert!(par[20 * n + 20] >= 0, "an interior cell has a flood parent");
    // a sink at the bottom, keyed 51 ft: nothing inside fills above it
    let (fs, _) = fill(&z, n, n, &[((20 * n + 20) as i32, 51.0)], false);
    assert_eq!(fs[20 * n + 20], 51.0);
    assert!(fs[20 * n + 21] < pour, "the drained bowl no longer fills to the rim");
}

// ============================ 6. DRAINAGE =================================

/// The drainage map over the §9.2 Herman window (dem_site, ±800 ft, no
/// conduits). Not the 100-raindrop identity of `test/kernels.mjs` (minutes);
/// these are its cheap halves: the labels partition the surveyed ground, the
/// pointer field is acyclic and flat-free, the impoundment's depression pours
/// at the overtopping reference's spill level (a second kernel's answer, from
/// `test/fixtures/herman_ref.json`), and drops traced by `flowpath` land in
/// the kind of sink the map draws under them.
#[test]
fn drainage_herman_window() {
    let gis = read_json("data/design_gis.json");
    let ring = gis["features"].as_array().unwrap().iter()
        .find(|f| f["properties"]["layer"] == "water" && f["properties"]["name"] == "Herman Impoundment")
        .map(|f| pts2(&f["geometry"]["coordinates"][0])).expect("Herman ring");
    let href = read_json("test/fixtures/herman_ref.json");
    let site = dem("dem_site");
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &ring { x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]); }
    let g = grid_spec(site, Some([x0 - 800.0, y0 - 800.0, x1 + 800.0, y1 + 800.0]), 0).unwrap();
    assert_eq!((g.i0, g.j0, g.sw, g.sh), (1471, 1914, 1753, 1204), "Herman window shape");

    let r = drainage(&DrainageJob::new(&g));
    let nodata_free = g.z.iter().filter(|v| !v.is_nan()).count() as i64;
    let sink_sum: i64 = r.sinks.iter().map(|s| s.cells as i64).sum();
    println!("  {} sinks, {} ponds, surveyed {}, loops {}, flats {}, pond sinks {}",
             r.sinks.len(), r.ponds_total, r.surveyed, r.loops, r.flats, r.pond_sinks);
    assert_eq!(r.surveyed, nodata_free, "every surveyed cell gets a label");
    assert_eq!(sink_sum, r.surveyed, "the sinks partition the surveyed ground");
    assert_eq!(r.loops, 0, "acyclic");
    assert_eq!(r.flats, 0, "no flats");
    let big = r.ponds.iter().max_by_key(|p| p.cells).expect("a pond");
    check("impoundment pour level = overtop spill (ref)", big.level, href["primary"]["level"].as_f64().unwrap(), 0.05);

    // drops traced by flowpath land in the kind of sink the map draws there
    let mut seed = 12345u64;
    let mut done = 0;
    while done < 6 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let i = 5 + ((seed >> 33) as usize % (g.sw - 10));
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = 5 + ((seed >> 33) as usize % (g.sh - 10));
        if g.z[j * g.sw + i].is_nan() { continue; }
        let (ox, oy) = g.origin();
        let fp = flowpath(&FlowJob::new(&g, ox + i as f64 * g.cell, oy + j as f64 * g.cell)).unwrap();
        let lab = r.labels[j * r.dw + i];
        let sink = r.sinks.iter().find(|s| s.label == lab).expect("label is a sink");
        println!("  drop at ({i},{j}): flowpath {} -> map {:?}", fp.reason.as_str(), sink.kind);
        match fp.reason {
            Reason::Window | Reason::Nodata => assert_eq!(sink.kind, sbmm_kernels::drainage::SinkKind::Off),
            other => panic!("unexpected end {other:?} with no conduits"),
        }
        done += 1;
    }
}

// ============================ WHAT THE CURRENT APP GETS WRONG ==============
//
// The kernels above are the current app's, and stay so. What follows is put
// right round them; each test says what the current app answers and why that is
// not so.

/// The current app rounds the cells across a footprint's box DOWN and steps no
/// finer than the ground's grid. On the 2-ft grid a 21 x 21 ft square is summed
/// over 20 x 20 ft (400 of 441 sq ft, 9.3 % short), and a 9.9 x 120 ft strip over
/// 8 or 10 ft of its width.
#[test]
fn a_small_or_narrow_area_is_counted_whole() {
    let g = Grid::whole(0.0, 0.0, 2.0, 301, 301, vec![101.0f32; 301 * 301]);
    let stack = [g];
    let area = |ring: &[[f64; 2]], whole: bool| {
        let b = if whole { build_volume_job_whole(&stack, ring, BaseMode::Fixed(100.0), 1.0) } else { build_volume_job(&stack, ring, BaseMode::Fixed(100.0), 1.0) }.unwrap();
        // the ground stands a foot over the base everywhere: the volume is the area
        (sbmm_kernels::volume(&b.job).fill, b.step)
    };
    let rect = |x: f64, y: f64, w: f64, h: f64, a: f64| -> Vec<[f64; 2]> {
        let (s, c) = a.sin_cos();
        [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].iter().map(|p| [x + p[0] * c - p[1] * s, y + p[0] * s + p[1] * c]).collect()
    };
    let sq = rect(200.0, 200.0, 21.0, 21.0, 0.0);
    assert_eq!(area(&sq, false), (400.0, 2.0), "what the current app counts of 441 sq ft");
    let (a, step) = area(&sq, true);
    println!("  a 21-ft square: 400 sq ft at 2 ft in the current app, {a} at {step} ft");
    check("a 21-ft square (sq ft, +/-1 %)", a, 441.0, 4.41);
    let mut worst = (0.0f64, String::new());
    for (w, h) in [(21.0, 21.0), (9.9, 120.0), (33.3, 17.7), (50.5, 50.5), (80.5, 80.5), (100.5, 100.5), (150.9, 60.1), (12.0, 200.0)] {
        for deg in [0.0f64, 7.0, 30.0, 45.0, 61.0] {
            let (a, _) = area(&rect(250.3, 220.7, w, h, deg.to_radians()), true);
            let e = (a / (w * h) - 1.0).abs();
            if e > worst.0 { worst = (e, format!("{w} x {h} ft at {deg} degrees")); }
        }
    }
    println!("  worst of 40 rectangles: {:.2} % ({})", worst.0 * 100.0, worst.1);
    assert!(worst.0 < 0.0101, "{:.3} %: {}", worst.0 * 100.0, worst.1);
    // the golden pile, counted whole: within a hundredth of the current app's, and well inside its tolerance
    let r = sbmm_kernels::volume(&build_volume_job_whole(support::stack(), &pile1(), BaseMode::Tin, 1.0).unwrap().job);
    println!("  Pile 1 counted whole: {:.3} fill, {:.3} net", r.fill / 27.0, (r.fill - r.cut) / 27.0);
    check("Pile 1 counted whole, fill (yd3)", r.fill / 27.0, 278.4, 2.0);
    check("Pile 1 counted whole, net (yd3)", (r.fill - r.cut) / 27.0, -48.1, 2.0);
}

/// Two ponds down a slope, a culvert out of the upper one that ends on the open
/// hillside between them, a hollow in the hillside that nobody routes. The
/// current app asks whether the culvert's end is INSIDE the next pond, finds it
/// is not, and the upper pond's water is gone; and it gives a pond only the
/// ground that reaches it without pausing in any hollow first.
#[test]
fn a_held_pond_catches_all_that_meets_it_first_and_its_culvert_s_water_runs_on() {
    let (w, h) = (120usize, 41usize);
    let mut z = vec![0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            // falling to the west, and a little to the middle row
            let mut v = 100.0 + i as f32 * 0.5 + (j as f32 - 20.0).abs() * 0.05;
            let pit = |ci: f32, r: f32, d: f32| { let q = (i as f32 - ci).hypot(j as f32 - 20.0); if q < r { d * (1.0 - q / r) } else { 0.0 } };
            v -= pit(20.0, 8.0, 12.0) + pit(60.0, 5.0, 6.0) + pit(100.0, 8.0, 12.0);
            z[j * w + i] = v;
        }
    }
    let g = Grid::whole(0.0, 0.0, 2.0, w, h, z);
    let at = |i: f64| [i * 2.0, 40.0];
    let mut job = DrainageJob::new(&g);
    let plain = drainage(&job);
    // (the culvert takes the upper pond's water four feet over its deepest point and lets it out at column 80, uphill of the hollow)
    job.conduits = vec![sbmm_kernels::drainage::DrainConduit { ix: 200.0, iy: 40.0, rim: 142.0, ox: 160.0, oy: 40.0, next: None, outfall: false }];
    let before = drainage(&job);
    let hold = |i: f64, rim: f64| sbmm_kernels::drainage::Hold { at: at(i), rim: Some(at(rim)) };
    job.hold = vec![hold(20.0, 11.0), hold(100.0, 91.0)];
    let r = drainage(&job);
    let held = r.held.clone().expect("asked for");
    // asking changes nothing that was answered before
    assert_eq!(sbmm_kernels::DrainageResult { held: None, ..r.clone() }, before);
    assert!(plain.held.is_none() && before.held.is_none());
    let (low, up) = (&held.ponds[0], &held.ponds[1]);
    println!("  lower pond {} cells of its own, upper {}, none {}; of {}", low.cells, up.cells, held.free_cells, r.surveyed);
    assert_eq!(low.cells + up.cells + held.free_cells, r.surveyed, "every cell meets one held pond first, or none");
    assert_eq!(held.conduit_next, vec![Some(0)], "what the culvert lets out runs on down the hill, through the hollow, to the lower pond");
    assert!(low.cells > 0 && up.cells > 0 && low.longest_ft > 100.0 && low.path.len() >= 2);
    // over the upper rim is the lower pond; over the lower rim is off the ground
    assert_eq!((up.rim_next, low.rim_next), (Some(0), None), "{:?} {:?}", up.rim_from, low.rim_from);
    // the hollow's own ground is the lower pond's: a first capture leaves it out
    let first = r.ponds.iter().find(|p| p.entry == at(20.0)).map_or(0, |p| p.contributing_cells as i64);
    assert!(first > 0 && first < low.cells, "first capture {first} against {}", low.cells);
}

/// A pad on a slope steeper than its own side slopes will bear for long: the
/// daylight is far off, and a raster that stops short of it cuts the slope off.
#[test]
fn a_pad_s_slopes_say_when_the_raster_ends_before_they_do() {
    use sbmm_kernels::design::{design, DesignJob, PadKind, PadSide};
    // a hillside of 1 in 4, a pad 10 ft over it at its lower edge, 3:1 slopes: they meet it 120 ft out
    let g = [Grid::whole(0.0, 0.0, 2.0, 501, 501, (0..501 * 501).map(|k| 1000.0 - (k % 501) as f32 * 0.5).collect())];
    let job = |half: f64| DesignJob {
        poly: vec![[480.0, 480.0], [520.0, 480.0], [520.0, 520.0], [480.0, 520.0]], kind: PadKind::Pad, pad_z: 880.0, grade_pct: 0.0, grade_dir_deg: 0.0, anchor_x: 500.0, anchor_y: 500.0,
        ratio: 3.0, side: PadSide::Out, x0: 500.0 - half, y0: 500.0 - half, cell: 2.0, nx: half as usize + 1, ny: half as usize + 1, grids: &g, contour_interval: 0.0,
    };
    let (short, whole) = (design(&job(80.0)), design(&job(400.0)));
    println!("  80 ft out: fill {:.0} yd3, {} edge nodes off the ground; 400 ft out: {:.0} yd3, {}", short.fill / 27.0, short.cut_short, whole.fill / 27.0, whole.cut_short);
    assert!(short.cut_short > 0 && whole.cut_short == 0 && whole.off_survey == 0);
    assert!(whole.fill > short.fill * 1.05, "{} against {}", whole.fill, short.fill);
    // the ground disturbed is counted node by node: the pad's own 40 x 40 ft and every slope round it
    assert!(whole.disturbed as f64 * 4.0 > 1600.0 && whole.disturbed > short.disturbed);
    // on ground that ends beside the pad the slopes run off the survey, and it is counted
    let cut: Vec<f32> = g[0].z.iter().enumerate().map(|(k, v)| if k % 501 > 280 { f32::NAN } else { *v }).collect();
    let edge = [Grid::whole(0.0, 0.0, 2.0, 501, 501, cut)];
    assert!(design(&DesignJob { grids: &edge, ..job(400.0) }).off_survey > 0);
}
